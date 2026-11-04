# Mixxx Access

Mixxx Access makes the free DJ software [Mixxx](https://mixxx.org) usable with a screen reader on Windows:

- Keyboard shortcuts for DJ work (about 480 functions, every one can get a key in the built-in key editor).
- Spoken feedback through NVDA, or the Windows voice: what you changed and what happens in Mixxx.
- Manual beatmatching help and beat grid editing by ear.
- Screen reader names and values for Mixxx's on-screen controls, and keyboard navigation of them.

Mixxx itself is not modified. Mixxx Access starts Mixxx with a Qt plugin that adds the screen reader support, and talks to it from a companion app.

User documentation: [docs/README.txt](docs/README.txt). What's new: [docs/changes.txt](docs/changes.txt).

## Requirements

- Windows 10 or 11, 64-bit.
- Mixxx 2.5 (tested with 2.5.6).
- NVDA is recommended, but not required.

## Building

You need:
- Rust (stable, MSVC toolchain);
- Visual Studio with C++;
- CMake;
- the Qt version Mixxx is built with (currently Qt 6.5.3, `msvc2019_64`), for example installed with `aqtinstall`;
- Inno Setup 6, for the installer only.

```
cd app
cargo build --release
cargo test

cd plugin
cmake -S . -B build -A x64 -DCMAKE_PREFIX_PATH=C:\Qt\6.5.3\msvc2019_64
cmake --build build --config Release
```

`tools\build-release.ps1` runs the tests, builds both parts and creates the portable zip and the installer in `dist\`.

The plugin's Qt version must not be newer than the one Mixxx ships. After a Mixxx update that changes Qt, the plugin must be rebuilt with the matching Qt.

Developer notes on the architecture and on testing are in [CLAUDE.md](CLAUDE.md).

## Project layout

- `app/`: `mixxxaccess.exe` (Rust). It starts Mixxx, and handles the hotkeys, speech, announcements and the key editor.
- `plugin/`: `mixxxaccess.dll` (C++/Qt), loaded inside Mixxx as a Qt generic plugin. It handles Mixxx controls, accessibility and keyboard navigation.
- `installer/`: the Inno Setup script.
- `tools/`: release script and test tools.
- `docs/`: user documentation.

## License

Copyright (C) 2026 Hermis Kasperavičius.

Mixxx Access is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 2 of the License, or (at your option) any later version. See [LICENSE](LICENSE).

The NVDA Controller Client (`app/vendor/nvda/nvdaControllerClient.dll`) is from NV Access, licensed under the GNU LGPL 2.1 (`app/vendor/nvda/license.txt`).
