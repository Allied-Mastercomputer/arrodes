# Arrodes

Screenshots and screen recording in one small desktop app, Rust with GPUI, Windows first. Build notes: `README.md`.
`docs/` holds local notes (scope, architecture): never commit it.

## Rules

- The gate is `nix flake check`; new files must be git-added first.
- Build only when a whole version is written: no builds for a part, here or on GitHub.
- System APIs live only in backend crates; `arrodes-core` and the interface build on every system.
- The interface asks `Capabilities` before it offers a control; a missing permission is shown, never skipped silently.
- Screens are drawn and approved before their interface code is written.
- Repo files in English; the interface starts in English, with Vietnamese in the settings.

## Commands

The gate needs Linux (`flake.nix` has only `x86_64-linux`). Its parts, for a machine without nix:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
ast-grep test --skip-snapshot-tests && ast-grep scan
taplo fmt --check
cargo deny check
```

- One test: `cargo test -p arrodes capture_a_region_from_the_main_window`; one module: `cargo test -p arrodes-core markup`.
- The gate's clippy runs for Linux, where `arrodes-windows` is empty: run clippy on Windows to lint the backend, or
  type-check it from Linux with `cargo check --target x86_64-pc-windows-msvc`.
- `cargo run -p arrodes-windows --example check [path of arrodes.exe]` tries the real backend on Windows (records, reads
  back, uses the clipboard).
- Faults found before a release are one list in one issue (now #2). The commit that mends one adds a line under "Unreleased" in
  `CHANGELOG.md`; the box is ticked with that commit once it was seen working on a real machine. No release while a fault is open.
- Release: raise `version` in the root `Cargo.toml` and give "Unreleased" that number and the date, then `gh workflow run windows.yml -f release=true`; it refuses a version already
  released. Without `release` it only builds the Windows program and the Debian package, to be tried.

## Architecture

- **Ports** (`arrodes-core/src/port.rs`): traits for all a system provides, bundled in `System`; `Shell` (hotkeys, tray) is
  handed over apart because it belongs to the interface's thread. `arrodes-windows` has one adapter for each. Changing a
  port also means changing the pretend systems in `screens/machine.rs` and `studio/tests.rs`.
- **Studio** (`arrodes/src/studio.rs`): the one holder of the app's state. It knows no screen: screens call its methods and
  follow its `StudioEvent`s. A poll every `POLL` (40 ms) takes in hotkeys and tray calls and moves the recording's
  `Session` (a state machine in the core) on.
- **Desk** (`screens/desk.rs`): opens and closes the windows, at most one for each `Slot`, from events of the studio and
  the screens. No screen knows another one.
- **Slow or system calls** (files, clipboard, films, recorder) never run on the interface's thread: clone the port and call
  it in `Studio::work`.
- **Coordinates**: the core and the ports use physical desktop pixels (`Area`, may be negative); only `screens/place.rs`
  converts them for GPUI.
- **Log**: `tracing` with facts as fields (`tracing::debug!(?slot, ?area, "window opened")`), written by `arrodes-common/src/log.rs`.
  `error` for what the person loses, `warn` for what was refused or went another way, `info` for what was asked for, `debug` for
  steps, `trace` for what comes many times a second. A refusal of the system is never dropped in silence. No typed text, no
  titles of other programs.
- **New windows** are opened unseen and shown by the desk once they were drawn in their place (`Desk::unveil`).
- **Texts**: every one is an entry in `words.rs`, Vietnamese then English.

## Enforced by lint

- `lint/ast-grep`: no components of our own in the app (they come from `allied-gpui`; ask there for what is missing); no
  literal sizes, colours or durations (use `Look`); no `Result<_, String>`; no plain `//` comment outside a function body.
  A new rule needs its test in `lint/ast-grep-tests`.
- `unwrap`, `expect` and `panic` are denied outside tests, `unsafe` outside `arrodes-windows`. An exception is a local
  `#[allow(…, reason = "…")]`.

## Tests of the app

They need neither Windows nor a monitor. A change in behaviour gets a use case in `screens/desk/use_cases.rs`: a `User`
presses what is written on the buttons, and the pretend `Machine` notes what it was asked for and can be made to fail
(`Faults`). `screens/tests.rs` draws every screen into `target/pictures`; look there after a visual change.
