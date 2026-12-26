# Arrodes

Scope and order of work: `docs/scope.md`. Build notes: `README.md`.

- The gate is `nix flake check`; new files must be git-added first.
- System APIs live only in backend crates; `arrodes-core` and the interface build on every system.
- The interface asks `Capabilities` before it offers a control; a missing permission is shown, never skipped silently.
- Screens are drawn and approved before their interface code is written.
- Repo files in English; the interface speaks Vietnamese first, English second.
