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

Within Core and within the backend, dependencies between top-level modules
must stay acyclic. Submodules count toward their parent. For example, the
grammar uses `structure` to skip literal Markdown. If `structure` needs a
delimiter, it gets it from `marker` so it can run independently of the grammar.

| Change | Owner | What the rule protects |
| --- | --- | --- |
| Review syntax, edits and projections | Core | Callers supply the input. Keep direct uses of `std::fs`, `std::env`, `std::net` and `std::process` out of Core so the GUI and CLI agree. |
| Markdown parsing | Core's `mdast` | Only this module translates pulldown-cmark events into a tree. Rendering and review logic share its byte spans. |
| Review delimiters | Core's `marker` | The block scanner and grammar recognize the same comment boundaries. Edits use the same byte widths to remove markup. |
| Clean text and source offsets | Core's `clean` | Grammar classifies marks and sections map clean text back to source bytes. Both can run before the review document exists. |
| Reporting markup problems | Core's `diagnostics` | Parsing, review assembly and edit errors share diagnostic codes, severity and source locations. Neither diagnostics nor edit errors need a review document. |
| Waiting for a review | Backend's `reviews` | The registry calls the broker. Both use `id::Id` so the broker can identify a waiter independently of file watching. |
| Saving an open document | GUI's `Document` and backend's `files` | Only `document` in the GUI calls `write_document`. It chooses a version check or explicit overwrite. Calling `write_atomic` directly would bypass conflict handling. |
| Undo and redo | GUI's `change` | `change` and `edit` work on text without depending on `document`. The editor and the document use the same `HistoryStep` for undo and redo. |
| Opening files | GUI's `platform::picker` | Only `platform` uses `rfd`. The app supplies a channel to its injectable `Picker` and opens the returned paths. AppKit runs on the calling thread and Linux waits for the portal on a worker. |
| Shortcut help | GUI's `shortcuts` | The window passes the active `Mode` and handles tour requests. Help and hints are independent of `app` and `open_documents`. Previews keep Review help but hide the hint strip. |
| Word counts and feedback | GUI's `open_documents` | Each tab owns its counts and saved feedback preview. The header draws the controls. A tab can validate and deliver feedback without importing the header. |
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

The GUI has two groups of modules with cycles. The window group spans
`app`, `close`, `header` and `sidebar`. All four implement methods on
`App`. Treat them as one window when evaluating dependencies. The other
group spans `open_documents`, `review`, `preview` and `outline`.

1. **Share file name formatting.** Link tooltips in `review` reach into
   `open_documents` for `file_name`. Move that helper into `ui`, check
   sibling links and duplicate tab names, then forbid
   `review → open_documents`.
2. **Keep outline state on the tab.** The outline reads the active tab, which
   stores `outline::State` and uses `outline::INLINE_INDEX`. Keep the picker
   state and parse threshold with the tab and the controls in `outline`.
   Check heading navigation and editor focus before forbidding
   `open_documents → outline`.
3. **Separate key bindings from shortcut help.** The editor and macOS menu
   import key definitions from `shortcuts`, which also draws the help dialog.
   Move the definitions, matching and label formatting into a module that
   depends only on egui and the standard library. Re-export the public names
   from `shortcuts`. Check menu equivalents, editor undo and help search
   before restricting the new module's dependencies.

### Adding the next rule

Start with a specific dependency that would undermine a design decision.
Explain the alternative in `.because(...)` and try one forbidden import to
confirm the test fails. For a necessary exception, use `.ignoring_use(...)`
on the narrowest module and target. Record why it exists here.

Use `must_be_acyclic_between` on one GUI group at a time after removing its
reverse dependencies. If protecting the build graph becomes important,
check manifest dependencies separately with `reading_dependencies()` and
filter to direct dependencies. This keeps transitive packages out of the
source rules.
