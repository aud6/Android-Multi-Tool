# Third-party notices

Multi Tool is released under the MIT License (see `LICENSE`). It uses or is
derived from the following third-party components.

## Odin4Flasher

The Odin protocol, archive/LZ4 handling and Odin UI logic in `src/odin.rs` and
`src/app.rs` are a Rust port of Odin4Flasher by Paraziite Developer.

Source: https://github.com/paraziite/Odin4Flasher

Licensed under the MIT License:

```
MIT License

Copyright (c) 2026 Paraziite Developer

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Fonts

The fonts embedded in `assets/fonts/` are licensed under the Apache License
2.0 (see `LICENSES/Apache-2.0.txt`):

- Roboto (Regular, Medium, Bold) — Copyright Google LLC.
- Material Icons Round — Copyright Google LLC.

## Rust dependencies

Third-party Rust crates listed in `Cargo.lock` are distributed under their own
licenses (MIT, Apache-2.0, BSD, ISC, Unicode-3.0, Zlib, BSL-1.0, OFL-1.1,
Ubuntu-font-1.0, and compatible alternatives). Their license texts are
available in each crate package and can be collected with `cargo vendor` or
`cargo-about`.

## External tools

Multi Tool calls external programs at runtime. The source repository does not
include them; the AppImage build bundles `adb` and `fastboot` (Apache-2.0),
`scrcpy` (Apache-2.0) and `heimdall` 2.2.2 (grimler fork, MIT), together with
their runtime libraries. The license texts are included inside the AppImage
under `usr/share/doc/multitool/licenses/`, along with the Heimdall 2.2.2 source
archive. Users who install the tools separately must license them separately.
