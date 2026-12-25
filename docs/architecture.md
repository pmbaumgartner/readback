# Readback architecture

Readback ships the CLI, terminal reader and agent skill. Readback Desktop
ships separately. Both compile Core and the backend for review and file I/O.
Only Desktop serves the app socket. Terminal reading and agent setup use
the profile without starting Desktop. Each product owns its own install
record and notices, outside the profile’s data directory. See the
[release guide](releases.md) for package and protocol versioning.

The terminal reader lives in the CLI. Core maps original and proposed text
back to source blocks. The reader wraps each block into terminal rows and
keeps positions in the unwrapped text so changing pane width preserves a
search match. For an inline edit, Core's character map locates the search match
in the source paragraph. Only the draft's rows rewrap while typing. Saving
replaces the paragraph's source range and checks the new parse before writing.
Ratatui draws the visible rows. The layout keeps emphasis and Markdown roles
separate from the light and dark palettes. Changing themes repaints the visible
rows without reflowing the document. Page turns use the visible range of
wrapped rows. A heading stays with up to two rows of the following block.
Tables and code blocks repeat their labels across page breaks. The reader
paints these labels and count bars separately so search and editing keep
their original byte offsets.

The document uses the pane width with two cells on the left for markers
and three on the right. Discussion and footnote rows are indexed separately
by source block. Below 104 columns they interleave with document rows.
Wider panes allocate a right margin when a discussion or footnote opens.
The optional pinned outline shares that margin until 132 columns, when it
moves to the left. The reader tracks the first visible word across reflows
so closing the margin restores the original line. Each frame records
the clickable rectangles it draws.
A press and release on the same target dispatch the existing review actions.
Dragging, scrolling, resizing or a file update cancels the pending click.
The contents list and progress bar share the same section index. The bar
uses wrapped section lengths and the visible document range. Each
table, diagram or code block retains its source block ID as the layout changes.
The expanded view wraps just the selected block and can display its original
Markdown without moving the reading position. For tables, diagrams, images
and rules, layout keeps the Markdown node or its index so it can redraw that
block at a different width. The CLI draws a small subset
of Mermaid in terminal cells and falls back to the fence for unsupported
syntax. Local PNG and JPEG previews use the backend's bounded asset reader
and a per-document cache. The normal renderer draws two pixels per cell.
On Unix the reader asks at startup whether the terminal supports Kitty
graphics. It waits up to 100 ms, ending the wait on a device attributes
reply or the first input event. With graphics support,
each visible picture is sent before the frame that first shows it, or once
input pauses if more is waiting. Scrolling and shrinking then only move and
crop it. When its window reconnects, Rex resends every picture a terminal
holds as raw pixels. To keep that short, an opaque picture is sent without
alpha and no larger than its cells can show. A window that grows stretches
the copy it has until a larger one arrives. Losing focus frees the pictures
off the page.
The event loop handles each new size itself because Ratatui would erase the
whole screen, which deletes the terminal's images. The block preview stays
underneath in case the terminal drops one. A picture takes up to 24 rows
on the page and can fill the window in the expanded view.
Line focus and the file panel fade a picture by stretching one translucent
pixel over it, which avoids sending a dimmed copy. The panel also crops any
picture that would cover it.

Crossterm sets up the terminal. One decoder handles the input stream from
startup through exit. It separates terminal replies from keys, mouse events
and bracketed paste decoded by `terminput`. It queues early input and keeps
partial events across the startup deadline, including split keys and late
terminal replies.

The backend watches the file and checks its version before each save,
including undo. A version conflict pauses automatic reload until the reader
acknowledges it. Ordinary error messages leave live updates running.
A separate store in the profile's `terminal` directory remembers the
terminal theme and up to 64 reading positions without writing GUI state.

Document saves and state updates take an advisory lock on the containing
directory before reading and hold it through the atomic rename. The directory
survives replacement of the file. Readback writers in the same directory
take turns across processes. External editors can still write during a save.

The opt-in `system` theme on Unix sends OSC 10, 11 and 4 with the graphics
probe. The decoder keeps consuming late replies after a manual theme switch.
Mode 2031 notifications trigger a fresh color query, with bursts combined.
On exit the reader disables notifications unless the terminal reported them
already enabled. With `NO_COLOR` it skips this path entirely.

Until a background arrives the reader uses the saved or detected theme.
It derives fills and adjusts text contrast at the output color depth,
falling back to a built-in palette when necessary. Discussion and footnote
rows track the full palette separately from their layout so even a change
between two dark themes refreshes their colors without resetting scroll.

For `read` and terminal `handoff`, `target` separates the heading fragment
from the document path and checks for filename collisions. Core assigns
heading IDs. A live reader matches the requested source block to a visible
heading in its current projection. A proposed heading can be visible there
even though a fresh reader starts on the original text.

Every backend checks for a live reader first. Only a new reader or a manual
command needs `reader::launch_argument`, which checks the original view
before calling `Target::path_with_fragment`. The member check keeps that
call in the reader. On startup the reader restores the saved position
before making the jump.

`panes` chooses one backend before anything opens. With several enabled, each
reports how far up the caller's ancestry its pane process is, and the nearest
wins. Panes inherit variables such as `REX_BLOCK` from the terminal around
them, so those alone never select a pane. If no process matches, an inherited
terminal that denied access is reported, and then Rex can search by session.

When a file needs a new reader, `placement` chooses the destination
before starting it. Each backend supplies the verified agent pane and any
other live reader in the layout. The first split uses the configured side
and ratio. Stacking splits the reader below itself at 50%. Both checks use
the target pane's cells, since the caller may have no terminal. A small
or unknown size selects a tab. A failed launch never triggers a second one.
For separate tabs, the reader registry can store the originating window
alongside the pane ID and file. This lets repeat handoffs find that reader
without extending reuse to unrelated windows.

For tmux, the CLI matches `list-panes` process IDs against the caller's
ancestors and passes the reader to `split-window` or `new-window` as separate arguments, so no
shell runs. Pane IDs repeat across servers, so a saved ID includes the
server's socket and process. `#` is doubled in the pane title because tmux
runs `#(...)` as a command. By default tmux ignores OSC 52 from a pane, so the
reader also copies with `load-buffer -w`.

Zellij reports no process IDs. The CLI requires a `zellij` process among the
caller's ancestors before it trusts `ZELLIJ_PANE_ID`. `zellij run` starts the
reader without a shell. For a new tab, `action new-tab` returns a tab ID.
The CLI finds the pane in that tab by its unique reader name.
With `--no-focus` a new pane always opens to the right
or below, so `move-pane` then puts it on the other side if needed. When a
sandbox blocks the socket, Zellij only says that no session is active. With its
server among our ancestors, the CLI reports that as denied access.

Herdr's own split starts a shell. The CLI instead sends `layout.apply` to
Herdr's socket, which starts the reader directly in a background tab. When
`pane.layout` shows enough room, `pane.move` puts it beside the agent or under
a reader. `pane.swap` covers left and above. The
caller's pane is matched by the process ID in `pane.process_info`. Pane IDs
change when a pane moves between workspaces, so a saved ID uses the terminal's
ID.

Neither handoff learns the new reader's process ID, so it passes a random name
in `READBACK_READER`. The reader's socket and the saved ID use that name. It also
rejects a pane from a later session that reuses the same ID.

All handoffs track the file and pane independently of the heading.
Each backend locks its own registry across lookup and creation. Rex checks
the executable and window, reads the target block's `size` and uses `split`
or `window new`. For cmux, the CLI uses `system.top` to
match a terminal's process roots against the caller's ancestors. Explicit
workspace and surface UUIDs can target a terminal from a background session.
`pane.list` supplies the grid and the containing pane ID. `surface.split`
and `surface.create` run a quoted one-shot command. Only the newly created
surface receives a name, so reuse preserves custom names.

If Rex cannot verify an inherited pane by process ancestry, the CLI runs
the embedded `packages/cli/src/rex/agent.lua` through `rex do`. Explicit
targets bypass discovery. The script attaches to each session in one Rex
process and checks the foreground process against the owner of the chosen
resume record. Only a complete scan with one match returns pane IDs.
The CLI checks placement and rechecks that agent under the reader lock
before reusing a reader or splitting the pane.

By default Codex runs commands in a server shared by all its sessions, so they
have no link to a pane. It reports a resumed or forked session to Rex at once,
but a new one only when its first turn ends. `/new` and `/clear` withdraw the
previous record. If the scan is `missing`, the CLI compares the time in the
session's UUIDv7 with each Codex pane that has no record. The process must have
been running when the session was created, and Rex must show that the current
turn started afterwards. If several panes qualify, it prefers one that launched
within the five seconds before the session, then one in the caller's directory.
Anything but a single pane returns a manual command. Without a status from Rex,
only the launch time counts. `ps` drops fractions of a second, so the CLI allows
one more. Subagents are skipped because their `CODEX_THREAD_ID` differs from
`CODEX_SESSION_ID`. The recheck requires the same process ID.

Other tools can run the same lookup from the repository root. Pass the
session UUIDs available to the tool together, so matches in two different
panes remain ambiguous. For Pi sessions opened outside the session directory,
also pass `pi_file` with the absolute path from `PI_SESSION_FILE`.

```sh
rex do packages/cli/src/rex/agent.lua pi="$PI_SESSION_ID" --json
```

The arguments are `codex`, `claude` and `pi`. The result has a `status` of
`missing`, `ambiguous` or `found`. Only `found` includes `agent`,
`session_id`, `window_id` and `block_id`. With `codex`, `missing` can include
`unreported`, a list of Codex panes without a session record. It is not a match. Failed API calls and timeouts
stop the script with an error. Resume commands and their environment stay
inside the Rex process.

For a repeat jump the CLI contacts the reader through its own Unix socket in
the private terminal directory. Every backend except Rex also requires this handshake
for an unanchored handoff, with an empty slug to preserve the current view.
The reader checks the pane ID and path, refuses jumps during input, and
acknowledges a successful jump after drawing it. A caller waits for the
reader's greeting before sending the target so an expired connection
cannot leave a pending jump behind.

Each arrow points to a direct dependency between production crates. The
[distribution test](../packages/architecture/tests/distribution.rs) reads
this diagram and fails if it differs from the normal and build dependencies
Cargo resolves.

```mermaid
flowchart TD
    GUI --> Backend
    GUI --> Core
    GUI --> Pele
    CLI --> Backend
    CLI --> Core
    Bundle --> Backend
```

## Boundaries we enforce

The CLI and Bundle must build without Desktop. The [distribution
test](../packages/architecture/tests/distribution.rs) follows Cargo's resolved
normal and build dependencies from each root, including unused declarations
and renamed packages. It rejects the GUI, Pele, QuickJS and the listed
windowing libraries. Image decoding stays available to both readers.
The check includes all target branches because Cargo otherwise selects
build tools for the host, even when inspecting another target. It excludes
dev dependencies and uses the release's default features.

Terminal owns the installer and the default download link. Desktop tags
test and ship the published installer. The [promotion
test](../scripts/tests/distribution.sh) exercises releases from different
checkouts. On Linux, the packaged app test removes each Desktop file in
`Product::owned` in turn and checks that the installer restores it without
replacing the CLI or changing the viewer preference.

`InstallRecord` in the backend's `profile` names the files an installation
keeps in its resources. The bundler and CLI use those constants, and
`install.sh` repeats the names. On x86_64 and ARM64 Linux, a CLI contract test runs the
installer with a separate command directory, then uninstalls. It fails if
the two disagree about the identifier, version or command link. The macOS
package test covers the app path.

Core, the backend, the CLI and the GUI each enforce acyclic dependencies between
their top-level modules. Submodules count toward their parent. For example,
Core's grammar uses `structure` to skip literal Markdown. Both get their
delimiters from `marker`, so `structure` can run independently of the grammar.
These checks leave out each crate's root file.

The CLI's root, `main`, parses arguments and dispatches commands. No other
CLI module may use anything defined there. They share `failure` for exit and
error codes, `paths` for arguments and quoting, `output` for JSON and
`installation` to find the current package and profile. Setup and uninstall
share `confirm` for previews and prompts.

Only `main`, `handoff` and `uninstall` may use `desktop`, which finds,
launches and talks to the app. Reading and setup get the profile from
`installation`, so they work without Desktop.

In the GUI, `app` owns the window. Its `close`, `header`, `navigation` and
`sidebar` submodules implement parts of `App` and can share its private
state. The window coordinates the tabs and controls. A tab can update its
parse, word counts and feedback without depending on the window.

### Terminal reader

The [source check](../packages/architecture/src/lib.rs) and
[member check](../packages/architecture/tests/members.rs) reject cycles
between top-level CLI modules and separately between children of `reader`.
Neither allows exceptions for cycles. Each child includes its descendants.
The parent owns the terminal session and shared `Reader` state. It participates
in the top-level check and sits outside the check between its children.

Each arrow below shows a selected direct dependency between children of
`reader`, including method calls and field accesses.

```mermaid
flowchart LR
    input --> action
    footer --> action
    review --> action
    view --> action
    input --> buffer
    edit --> buffer
    input --> document
    edit --> document
    view --> navigation
    navigation --> text
    view --> layout
    view --> footer
    view --> input
    view --> composition
    composition --> comments
    comments --> review
    comments --> layout
    footnotes --> composition
    footnotes --> layout
    mouse --> pointer
    mouse --> layout
    view --> graphics
    graphics --> images
    footer --> pointer
    footnotes --> pointer
    pointer --> layout
    layout --> figures
    layout --> syntax
    figures --> block
    syntax --> block
    block --> text
```

`composition` owns page breaks, scrolling and the visible range. It asks
`comments` for inline row ranges and conversions between document and
screen rows. The view passes the page end to `comments` when placing
controls. `input` coordinates visibility changes with pagination.

`review` locates phrases and computes highlights. `comments` decides when
the visible passage can replace a quote and styles expanded footnote rows.
`footnotes` handles citation navigation and margin placement. Both use
`layout::Citation` for plain labels and text.

- `action` lists what a reader can do and the one key for each. The page,
  menus, footers and Help read their keys from it. The view adds the labels.
- `buffer` handles text selections, insertion and deletion by grapheme.
  `edit` maps the line-editing keys that every text box shares.
  `input` dispatches key commands and wraps the comment and search boxes.
  It tries an open panel's own keys first, then the shared keys that scroll,
  close and open Help.
  It does not import the view. Neither paragraph editing nor document saves
  import `input` or the view.
- `layout` maps Markdown to page rows and resolves footnote citations.
  Pointer targets store those citations. The view and navigation use
  `text` for cell widths and clipping. Layout, blocks, diagrams, syntax
  highlighting and text measurement can use emphasis modifiers and image
  previews, but leave the palette and live reader state to their callers.
- `images` decodes pictures and paints the block preview. `graphics` owns
  the Kitty commands and tracks what the terminal holds. Painting only
  records which picture rows are visible. The parent sends the commands
  after each frame.
- `footer` pairs each tappable label with its action and registers the
  complete label's cell range when painting it. File names, notices and
  clipped labels have no actions.
- `pointer` is the hit map. It records which cells carry which target and
  tracks a held press. Its allow-list covers rectangles and the values
  targets carry, so it cannot name `Reader`, its modes and notices, the
  command modules, styled text, the screen buffer or Unicode width
  measurement. `mouse` turns clicks, drags and the wheel into commands on
  `Reader`, so modules that only draw targets don't depend on those commands.
- Only `reader`, `document` and `images` reference the backend directly.
  The parent opens the file, watches for changes and stores preferences.
  `images` loads previews through `read_asset`. `document` owns reload,
  feedback verification and saving. A failed undo leaves the previous
  text available until a new version loads.

`document` owns the file snapshot, its parse, the undo text and the feedback
preview for that revision. The terminal wraps the preview to fit the pane
and checks the disk version before copying the same lines. Sibling modules
can read the snapshot and parse. Private fields protect the version used
for conflict checks. Both architecture checks reject siblings that name
`Revision` or `Reader::new` to build a replacement. The member check also
catches `Self::new`. Neither sees `<Reader>::new`.

The Reply shortcut, action menu and discussion buttons use
`Reader::actions_available`. When the file changes, the reader hides those
buttons and waits for a reload before starting a reply. The command checks
again before moving the selection or taking a draft. A reply already in
progress stays editable. Tests exercise all three ways to reply before
and after a discussion disappears.

`document` matches interrupted drafts across revisions. A passage must
still be the selected target and its Markdown must be unique in both versions.
A reply follows a unique thread on the same passage, allowing new messages.
Both kinds of draft require confirmation when the match fails.

`edit` uses the same character mapping check for offering and starting an edit.
It parses a proposed paragraph and validates the parse before handing
both to `document`, which writes it without depending on `edit`. Only those
two modules may name `ParsedText`.

The source check requires `Change` and `Reader::commit` to stay private to
`document`. Input requests a task toggle with a `TaskMarker`. The document
applies it to the current snapshot and records that undo must wait for the
original view. Comments and decisions use Core's `ReviewSourceEdit`.
Paragraph saves reuse the parse that `edit` validated.

The terminal save rule permits only `reader::document` to reference
`files::write_document`. Every save, including undo, uses
`SaveIntent::IfVersion`. The rule forbids direct references to
`SaveIntent::Overwrite`, `write_atomic` and `std::fs` throughout the reader.
Conflict tests check which version is supplied and what survives on disk.

### Core, backend and GUI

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

Run `cargo test --locked -p readback-architecture` for all architecture
checks. They also run in `./dev check` and CI through
`cargo test --workspace --locked`.

- `cargo test --locked -p readback-architecture --lib` scans the source and
  takes under a second once built.
- `cargo test --locked -p readback-architecture --test distribution` checks
  the Terminal dependency trees and the crate diagram. Terminal release jobs run this test directly.
- `cargo test --locked -p readback-architecture --test members` resolves the
  CLI's method calls and fields with rust-analyzer. It takes about a
  minute without an index, about 30 seconds after a source change and about
  a second otherwise. The index is kept under `target`.
  [`rust-toolchain.toml`](../rust-toolchain.toml) installs rust-analyzer and
  the `rust-src` it needs. The check fails without either.

For the reader's buffer, rendering, interaction and conflict tests run
`cargo test --locked -p readback-cli --bin readback reader::tests`.

The [architecture test](../packages/architecture/src/lib.rs) uses `archrules`
to check production source references across platform branches. It skips test
code. A missing internal module or an unused exception fails the check.
The `overwrite_decisions` check matches each overwrite reference to its
enclosing method. This keeps automatic exit separate from the confirmed
save in the same module. The exit conflict test also checks that a newer
file survives when the window closes without asking.

The source scan catches an aliased `std::fs::read`, but misses
`path.exists()` and calls such as `self.key(...)` across separate
`impl Reader` blocks. The member check resolves calls for the host's
default configuration. Within the reader it counts each method toward
the module whose file holds its body.
Trait implementations and associated constants count toward their type's
module. These two source checks miss unused manifest dependencies and
the code a macro writes itself. Keep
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
