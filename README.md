# Arrodes

Screenshots and screen recording in one small desktop app, made for a QA team's daily work. Windows comes first, Linux
follows. Written in Rust with GPUI.

The repo holds the trial for Windows: a plain window with buttons for the risky parts (picking an area on several
monitors, screenshots with the pointer, recording with sound, keys and clicks, hotkeys, tray). It writes its pictures,
videos and a log to an `Arrodes` folder on the desktop. What the app will do is in [docs/scope.md](docs/scope.md).

## Build

- **Windows**: install Rust and the Visual Studio C++ build tools with the Windows SDK, then `cargo run --release`.
  The SDK's `fxc.exe` compiles the interface's shaders, so a Windows program that runs is built on Windows.
- **Linux**: `nix develop`, then `cargo run`. `cargo check --target x86_64-pc-windows-msvc` type-checks the Windows
  build from here.

`nix flake check` is the gate. The Windows program is built on GitHub Actions when a person starts it:
`gh workflow run windows`, or Actions > windows > Run workflow. Testers take `arrodes-windows` from the run's artifacts.

## Layout

- `crates/arrodes-core`: what needs no operating system (capabilities, video size plans);
- `crates/arrodes-windows`: the Windows backend;
- `crates/arrodes`: the desktop app.

Code that calls one system's API goes into a backend crate of its own, never into the core or the app.
