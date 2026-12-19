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

Core, the backend and the GUI each enforce acyclic dependencies between
their top-level modules. Submodules count toward their parent. For example,
Core's grammar uses `structure` to skip literal Markdown. Both get their
delimiters from `marker`, so `structure` can run independently of the grammar.

In the GUI, `app` owns the window. Its `close`, `header`, `navigation` and
`sidebar` submodules implement parts of `App` and can share its private
state. The window coordinates the tabs and controls. A tab can update its
parse, word counts and feedback without depending on the window.

| Change | Owner | What the rule protects |
| --- | --- | --- |
| Review syntax, edits and projections | Core | Callers supply the input. Keep direct uses of `std::fs`, `std::env`, `std::net` and `std::process` out of Core so the GUI and CLI agree. |
| Markdown parsing | Core's `mdast` | Only this module translates pulldown-cmark events into a tree. Rendering and review logic share its byte spans. |
| Review delimiters | Core's `marker` | The block scanner and grammar recognize the same comment boundaries. Edits use the same byte widths to remove markup. |
| Clean text and source offsets | Core's `clean` | Grammar classifies marks and sections map clean text back to source bytes. Both can run before the review document exists. |
| Reporting markup problems | Core's `diagnostics` | Parsing, review assembly and edit errors share diagnostic codes, severity and source locations. Neither diagnostics nor edit errors need a review document. |
| Waiting for a review | Backend's `reviews` | The registry calls the broker. Both use `id::Id` so the broker can identify a waiter independently of file watching. |
| Saving an open document | GUI's `Document` and backend's `files` | Only `document` in the GUI calls `write_document`. It chooses a version check or explicit overwrite. Calling `write_atomic` directly would bypass conflict handling. |
| Overwriting a changed file | GUI's disk notice and close dialog | Only `App::disk_notice` and `App::decide_close` can request `Write::Overwrite`. `Document::save` translates it to `SaveIntent::Overwrite`. Automatic exit, keyboard save and feedback preview use `Write::IfUnchanged`. |
| Undo and redo | GUI's `change` | `change` and `edit` work on text without depending on `document`. The editor and the document use the same `HistoryStep` for undo and redo. |
| Opening files | GUI's `platform::picker` | Only `platform` uses `rfd`. The app supplies a channel to its injectable `Picker` and opens the returned paths. AppKit runs on the calling thread and Linux waits for the portal on a worker. |
| Key bindings | GUI's `bindings` | Key definitions, matching and label formatting need only egui and Rust's standard libraries. The editor and native menu use them directly. `shortcuts` re-exports the public names. |
| Shortcut help | GUI's `shortcuts` | The window passes the active `Mode` and handles tour requests. Help and hints are independent of `app` and `open_documents`. Previews keep Review help but hide the hint strip. |
| Links to other documents | GUI's `review` | Review uses `ui::file_name` for tooltips and asks the window to open the target. It never needs to look up open tabs. |
| Word counts and feedback | GUI's `open_documents` | Each tab owns its counts and saved feedback preview. The window passes `&ReviewBroker` to the controls and delivery code. They can check for a waiter and resolve it without importing the file-watching registry. |
| Changes since a handoff | GUI's `open_documents` and `review::round` | The tab tracks the last revision compared. When a matching parse arrives, it asks `Document` whether any intervening revision came from disk. Review compares text and parsed markup without depending on the live document or tabs. |
| Heading navigation | GUI's `open_documents` | Each tab stores its current heading, picker selection and pending editor focus. The outline draws from the tab's parse. The tab decides when to parse without importing the outline. |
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
The `overwrite_decisions` check matches each overwrite reference to its
enclosing method. This keeps automatic exit separate from the confirmed
save in the same module. The exit conflict test also checks that a newer
file survives when the window closes without asking.

The scan catches an aliased `std::fs::read`, but misses `path.exists()`.
It also skips unused manifest dependencies and macro expansions. Keep
[Clippy's method and type restrictions](../clippy.toml) and behavioral tests
for conflicts, undo and external edits.

## Adding the next rule

Start with a specific dependency that would undermine a design decision.
Explain the alternative in `.because(...)` and try one forbidden import to
confirm the test fails. For a necessary exception, use `.ignoring_use(...)`
on the narrowest module and target. Record why it exists here.

The `must_be_acyclic_between` checks include new top-level modules
automatically. To check the crate map itself, use `reading_dependencies()`
separately and filter to direct dependencies. This keeps transitive
packages out of the source rules.
