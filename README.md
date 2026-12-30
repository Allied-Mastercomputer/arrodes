# Arrodes

Screenshots and screen recording in one small desktop app, made for a QA team's daily work. Windows comes first, Linux
follows. Written in Rust with GPUI.

It takes pictures of a region, a window or a screen and marks them up, records video with sound, keys, clicks and the webcam,
keeps the last moments on demand, writes steps to reproduce a bug, trims videos and makes them fit an upload limit. It runs on
Windows, and on Linux with a Wayland desktop such as GNOME.

## Build

- **Windows**: install Rust and the Visual Studio C++ build tools with the Windows SDK, then `cargo run --release`.
  The SDK's `fxc.exe` compiles the interface's shaders, so a Windows program that runs is built on Windows.
- **Linux**: `nix develop`, then `cargo run`. `cargo check --target x86_64-pc-windows-msvc` type-checks the Windows
  build from here.

`nix flake check` is the gate. The Windows program and the Debian package are built on GitHub Actions when a person starts it:
`gh workflow run windows.yml`, or Actions > build > Run workflow. Both are kept with the run. With `-f release=true` they are also
published as a release named after the version in `Cargo.toml`; raise the version before the next one.

## Layout

- `crates/arrodes-core`: what needs no operating system (capabilities, video size plans);
- `crates/arrodes-windows`: the Windows backend;
- `crates/arrodes-linux`: the Linux backend;
- `crates/arrodes`: the desktop app.

Code that calls one system's API goes into a backend crate of its own, never into the core or the app.

## When something goes wrong

The app keeps a log for each day and removes those older than two weeks. "Open the log folder" in the menu of the tray icon
opens the folder: `%LOCALAPPDATA%\Arrodes\logs` on Windows, `~/.local/state/arrodes/logs` on Linux. Send the file of the day
along with what you did and the time you saw the fault.

```text
2026-12-30T17:20:11.482+07:00 DEBUG main arrodes_windows::window: veil window=4129436 veiled=false whole=… content=…
```

A line has the local time, the weight (`ERROR`, `WARN`, `INFO`, `DEBUG`), the thread, the place in the code, what happened, and
the facts. Search for `ERROR` and `WARN` first. A first line about a run that "did not end by itself" means that the app was
killed or crashed before. What was typed and what is on the screen are never written.

- What a new window went through: `window opened`, `veil`, `window seen`, with the slot, the size and the time it took.
- What the hand did: `called` (a hotkey or the tray), `pressed` (a button, with its line in the code), `mouse down`, `mouse up`.
- More of everything: set `ARRODES_LOG` before the start, as in `ARRODES_LOG=arrodes=trace,arrodes_windows=trace,gpui=info`.

## License

MIT OR Apache-2.0, at your option.
