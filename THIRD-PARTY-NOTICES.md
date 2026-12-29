# Third-party notices

Parts of this program follow the code of other projects whose licences allow it and ask for this notice.

## Excalidraw

Resizing and turning of marks (`crates/arrodes-core/src/reshape.rs`), guide lines, aligning and spreading
(`crates/arrodes-core/src/drawing/align.rs`).

MIT License

Copyright (c) 2020 Excalidraw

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

## OpenScreen

`crates/arrodes-linux` follows its Linux capture helper for the calls of the screen cast portal and for reading the
input devices, and `crates/arrodes-core/src/stretch.rs` its way of changing the speed of sound without its pitch.
https://github.com/getopenscreen/openscreen

MIT License. Copyright (c) 2025 Siddharth Vaddem. Copyright (c) 2025-2026 OpenScreen contributors.

## pipewire-rs

`crates/arrodes-linux/src/stream.rs` follows its example `streams` for the calls that open a stream.
https://gitlab.freedesktop.org/pipewire/pipewire-rs

MIT License. Copyright The pipewire-rs Contributors.

## cap-camera (Cap)

`crates/arrodes-linux/src/camera.rs` is ported from the crate `cap-camera`. https://github.com/CapSoftware/Cap

MIT License. Copyright (c) 2023 Cap Software, Inc.

The permission notice of the MIT License above applies to the two projects above as well.
