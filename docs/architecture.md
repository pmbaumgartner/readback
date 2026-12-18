# Readback architecture

The GUI and CLI both use Core to review text in memory. They share the backend
for document I/O and communication with the running app. Bundle uses the
backend's profile definitions to lay out the installed files.

Each arrow points to a direct dependency between production crates. Update
this map by hand when those dependencies change.

```mermaid
flowchart TD
    GUI --> Backend
    GUI --> Core
    GUI --> Pele
    CLI --> Backend
    CLI --> Core
    Bundle --> Backend
    Backend --> Core
```

## Boundaries we enforce

| Change | Owner | What the rule protects |
| --- | --- | --- |
| Review syntax, edits and projections | Core | Callers supply the input. Keep direct uses of `std::fs`, `std::env`, `std::net` and `std::process` out of Core so the GUI and CLI agree. |
| Markdown parsing | Core's `mdast` | Only this module translates pulldown-cmark events into a tree. Rendering and review logic share its byte spans. |
| Waiting for a review | Backend's `reviews` | The registry calls the broker. The broker can use `events::Id` to identify a waiter, but cannot reach back into the registry or watcher. |
| Saving an open document | GUI's `Document` and backend's `files` | Only `document` in the GUI calls `write_document`. It chooses a version check or explicit overwrite. Calling `write_atomic` directly would bypass conflict handling. |
| Reusable controls | GUI's `ui` | Controls can use Rust's standard libraries, egui, icons, theme and other controls. The view decides what an action does. |
| Mermaid execution | GUI's diagram engine | Pele packages the bytecode. The engine owns QuickJS and its time and memory limits. Layout calls `diagrams::render`. |

The GUI rule permits two direct uses of the filesystem. `platform::log_file`
can use `std::fs` for logging. `review::layout::images` can call only
`std::fs::metadata` for cache invalidation. Image bytes still go through
the backend's size-limited `read_asset`.

## Checking a change

Run `cargo test --locked -p readback-architecture`. The same test runs in
`./dev check` and CI through `cargo test --workspace --locked`.

The [architecture test](../packages/architecture/src/lib.rs) uses `archrules`
to check production source references across platform branches. It skips test
code. A missing internal module or an unused exception fails the check.

The scan catches an aliased `std::fs::read`, but misses `path.exists()`.
It also skips unused manifest dependencies and macro expansions. Keep
[Clippy's method and type restrictions](../clippy.toml) and behavioral tests
for conflicts, undo and external edits.

## Incremental improvements

These are opportunities when working in the relevant code. Each can land
independently. Remove the corresponding entry once its rule and behavior
tests pass.

1. **Separate backend IDs from file watching.** Move `events::Id` and its
   counter into a private backend module shared by subscriptions and review
   waiters. Remove the `reviews → events::Id` exception. The broker rule should
   then forbid all references to `events`. Check that replacing a waiting
   review still closes the previous one.
2. **Separate undo from document I/O.** `document` uses `change::Changes`, but
   `change` imports `document::HistoryStep` for the undo and redo directions.
   Move `HistoryStep` into `change` and re-export it from `document` to keep
   the public path. Forbid `change → document` and run the undo tests with
   external edits.
3. **Keep shortcut help independent of the window.** `app` uses `shortcuts`,
   which reaches back for `app::TOUR`. Pass the label into help or move it
   beside the action. Forbid `shortcuts → app` once both the empty window
   and shortcut help still open the tour.
4. **Separate diagnostics from review assembly.** The cycle
   `error → review → grammar → error` includes `EditError::Diagnostic`.
   Move `Diagnostic`, `DiagnosticCode` and `Severity` into a shared module,
   preserve Core's public exports and forbid `error → review`. Check that
   malformed markup still reports the same codes and source locations.
5. **Give the platform module the file picker.** Move `app::system_picker`
   behind `platform` while keeping the injectable `Picker`. Restrict `rfd`
   in the GUI to `platform`. Verify that macOS opens the panel on the main
   thread and Linux keeps drawing while the chooser is open.

### Adding the next rule

Start with a specific dependency that would undermine a design decision.
Explain the alternative in `.because(...)` and try one forbidden import to
confirm the test fails. For a necessary exception, use `.ignoring_use(...)`
on the narrowest module and target. Record why it exists here.

Core and the GUI still have other module cycles. Use
`must_be_acyclic_between` on one group at a time after removing its reverse
dependencies. A workspace-wide ban today would tie unrelated refactors
together. If protecting the build graph becomes important, check manifest
dependencies separately with `reading_dependencies()` and filter to direct
dependencies. This keeps transitive packages out of the source rules.
