"""Checks that every Mixxx control Mixxx Access uses exists.

Start Mixxx with the plugin first (see CLAUDE.md, "Manual bridge testing"),
using the same token, then:

    python tools/probe_controls.py --token devtoken

The controls of every function come from `mixxxaccess.exe --list-controls`
(the debug build by default). A config.toml given as well adds the controls
of its custom [[keys]] entries.
"""

import argparse
import json
import pathlib
import socket
import subprocess
import sys
import time
import tomllib

# Controls used by the announcer and "say" actions (app/src/announcer.rs, actions.rs).
BUILTIN = [
    "play", "sync_enabled", "pfl", "keylock", "loop_enabled", "end_of_track",
    "track_loaded", "time_remaining", "time_elapsed", "visual_bpm", "visual_key",
    "beatloop_size", "peak_indicator", "track_samplerate", "file_bpm",
    "beat_distance", "beats_translate_move", "bpm_tap",
    # Read by beatmatching (beatmatch.rs).
    "bpm", "volume",
    # Cleared by "clear marker" (features.rs).
    "loop_remove", "intro_start_clear", "intro_end_clear", "outro_start_clear", "outro_end_clear",
] + [f"hotcue_{n}_status" for n in range(1, 17)] + [f"hotcue_{n}_position" for n in range(1, 17)]

# Controls outside the decks used in the app's code (announcer.rs,
# features.rs, beatgrid.rs) rather than in the keymap.
GLOBAL = [
    ("[App]", "num_decks"), ("[App]", "num_samplers"),
    ("[AutoDJ]", "enabled"), ("[Recording]", "status"), ("[Shoutcast]", "enabled"),
    ("[Shoutcast]", "status"), ("[Microphone]", "talkover"), ("[Main]", "peak_indicator"),
    ("[PreviewDeck1]", "play"), ("[PreviewDeck1]", "LoadSelectedTrackAndPlay"),
    ("[Sampler1]", "play"), ("[Sampler1]", "stop"),
    ("[EffectRack1_EffectUnit1]", "mix"), ("[EffectRack1_EffectUnit1_Effect1]", "loaded"),
    ("[EffectRack1_EffectUnit1_Effect1]", "loaded_effect"), ("[EffectRack1_EffectUnit1_Effect1]", "enabled"),
    ("[EffectRack1_EffectUnit4]", "mix_mode"), ("[EffectRack1_EffectUnit4_Effect1]", "button_parameter1"),
    ("[EffectRack1_EffectUnit4_Effect1]", "clear"),
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("config", nargs="?", help="a config.toml with custom [[keys]]")
    repo = pathlib.Path(__file__).resolve().parent.parent
    parser.add_argument("--exe", default=str(repo / "app" / "target" / "debug" / "mixxxaccess.exe"))
    parser.add_argument("--token", required=True)
    parser.add_argument("--port", type=int, default=52764)
    parser.add_argument("--decks", type=int, default=2)
    args = parser.parse_args()

    config = {}
    if args.config:
        with open(args.config, "rb") as f:
            config = tomllib.load(f)
    listed = subprocess.run([args.exe, "--list-controls"], capture_output=True, text=True, check=True).stdout

    deadline = time.time() + 120
    while True:
        try:
            sock = socket.create_connection(("127.0.0.1", args.port), timeout=5)
            break
        except OSError:
            if time.time() > deadline:
                sys.exit("bridge not reachable; is Mixxx running with the plugin?")
            time.sleep(0.5)
    stream = sock.makefile("rw", encoding="utf-8", newline="\n")
    next_id = 0

    def request(**message):
        nonlocal next_id
        next_id += 1
        message["id"] = next_id
        stream.write(json.dumps(message) + "\n")
        stream.flush()
        while True:
            reply = json.loads(stream.readline())
            if reply.get("id") == next_id:
                return reply

    if not request(cmd="hello", token=args.token)["ok"]:
        sys.exit("token rejected")

    controls = {("[Channel{deck}]", key) for key in BUILTIN} | set(GLOBAL)
    for line in listed.splitlines():
        group, _, key = line.strip().rpartition(",")
        if group:
            controls.add((group, key))
    for binding in config.get("keys", []):
        group = binding.get("group", "[Channel{deck}]")
        for key in (binding.get("control"), binding.get("report")):
            if key:
                controls.add((group, key))

    missing = []
    for group, key in sorted(controls):
        decks = range(1, args.decks + 1) if "{deck}" in group + key else [0]
        for deck in decks:
            resolved = group.replace("{deck}", str(deck))
            resolved_key = key.replace("{deck}", str(deck))
            if not request(cmd="get", group=resolved, key=resolved_key)["ok"]:
                missing.append(f"{resolved},{resolved_key}")

    print(f"{len(controls)} controls checked on {args.decks} decks")
    for item in missing:
        print("MISSING", item)
    sys.exit(1 if missing else 0)


if __name__ == "__main__":
    main()
