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
| Reporting markup problems | Core's `diagnostics` | Parsing, review assembly and edit errors share diagnostic codes, severity and source locations. Neither diagnostics nor edit errors need a review document. |
| Waiting for a review | Backend's `reviews` | The registry calls the broker. Both use `id::Id` so the broker can identify a waiter independently of file watching. Dependencies between top-level backend modules must stay acyclic. |
| Saving an open document | GUI's `Document` and backend's `files` | Only `document` in the GUI calls `write_document`. It chooses a version check or explicit overwrite. Calling `write_atomic` directly would bypass conflict handling. |
| Undo and redo | GUI's `change` | `change` and `edit` work on text without depending on `document`. The editor and the document use the same `HistoryStep` for undo and redo. |
| Shortcut help | GUI's `shortcuts` | Help owns its labels and reports requests to the window. It can offer the tour without importing `app`. |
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

1. **Give the platform module the file picker.** Move `app::system_picker`
   behind `platform` while keeping the injectable `Picker`. Restrict `rfd`
   in the GUI to `platform`. Verify that macOS opens the panel on the main
   thread and Linux keeps drawing while the chooser is open.
2. **Separate parsing from review assembly.** Grammar still imports `MarkKind`
   from `review`. Move it alongside the clean text representation shared by
   grammar, review and section indexing. Check source offsets and projections.
3. **Share comment delimiters.** Structure needs the comment delimiters and
   their lengths from the grammar. Give both modules a common definition and
   test comments containing code and HTML.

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
