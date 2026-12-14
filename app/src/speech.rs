//! Speech output: NVDA through its controller client DLL when NVDA runs,
//! otherwise Windows SAPI. All speech happens on one dedicated thread.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use windows::Win32::Media::Speech::{ISpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SpVoice};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{HSTRING, PCWSTR};

enum Message {
    Say { text: String, interrupt: bool },
    Stop,
}

#[derive(Clone)]
pub struct Speech {
    tx: Sender<Message>,
}

impl Speech {
    pub fn start() -> Speech {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("speech".into())
            .spawn(move || speech_loop(rx))
            .expect("spawn speech thread");
        Speech { tx }
    }

    /// Speaks `text`, cutting off whatever is being said.
    pub fn say(&self, text: impl Into<String>) {
        let text = text.into();
        crate::applog::line(format!("say: {text}"));
        let _ = self.tx.send(Message::Say { text, interrupt: true });
    }

    /// Speaks `text` after anything already queued.
    pub fn queue(&self, text: impl Into<String>) {
        let text = text.into();
        crate::applog::line(format!("say: {text}"));
        let _ = self.tx.send(Message::Say { text, interrupt: false });
    }

    /// `say` for a message from `msg!`: nothing when it is switched off.
    pub fn say_msg(&self, text: Option<String>) {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            self.say(text);
        }
    }

    /// `queue` for a message from `msg!`.
    pub fn queue_msg(&self, text: Option<String>) {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            self.queue(text);
        }
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Message::Stop);
    }
}

fn speech_loop(rx: Receiver<Message>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let nvda = Nvda::load();
    let mut sapi: Option<ISpVoice> = None;

    for message in rx {
        // NVDA may be started or stopped while we run, so check every time.
        let nvda_running = nvda.as_ref().is_some_and(Nvda::is_running);
        match message {
            Message::Say { text, interrupt } => {
                if nvda_running {
                    let nvda = nvda.as_ref().unwrap();
                    if interrupt {
                        nvda.cancel();
                    }
                    nvda.speak(&text);
                } else if let Some(voice) = sapi_voice(&mut sapi) {
                    let mut flags = SPF_ASYNC.0 as u32;
                    if interrupt {
                        flags |= SPF_PURGEBEFORESPEAK.0 as u32;
                    }
                    let text = HSTRING::from(text.as_str());
                    unsafe {
                        let _ = voice.Speak(PCWSTR(text.as_ptr()), flags, None);
                    }
                }
            }
            Message::Stop => {
                if nvda_running {
                    nvda.as_ref().unwrap().cancel();
                } else if let Some(voice) = sapi.as_ref() {
                    unsafe {
                        let _ = voice.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None);
                    }
                }
            }
        }
    }
}

fn sapi_voice(slot: &mut Option<ISpVoice>) -> Option<&ISpVoice> {
    if slot.is_none() {
        match unsafe { CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL) } {
            Ok(voice) => *slot = Some(voice),
            Err(e) => crate::applog::line(format!("SAPI unavailable: {e}")),
        }
    }
    slot.as_ref()
}

type TestIfRunning = unsafe extern "system" fn() -> u32;
type SpeakText = unsafe extern "system" fn(*const u16) -> u32;
type CancelSpeech = unsafe extern "system" fn() -> u32;

/// NVDA controller client (nvdaControllerClient.dll from the NVDA project,
/// LGPL). Placed next to mixxxaccess.exe when installed; during development it
/// is loaded from app/vendor/nvda.
struct Nvda {
    _library: libloading::Library,
    test_if_running: TestIfRunning,
    speak_text: SpeakText,
    cancel_speech: CancelSpeech,
}

impl Nvda {
    fn load() -> Option<Nvda> {
        let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let mut candidates: Vec<PathBuf> = vec![dir.join("nvdaControllerClient.dll")];
        // app/target/{debug,release}/mixxxaccess.exe -> app/vendor/nvda
        if let Some(app_dir) = dir.ancestors().nth(2) {
            candidates.push(app_dir.join("vendor").join("nvda").join("nvdaControllerClient.dll"));
        }
        for path in candidates {
            if !path.exists() {
                continue;
            }
            // SAFETY: loading the NVDA client runs no initialization beyond
            // DllMain; the symbols have the documented signatures.
            unsafe {
                let Ok(library) = libloading::Library::new(&path) else {
                    continue;
                };
                let test_if_running = *library
                    .get::<TestIfRunning>(b"nvdaController_testIfRunning\0")
                    .ok()?;
                let speak_text = *library.get::<SpeakText>(b"nvdaController_speakText\0").ok()?;
                let cancel_speech =
                    *library.get::<CancelSpeech>(b"nvdaController_cancelSpeech\0").ok()?;
                return Some(Nvda {
                    _library: library,
                    test_if_running,
                    speak_text,
                    cancel_speech,
                });
            }
        }
        None
    }

    fn is_running(&self) -> bool {
        unsafe { (self.test_if_running)() == 0 }
    }

    fn speak(&self, text: &str) {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            (self.speak_text)(wide.as_ptr());
        }
    }

    fn cancel(&self) {
        unsafe {
            (self.cancel_speech)();
        }
    }
}
