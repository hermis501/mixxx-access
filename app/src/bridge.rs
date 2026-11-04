//! Client for the Mixxx Access plugin running inside Mixxx (see plugin/src/bridge.h
//! for the protocol: JSON objects, one per line, over 127.0.0.1).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const DUMP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub enum Event {
    Changed { group: String, key: String, value: f64 },
    Disconnected,
}

/// The selected library track: column id ("title", "artist", "bpm", "key",
/// "duration"...) to displayed text, and its position in the list.
#[derive(Debug, Clone)]
pub struct SelectedTrack {
    pub fields: HashMap<String, String>,
    pub row: u64,
    pub rows: u64,
    /// Selected rows, which Mixxx's "add to Auto DJ" uses.
    pub selected: u64,
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

type Pending = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

pub struct Client {
    writer: Mutex<TcpStream>,
    pending: Pending,
    next_id: AtomicU64,
}

impl Client {
    /// Connects to the plugin, retrying until `deadline` because Mixxx needs
    /// a while to start. `keep_trying` lets the caller stop early (e.g. when
    /// Mixxx exited).
    pub fn connect(
        port: u16,
        token: &str,
        deadline: Instant,
        keep_trying: impl Fn() -> bool,
        events: Sender<Event>,
    ) -> Result<Arc<Client>> {
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(e) => {
                    if Instant::now() >= deadline || !keep_trying() {
                        return Err(Error(format!("cannot connect to the Mixxx plugin: {e}")));
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            }
        };
        stream.set_nodelay(true).ok();
        let reader = stream
            .try_clone()
            .map_err(|e| Error(format!("socket clone failed: {e}")))?;

        let client = Arc::new(Client {
            writer: Mutex::new(stream),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
        });
        let pending = client.pending.clone();
        thread::Builder::new()
            .name("bridge-reader".into())
            .spawn(move || read_loop(reader, pending, events))
            .expect("spawn reader thread");

        client.request(json!({"cmd": "hello", "token": token}))?;
        Ok(client)
    }

    /// Sends a request and waits for its reply. Returns the reply object on
    /// `"ok": true`, otherwise the plugin's error message.
    pub fn request(&self, message: Value) -> Result<Map<String, Value>> {
        self.request_within(message, REQUEST_TIMEOUT)
    }

    fn request_within(&self, mut message: Value, timeout: Duration) -> Result<Map<String, Value>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        message["id"] = json!(id);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);

        let mut line = message.to_string();
        line.push('\n');
        if let Err(e) = self.writer.lock().unwrap().write_all(line.as_bytes()) {
            self.pending.lock().unwrap().remove(&id);
            return Err(Error(format!("send failed: {e}")));
        }

        let reply = rx.recv_timeout(timeout).map_err(|_| {
            self.pending.lock().unwrap().remove(&id);
            Error("Mixxx did not answer".into())
        })?;
        let Value::Object(reply) = reply else {
            return Err(Error("malformed reply".into()));
        };
        if reply.get("ok") == Some(&Value::Bool(true)) {
            Ok(reply)
        } else {
            let error = reply.get("error").and_then(Value::as_str).unwrap_or("request failed");
            Err(Error(error.to_string()))
        }
    }

    pub fn get(&self, group: &str, key: &str) -> Result<f64> {
        self.get_prop(group, key, "value")
    }

    pub fn get_parameter(&self, group: &str, key: &str) -> Result<f64> {
        self.get_prop(group, key, "parameter")
    }

    fn get_prop(&self, group: &str, key: &str, prop: &str) -> Result<f64> {
        let reply = self
            .request(json!({"cmd": "get", "group": group, "key": key, "prop": prop}))
            .map_err(|e| Error(format!("{group},{key}: {e}")))?;
        Ok(reply.get("value").and_then(Value::as_f64).unwrap_or(0.0))
    }

    /// Reads several controls at one moment (one request), in order.
    pub fn get_many(&self, controls: &[(String, String)]) -> Result<Vec<f64>> {
        let reply = self.request(json!({"cmd": "getmany", "controls": controls}))?;
        let values: Vec<f64> = reply
            .get("values")
            .and_then(Value::as_array)
            .map(|values| values.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect())
            .unwrap_or_default();
        if values.len() != controls.len() {
            return Err(Error("malformed getmany reply".into()));
        }
        Ok(values)
    }

    pub fn set(&self, group: &str, key: &str, value: f64) -> Result<f64> {
        self.set_prop(group, key, "value", value)
    }

    pub fn set_parameter(&self, group: &str, key: &str, value: f64) -> Result<f64> {
        self.set_prop(group, key, "parameter", value)
    }

    fn set_prop(&self, group: &str, key: &str, prop: &str, value: f64) -> Result<f64> {
        let reply = self
            .request(json!({"cmd": "set", "group": group, "key": key, "prop": prop, "value": value}))
            .map_err(|e| Error(format!("{group},{key}: {e}")))?;
        Ok(reply.get("value").and_then(Value::as_f64).unwrap_or(value))
    }

    pub fn watch(&self, group: &str, key: &str) -> Result<()> {
        self.request(json!({"cmd": "watch", "group": group, "key": key}))
            .map(|_| ())
            .map_err(|e| Error(format!("{group},{key}: {e}")))
    }

    /// Track property labels shown for a deck, as (label, text) pairs, e.g.
    /// ("Track Title", "Song").
    pub fn deck_info(&self, deck: u8) -> Result<Vec<(String, String)>> {
        let reply = self.request(json!({"cmd": "deckinfo", "deck": deck}))?;
        let labels = reply.get("labels").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(labels
            .iter()
            .filter_map(|entry| {
                let label = entry.get("label")?.as_str()?.to_string();
                let text = entry.get("text")?.as_str()?.to_string();
                Some((label, text))
            })
            .collect())
    }

    /// Value for an effect slot's loaded_effect control that loads the effect
    /// whose id ends with `effect_id`, or 0 if Mixxx doesn't list it.
    pub fn effect_index(&self, effect_id: &str) -> Result<i64> {
        let reply = self.request(json!({"cmd": "effectindex", "effect": effect_id}))?;
        Ok(reply.get("index").and_then(Value::as_i64).unwrap_or(0))
    }

    /// The selected row of the library track list (see plugin selectedTrack()).
    pub fn selected_track(&self) -> Result<SelectedTrack> {
        let reply = self
            .request(json!({"cmd": "selectedtrack"}))
            .map_err(|_| Error("no track selected in the library".into()))?;
        let fields = reply
            .get("fields")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        Ok(SelectedTrack {
            fields,
            row: reply.get("row").and_then(Value::as_u64).unwrap_or(0),
            rows: reply.get("rows").and_then(Value::as_u64).unwrap_or(0),
            selected: reply.get("selected").and_then(Value::as_u64).unwrap_or(0),
        })
    }

    /// Display name of the effect with this loaded_effect number.
    pub fn effect_name(&self, index: i64) -> Result<String> {
        let reply = self.request(json!({"cmd": "effectname", "index": index}))?;
        Ok(reply.get("name").and_then(Value::as_str).unwrap_or("unknown effect").to_string())
    }

    pub fn dump_widgets(&self) -> Result<u64> {
        // Thousands of widgets: this takes several seconds.
        let reply = self.request_within(json!({"cmd": "dumpwidgets"}), DUMP_TIMEOUT)?;
        Ok(reply.get("count").and_then(Value::as_u64).unwrap_or(0))
    }
}

fn read_loop(stream: TcpStream, pending: Pending, events: Sender<Event>) {
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message.get("event").and_then(Value::as_str) == Some("changed") {
            let group = message.get("group").and_then(Value::as_str).unwrap_or_default();
            let key = message.get("key").and_then(Value::as_str).unwrap_or_default();
            let value = message.get("value").and_then(Value::as_f64).unwrap_or(0.0);
            let _ = events.send(Event::Changed {
                group: group.to_string(),
                key: key.to_string(),
                value,
            });
        } else if let Some(id) = message.get("id").and_then(Value::as_u64)
            && let Some(tx) = pending.lock().unwrap().remove(&id)
        {
            let _ = tx.send(message);
        }
    }
    // Dropping the senders fails any requests still waiting.
    pending.lock().unwrap().clear();
    let _ = events.send(Event::Disconnected);
}
