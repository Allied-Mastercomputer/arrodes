# Arrodes

Build notes: `README.md`. `docs/` holds local notes (scope, architecture): never commit it.

- The gate is `nix flake check`; new files must be git-added first.
- Build only when a whole version is written: no builds for a part, here or on GitHub.
- System APIs live only in backend crates; `arrodes-core` and the interface build on every system.
- The interface asks `Capabilities` before it offers a control; a missing permission is shown, never skipped silently.
- Screens are drawn and approved before their interface code is written.
- Repo files in English; the interface starts in English, with Vietnamese in the settings.
