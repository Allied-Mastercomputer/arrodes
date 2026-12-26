# Architecture

## Crates

- `arrodes-core` decides. It knows no operating system, only computes, and is tested on every system.
- `arrodes-windows` is the Windows adapter: one type for each trait in `arrodes_core::port`. Linux gets a crate of its own.
- `arrodes` is the interface. It holds a `System`, the trait objects of the adapter, and never calls a system API itself.

## Patterns, and why each is there

| Pattern | Where | What it gives |
|---|---|---|
| Ports and adapters | `port`, `arrodes-windows` | another system changes nothing in the core or the interface |
| Command | `markup::Document` | undo and redo work for marks, the frame and the pointer alike |
| State | `session::Session` | a recording cannot be in two states at once; time is handed in, so it is tested without waiting |
| Chain of layers | `record::Layer` | clicks, keys and the webcam are drawn one after the other; a new one is one more type |
| Strategy | `record::Sink` | a recording and a replay share the whole capture and differ only in what they write |
| Guard | `Input`, `Sound`, `Webcam`, `Canvas` | a hook, a device or a handle is released when its owner goes, also after an error |
| Observer | GPUI entities and their events | each screen follows the state it shows |

## Rules

- A fault of one source (webcam, microphone) is reported and the recording goes on.
- Typed text is never kept: the steps say only that something was typed.
- Colours that end up in an exported file are constants of the core or the backend. Everything the interface shows comes
  from the design tokens; `lint/ast-grep/no-raw-style-values.yml` checks it.
- Calls that take long (`Films`, closing a file, a replay) run on the background executor.
