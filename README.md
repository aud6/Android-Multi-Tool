<div align="center">

<img src="packaging/android-multitool.png" width="120" alt="Multi Tool icon">

# Multi Tool

**An all-in-one Linux desktop toolbox for Android phones.**
<br>
Manage installed apps, mirror the screen, inspect hardware, run ADB commands and flash firmware — all from one Material 3 interface.

[![Latest release](https://img.shields.io/github/v/release/aud6/Android-Multi-Tool?style=flat-square&label=release)](https://github.com/aud6/Android-Multi-Tool/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-blue.svg?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20x86__64-lightgrey.svg?style=flat-square)](#system-requirements)
[![Rust](https://img.shields.io/badge/Rust-eframe%200.38-orange.svg?style=flat-square)](https://www.rust-lang.org/)
[![Languages](https://img.shields.io/badge/UI-English%20%7C%20Fran%C3%A7ais%20%7C%20%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9-blueviolet.svg?style=flat-square)](#languages)

[**Download the AppImage**](https://github.com/aud6/Android-Multi-Tool/releases/latest/download/MultiTool-x86_64.AppImage) · [Releases](https://github.com/aud6/Android-Multi-Tool/releases) · [Report an issue](https://github.com/aud6/Android-Multi-Tool/issues)

</div>

---

## Table of contents

- [Screenshots](#screenshots)
- [Features](#features)
  - [Tools dashboard](#tools-dashboard)
  - [Applications](#applications)
  - [Screen mirror](#screen-mirror)
  - [Phone specifications](#phone-specifications)
  - [Flashing](#flashing)
  - [Odin](#odin)
  - [Heimdall](#heimdall)
  - [Sideload APK](#sideload-apk)
  - [ADB console](#adb-console)
  - [Languages](#languages)
- [Installation](#installation)
- [Quick start](#quick-start)
- [System requirements](#system-requirements)
- [Supported devices and modes](#supported-devices-and-modes)
- [Building from source](#building-from-source)
- [Building the AppImage](#building-the-appimage)
- [Troubleshooting](#troubleshooting)
- [Safety and disclaimer](#safety-and-disclaimer)
- [Project structure](#project-structure)
- [Credits and third-party software](#credits-and-third-party-software)
- [License](#license)

---

## Screenshots

All screenshots show the English interface and a real connected Android phone.

| Tools | Applications |
| :---: | :---: |
| ![Tools dashboard](docs/screenshots/home.png) | ![Applications screen](docs/screenshots/apps.png) |

| Screen mirror | About / Phone information |
| :---: | :---: |
| ![Screen mirror](docs/screenshots/mirror.png) | ![Phone specifications](docs/screenshots/specs.png) |

| Flashing | Odin |
| :---: | :---: |
| ![Flashing screen](docs/screenshots/flashing.png) | ![Odin screen](docs/screenshots/odin.png) |

| Sideload APK | ADB console |
| :---: | :---: |
| ![Sideload APK](docs/screenshots/sideload.png) | ![ADB console](docs/screenshots/console.png) |

<p align="center">
  <img src="docs/screenshots/language.png" alt="Language selector" width="620">
  <br>
  <sub>Language selector — French, English and Russian.</sub>
</p>

---

## Features

Multi Tool is a native desktop app written in Rust with `egui` / `eframe`. It uses a custom Material 3 interface with light and dark themes, rounded widgets, embedded Roboto and Material Icons fonts, and responsive layouts.

The published AppImage bundles the app and every required command-line tool: `adb`, `fastboot`, `heimdall`, `scrcpy` and `scrcpy-server`, together with their runtime libraries.

### Tools dashboard

The home screen gives a quick overview of the selected phone and the most common actions.

- **Selected device card** — model name, Android version, SDK level, CPU ABI, battery level, serial number and active slot.
- **Connection warnings** — clear messages for unauthorized USB debugging, offline devices, Recovery/Sideload/Bootloader/Download modes, and bootloader/root state notices.
- **Reboot actions** — restart into System, Recovery, Bootloader, Fastbootd, EDL, Download (Samsung) or Power off. Available modes adapt to the connected device.
- **Confirmation dialogs** — destructive or mode-changing actions show an explicit confirmation before running.
- **Device sidebar** — list of connected ADB devices with live state and one-click selection.
- **Theme toggle** — switch between light and dark themes from the header.
- **Language selector** — switch the whole interface between French, English and Russian.

### Applications

Manage installed Android applications without typing package commands.

- List **user**, **system** or **all** applications with live counts.
- Instant search by application name or package name.
- Real application icons and labels loaded from the phone, with a clean fallback icon.
- Selected-app details panel with package and application information.
- Actions:
  - **Clear cache**
  - **Force stop**
  - **Clear storage**
  - **Uninstall** (disabled for protected system apps)
- Confirmation before destructive actions and clear progress/snackbar feedback.
- Refresh the list at any time.

Requires Android to be booted with USB debugging enabled.

### Screen mirror

Mirror and control the phone in a separate window using `scrcpy`.

- Detects and shows the installed `scrcpy` version.
- Start and stop the mirror session from the app.
- Mirror options:
  - **Turn phone screen off** while mirroring
  - **Always on top**
  - **No audio**
  - **Maximum resolution** — Native, 1080p, 720p or 480p
- Built-in shortcut reminders for mouse, keyboard and copy/paste.
- Live log panel for the mirror process.

The AppImage includes `scrcpy` and its server file. When running from source, install `scrcpy` and make sure `scrcpy-server` is available.

### Phone specifications

A detailed, read-only technical sheet of the selected phone.

- Device identity, manufacturer, model, brand, serial and Android version.
- Build information: build ID, fingerprint, security patch, kernel, bootloader, baseband and more.
- Processor, GPU and memory information.
- Internal storage usage.
- Battery details: level, status, health, temperature, voltage, technology, capacity and charging data.
- Display information: resolution, density, refresh rate and panel details.
- Camera information.
- Sensors detected by Android, with readable names.
- Connectivity and network status: Wi-Fi, IP addresses, Bluetooth, mobile network, SIM state and more.
- Hardware features reported by the device.
- Full Android property browser with search/filter, useful for debugging and advanced inspection.
- Refresh button to reload the sheet.
- Notices when the device is not in Android mode or when system properties look hidden/spoofed.

### Flashing

Flash a partition image in Recovery or Bootloader/Fastboot mode, with strong safety checks.

- **Image browser** — browse folders on the PC and pick an image file.
- **Image analysis** — identifies Android boot images, vendor_boot, sparse images, `vbmeta` (AVB) images, raw images and more, with size and metadata information.
- **Safety checks** before enabling the flash action:
  - phone detected and in a supported mode
  - fastboot support check
  - bootloader/root and diagnostic status
  - valid image selection
  - backup and storage checks
  - partition state and active slot
- **Phone / diagnostics panel** — model, serial, Android version, security patch, build, active slot, bootloader state, battery, root/Magisk status, partition size, and a refreshable diagnostic summary.
- **Action mode** — **Flash** (write an image) or **Temporary boot** (boot an image without writing it; not available with Heimdall).
- **Partition selection** — quick partition chips such as `boot`, `init_boot`, `recovery`, `vendor_boot`, `vendor`, `dtbo` and custom partition entry.
- **Backup option** — back up the existing partition before writing; backup failures stop the operation before anything is modified.
- **Step-by-step progress** and a detailed activity log.
- **Risky operation warning** with explicit confirmation and "I understand the risks" checkbox.
- Works with `fastboot` in Bootloader/Fastbootd modes, and with Heimdall in Samsung Download mode. The dedicated **Heimdall** screen handles PIT and Download-mode workflows.

> Always keep a backup of important partitions and data before flashing. Flashing can erase data and can brick a device if the wrong image or partition is used.

### Odin

Native Rust implementation of the Samsung Odin / LOKE protocol for Download mode. It does **not** require the Windows Odin application or Wine.

- **Automatic USB port detection** — scans serial ports such as `/dev/ttyACM*` and `/dev/ttyUSB*`, identifies Samsung devices and displays port, device name, USB VID/PID and manufacturer.
- **Firmware slots** — `BL`, `AP`, `CP`, `CSC` and `USERDATA`, each with its own checkbox, file path, browse action and file validation.
- **PIT support** — optional `.pit` file input, **Dump PIT** to save the phone's PIT, and **Flash PIT**.
- **File formats** — supports `.tar.md5`, `.tar`, `.md5`, `.img`, `.bin`, `.lz4` and `.pit` files.
- **TAR member selection** — when a firmware archive is selected, its members are listed and can be included or excluded individually with a select-all option.
- **Partition table** — shows partition names, flash file, size and block information.
- **Options**:
  - Auto reboot
  - Reboot to recovery
  - EFS clear (advanced; use with care)
- **Controls** — Dump PIT, Flash PIT, Start Flash, Stop and Reset.
- **Session handling** — persistent protocol session, automatic fallback to PIT flashing when only PIT is selected, safe handling of USB disconnects/reboots.
- **Progress and activity log** — per-partition progress, transferred bytes, status and detailed protocol messages.
- **Confirmation dialog** before starting a flash.

The Odin protocol implementation in `src/odin.rs` is a Rust port inspired by Odin4Flasher (MIT). See [Credits](#credits-and-third-party-software).

> Odin flashing is powerful and dangerous. Use firmware made for your exact Samsung model and CSC. Do not unplug the USB cable during a flash.

### Heimdall

Dedicated Samsung Download-mode tools through `heimdall`, available only when Heimdall detects a compatible phone.

- **Flash** — write a partition using a PIT file or the phone's PIT.
- **Print PIT** — display the partition table of the phone or a PIT file.
- **Download PIT** — save the phone's PIT file to the PC.
- **Detect** — check whether Heimdall can see the phone in Download mode.
- **Close PC screen** — dismiss the "Connect phone to PC" screen on the phone.
- **Info** — show the bundled Heimdall version and information.
- Safety warnings and confirmations for write operations.
- Option to prevent automatic reboot after the action (`--no-reboot`).
- Includes step-by-step instructions for entering Download mode when no phone is detected.

### Sideload APK

Install one or more APK files on the phone.

- Local file browser with folder navigation, Home and Downloads shortcuts, and APK filter.
- Multi-selection queue with file name, size and remove button.
- Installation options:
  - **Replace existing app** (`-r`)
  - **Allow downgrade** (`-d`)
- Install one or many APKs in sequence with live progress.
- Per-file result report with success/error messages.
- Clear warning when ADB is not available or no APK is selected.

### ADB console

Run `adb shell` commands directly against the selected device.

- Built-in command input prompt with history.
- Quick command chips for common tasks:
  - `uname -a`
  - Model
  - Android version
  - Third-party packages
  - Storage
  - Battery
  - Network
  - Display
- Output area with command, result and error display.
- Clear output/history button.
- Run commands even when the device is in a non-standard ADB-accessible mode, with clear offline/online feedback.

### Languages

- **French** (default)
- **English**
- **Russian**

Open the globe button in the header to switch language instantly. The translation applies to menus, buttons, dialogs, warnings, tool labels and runtime messages. The interface uses the bundled Roboto and Material Icons fonts for consistent rendering in all three languages.

---

## Installation

### Recommended: AppImage

1. Download the latest AppImage from the [Releases page](https://github.com/aud6/Android-Multi-Tool/releases/latest) or directly:

   ```bash
   curl -L -o MultiTool-x86_64.AppImage \
     https://github.com/aud6/Android-Multi-Tool/releases/latest/download/MultiTool-x86_64.AppImage
   ```

2. Make it executable:

   ```bash
   chmod +x MultiTool-x86_64.AppImage
   ```

3. Run it:

   ```bash
   ./MultiTool-x86_64.AppImage
   ```

If FUSE is not available on your system, run it in extraction mode instead:

```bash
./MultiTool-x86_64.AppImage --appimage-extract-and-run
```

The AppImage includes:

- the `multitool` application
- bundled `adb`, `fastboot`, `heimdall`, `scrcpy` and `scrcpy-server`
- required runtime libraries
- license files and third-party notices under `usr/share/doc/multitool/`

### Optional desktop integration

Most desktop environments can integrate an AppImage automatically or with an AppImage manager. You can also create a `.desktop` file pointing to the AppImage if you want it in your application menu. The icon and desktop metadata used by the build are in [`packaging/`](packaging/).

---

## Quick start

1. **Enable USB debugging** on your phone:
   - Settings → About phone → tap **Build number** seven times.
   - Settings → Developer options → enable **USB debugging**.
2. Connect the phone with a USB cable.
3. Accept the **Allow USB debugging** prompt on the phone.
4. Launch Multi Tool. The phone appears in the sidebar and in the header status chip.
5. Use the sidebar to open **Tools**, **Applications**, **Screen mirror**, **About**, **Flashing**, **Odin**, **Heimdall**, **Sideload APK** or **Console**.

For flashing:
- **Flashing** works in Recovery (ADB active) or Bootloader/Fastboot mode.
- **Heimdall** and **Odin** work in Samsung Download mode.
- Some diagnostics and partition backup operations need root (Magisk) or bootloader access.

---

## System requirements

- **OS:** Linux x86_64 (the AppImage is built for `x86_64`).
- **Display:** X11 or Wayland with OpenGL support (the UI uses `eframe` with the Glow renderer).
- **Runtime:** a desktop Linux distribution with a reasonably recent `glibc`, plus normal host graphics/display libraries. The AppImage bundles the tools and their own libraries, but it uses the host system's glibc and graphics stack.
- **Hardware:** a USB port and a compatible Android phone.
- **FUSE** for direct AppImage execution (or use `--appimage-extract-and-run`).
- For source builds: a Rust toolchain and your distribution's development packages for X11/Wayland/OpenGL.

---

## Supported devices and modes

| Mode | Detection / usage |
| --- | --- |
| **Android (ADB)** | Apps, screen mirror, specs, sideload, console, diagnostics |
| **Recovery (ADB)** | ADB-accessible recovery; some flashing and diagnostics |
| **Sideload** | ADB sideload mode detection and status |
| **Bootloader / Fastboot** | Fastboot diagnostics and flashing |
| **Fastbootd** | Userspace fastboot mode; fastboot flashing when supported |
| **Download (Samsung)** | Heimdall actions and native Odin flashing |
| **EDL** | Reboot option for Qualcomm emergency download mode on supported phones |

Device support depends on the phone, firmware, bootloader state and USB permissions. Generic fastboot-based phones work for standard boot/recovery/vendor partitions; Samsung Download mode is handled by the Odin screen and Heimdall screen.

---

## Building from source

### Requirements

- Rust stable (edition 2021)
- `cargo`
- C compiler and linker
- Development packages for X11/Wayland and OpenGL used by `eframe`/`egui`
- For runtime features when not using the AppImage: `adb`, `fastboot`, `heimdall`, `scrcpy` and `scrcpy-server`

### Build and run

```bash
git clone https://github.com/aud6/Android-Multi-Tool.git
cd Android-Multi-Tool
cargo build --release
./target/release/multitool
```

The binary is written to `target/release/multitool`. Fonts are embedded in the binary from `assets/fonts/`.

### Useful development commands

```bash
cargo check          # fast type check
cargo build --release
```

The app uses these optional environment variables if you want to point to custom tool binaries:

- `ADB` — path to `adb`
- `FASTBOOT` — path to `fastboot`
- `HEIMDALL` — path to `heimdall`
- `SCRCPY` — path to `scrcpy`

---

## Building the AppImage

The packaging script builds a self-contained AppDir and calls `appimagetool`.

### Build dependencies

The build script uses the tools installed on the build machine:

- `/usr/bin/adb`
- `/usr/bin/fastboot`
- `/usr/bin/heimdall`
- `/usr/bin/scrcpy`
- `/usr/share/scrcpy/scrcpy-server`
- `python3`, `curl`, `install`
- `appimagetool` (the script downloads it to `/tmp` if needed)

On Arch-based systems, the tools come from packages such as `android-tools`, `heimdall` and `scrcpy`.

### Build

```bash
bash packaging/build-appimage.sh
```

The result is `MultiTool-x86_64.AppImage` in the repository root. The script:

1. Copies the compiled `multitool` binary and creates `AppRun`.
2. Bundles `adb`, `fastboot`, `heimdall`, `scrcpy` and `scrcpy-server`.
3. Creates thin launchers so each bundled tool uses its own library path without affecting the app's host libraries.
4. Copies all non-glibc shared-library dependencies of the bundled tools into `usr/lib/tools`.
5. Copies the project license, third-party notices, tool license texts and the Heimdall 2.2.2 source archive into `usr/share/doc/multitool/`.
6. Builds the AppImage with zstd compression.

Verify an AppImage by extracting it:

```bash
mkdir -p /tmp/multitool-test
cd /tmp/multitool-test
/path/to/MultiTool-x86_64.AppImage --appimage-extract
./squashfs-root/AppRun
```

---

## Troubleshooting

### The phone is not detected

- Enable **Developer options → USB debugging**.
- Reconnect the USB cable.
- Accept the **Allow USB debugging** prompt on the phone.
- Try another cable or USB port (prefer direct USB ports over hubs).
- Test with ADB:

  ```bash
  adb devices
  ```

- If the status is **unauthorized**, unlock the phone and accept the RSA fingerprint prompt.

### Fastboot, Heimdall or Odin cannot access the device

USB devices need permission for your user on Linux.

- Install your distribution's Android/Fastboot udev rules (for example the `android-udev` package on Arch-based systems, or your distribution's equivalent).
- Reload udev rules and reconnect the phone.
- Ensure your user has permission to access the relevant `/dev/bus/usb/...` device and Samsung serial ports (`/dev/ttyACM*`, `/dev/ttyUSB*`).
- Close other tools that may hold the device open (`adb`, `fastboot`, `heimdall`, `Odin`, browser phone applications).

### Flashing is disabled

The Flashing screen requires the phone to be in a supported mode:

- **Recovery** with ADB active, or
- **Bootloader / Fastboot** (or **Fastbootd** when supported).

Android normal mode, Download mode and unsupported modes show a block check. Use the dedicated **Odin** or **Heimdall** screen for Samsung Download mode.

### Screen mirror does not start

- Make sure the phone is booted in Android and USB debugging is accepted.
- If running from source, verify `scrcpy` is installed and `scrcpy --version` works.
- With the AppImage, `scrcpy` is bundled; no separate installation is required.

### The AppImage does not start

- Make sure it is executable: `chmod +x MultiTool-x86_64.AppImage`.
- Install FUSE 2 if required by your distribution, or use:

  ```bash
  ./MultiTool-x86_64.AppImage --appimage-extract-and-run
  ```

- Check that your desktop session has X11 or Wayland and OpenGL available.
- The build was produced on a recent Linux x86_64 system; older distributions with an older `glibc` may not run it. In that case, build from source on your distribution.

### No app icons or app details load

- The phone must be in normal Android mode with ADB authorized.
- Refresh the Applications screen.
- Some phones restrict package metadata or icon reading; Multi Tool falls back to a generic icon and package name.

### Wrong language

Use the globe button in the top header and select **Français**, **English** or **Русский**. French is the default at startup.

### Where are the bundled licenses?

Inside the AppImage:

```text
usr/share/doc/multitool/
├── LICENSE
├── THIRD_PARTY_NOTICES.md
└── licenses/
    ├── Apache-2.0.txt
    ├── android-tools/
    ├── heimdall/
    │   ├── LICENSE
    │   └── heimdall-2.2.2-source.tar.gz
    └── scrcpy/
        └── LICENSE
```

---

## Safety and disclaimer

Multi Tool performs privileged operations on real phones, including rebooting, uninstalling apps, wiping app data, flashing partitions, modifying PIT and using Odin/Heimdall Download mode.

- **Back up your data and important partitions first.**
- Use firmware, PIT and images made for your exact phone model and region.
- An unlocked bootloader is usually required for fastboot flashing.
- Clearing EFS or flashing the wrong partition can permanently damage a device.
- Do not unplug the USB cable while a write is in progress.
- Download-mode operations are intended for compatible Samsung phones; unsupported devices or firmware are not guaranteed.

This project is not affiliated with Google, Samsung, Qualcomm, the Android Open Source Project, Genymobile or the Heimdall developers. Use it at your own risk. The authors are not responsible for data loss or damaged devices.

---

## Project structure

```text
Android-Multi-Tool/
├── Cargo.toml / Cargo.lock      Rust project and locked dependencies
├── LICENSE                      MIT license (Copyright © 2026 Aud)
├── THIRD_PARTY_NOTICES.md       Third-party notices and credits
├── LICENSES/Apache-2.0.txt      Apache 2.0 license text
├── assets/fonts/                Embedded Roboto and Material Icons fonts
├── locales/
│   ├── en.tsv                   English translations
│   └── ru.tsv                   Russian translations
├── packaging/
│   ├── AppRun                   AppImage entry point
│   ├── android-multitool.desktop
│   ├── android-multitool.png    Application icon
│   ├── android-multitool.svg    Icon source
│   ├── build-appimage.sh        AppImage build script
│   └── heimdall-2.2.2.tar.gz    Heimdall source archive for the bundle
├── docs/screenshots/            README screenshots
├── src/
│   ├── main.rs                  Application entry point
│   ├── app.rs                   Screens, state and UI logic
│   ├── widgets.rs               Custom Material 3 widgets
│   ├── theme.rs                 Palette, fonts, icons and spacing helpers
│   ├── adb.rs                   ADB communication, apps, scrcpy integration
│   ├── flash.rs                 Fastboot/Heimdall flash logic and image analysis
│   ├── odin.rs                  Odin/LOKE protocol, PIT, TAR/MD5 and LZ4 handling
│   ├── phoneinfo.rs             Phone specifications collection and parsing
│   ├── apkmeta.rs               APK metadata and icon extraction
│   └── i18n.rs                  Runtime localization engine
└── README.md
```

### Technical overview

- **UI:** Rust, `eframe`/`egui` 0.38 with Glow renderer, X11 and Wayland support.
- **Design:** custom Material 3 Expressive widgets, light/dark palettes, embedded fonts.
- **Localization:** runtime source-string dictionaries with exact and format-pattern translation (`src/i18n.rs`, `locales/*.tsv`).
- **ADB:** direct process control with output capture, timeouts and validation.
- **Image analysis:** detects boot/vendor_boot headers, sparse images, `vbmeta`/AVB, ZIP and raw files.
- **Odin backend:** pure Rust serial transport on Linux, Odin/LOKE packet framing, PIT parsing, TAR/TAR.MD5 and LZ4 decompression, persistent session handling.
- **AppImage:** zstd-compressed AppDir with bundled tools and isolated library launchers.

---

## Credits and third-party software

### Odin4Flasher

The Odin protocol, archive/LZ4 handling and Odin UI logic are inspired by / ported from **Odin4Flasher** by Paraziite Developer.

- Source: <https://github.com/paraziite/Odin4Flasher>
- License: MIT

### External tools bundled in the AppImage

| Tool | Purpose | License |
| --- | --- | --- |
| **adb** (Android platform tools) | Android device control and shell | Apache-2.0 |
| **fastboot** (Android platform tools) | Bootloader flashing and diagnostics | Apache-2.0 |
| **scrcpy** + **scrcpy-server** | Screen mirroring and control | Apache-2.0 |
| **heimdall** 2.2.2 (grimler fork) | Samsung Download-mode flashing and PIT tools | MIT |

When running Multi Tool from source, install these tools separately so they are available on `PATH`; the AppImage bundles them with their license files. See [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) for details.

### Fonts and libraries

- **Roboto** (Regular, Medium, Bold) — Copyright Google LLC, Apache-2.0.
- **Material Icons Round** — Copyright Google LLC, Apache-2.0.
- **egui / eframe** and the Rust crates listed in `Cargo.lock` — under their respective licenses.
- **appimagetool** — used to package the AppImage.

### Author

Created by **Aud** ([@aud6](https://github.com/aud6)).

---

## License

Multi Tool is released under the **MIT License**. See [`LICENSE`](LICENSE) for the full text.

```text
MIT License

Copyright (c) 2026 Aud
```

Third-party components and bundled tools remain under their own licenses; see [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and [`LICENSES/Apache-2.0.txt`](LICENSES/Apache-2.0.txt).
