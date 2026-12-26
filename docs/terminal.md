# Terminal reader

Run `readback read draft.md` in a terminal or a split pane beside your agent.
It opens directly to the text and remembers your paragraph when you quit.
You can read without running the desktop app or an agent.

Try the [salt marsh tour](tour.md) with `readback read "$(readback tour)"`.

## Shortcuts

| To | Press |
| --- | --- |
| Page forward or back, or scroll one row | `Space` / `b`, or `↓` / `↑` |
| Move to the next or previous block | `→` / `←` or `j` / `k` |
| Check or uncheck the marked task | `Shift+T` |
| Show the full file path, then copy it | `i`, then `y` |
| Open actions for a block or note | `Enter` |
| Open the next or previous discussion | `.` / `,` |
| Accept or reject a suggestion, save and open the next discussion | `a` / `x` |
| Undo the last save | `u` |
| Resolve an open discussion without a suggested edit | `r`, then `Enter` |
| Comment on a passage or ask a question about it | `c` or `Q` |
| Cycle through Auto, All, and Hidden comments | `m` |
| Switch between light and dark | `t` |
| Focus on one passage or toggle quiet reading | `f` or `z` |
| Jump to a heading or pin the outline in wide panes | `o` or `Shift+O` |
| Find text | `/`, then `n` / `N` for matches |
| Return after a heading or section jump | `Backspace` or tap `◆` |
| Show where links go, then copy the addresses | `l`, then `y` |
| Edit the current paragraph | `e`, then `Enter` to save or `Esc` to cancel |
| Start a new line in an edit or comment | `Alt+Enter` or `Ctrl+J` |
| Show the proposed or original text | `p` |
| Reload the file from disk | `R` |
| See all keys, return to reading, or quit | `?`, `Esc`, or `q` |

**The same keys work in every panel**, including an open discussion. `Space`
and `b` turn the page, `g` and `G` go to the start and end, and `?` opens Help.
The menu shows each action's key, which also works without opening the menu.
Press `Esc`, `q` or the key that opened the panel to close it. Closing Help
returns you to the panel it covered. In an expanded picture, `g` switches
resolution instead.

## Reading controls

In Review or the terminal, press **`f`** to keep one line at eye level. Use
`↓` and `↑` to bring the next or previous line to the blue mark. Click a line
to read from there. Press `f` again to restore the page’s usual contrast.

The terminal keeps the whole passage bright, along with any discussion shown
with it, and fades everything else. A picture counts as one line unless it's
taller than the pane. Desktop also fades the other lines of the paragraph.

**Check off a task** in desktop Review or the terminal by clicking its box.
You can also use `j` or `k` to mark a task and press **Shift+T**. Readback
saves the change immediately. Tap **Undo** in the save notice, press `u`
in the terminal, or use `⌘Z` or `Ctrl+Z` on desktop. Tasks in previews are
read-only. If a suggestion changes the box, review that suggestion first.

## Jump to a passage

To start at **Open questions**, append its heading ID to the filename.

```sh
readback read 'draft.md#open-questions'
readback handoff 'draft.md#open-questions' --viewer terminal
```

Use the same IDs as Markdown heading links. A second **Open questions**
gets `#open-questions-1`. The heading takes priority over your saved
paragraph. Press **Backspace** to return to it. If the heading is missing,
open the file without the anchor and press `o` for Contents. A filename
that already exists takes priority, even if it contains `#`.

The navigation line or footer shows the folder and filename. Tap the path
or press `i` to see the full path on the machine running Readback. Press
**Esc** to return to the same line. The shortcut also works in quiet mode.

Use `[` and `]` to move between sections, `1`–`9` to jump to a numbered
section, or `o` for every heading. The running heading follows your
subsection. Each segment of the progress bar reflects the length of a
section. The bright stretch shows what's on screen. Tap a segment to jump.
After a section or heading jump, **press Backspace or tap ◆** on the bar to
return to your passage. Each new jump replaces the previous mark.

Use `j` or `→` to move by passage in focus mode.
When a table stacks its fields vertically, these keys move one line at a time,
including wrapped text. Use `k` or `←` to retrace your steps.
Tap **↓** in the margin to jump to the first unseen line. Outside stacked
tables, `j` and `→` also make that jump when the arrow appears.
Press `f` again to skim by whole blocks.
Press `z` for quiet reading. If the document has suggestions, the progress
bar shows **Original** or **Proposed**. Press `p` to switch views.

**Space** turns the page and `b` goes back. The reader fills the available
space and keeps headings with their first two lines when possible.
Tables that continue on the next page repeat their column headings.
Code blocks repeat the language label.
Two-column tables with nonnegative integer values under **Count** show
proportional bars when space permits. Press `d` to toggle them.

Text fills the pane by default. Press `o` to jump to a heading. In panes
at least 104 columns wide and 20 rows tall, press **Shift+O** to pin the
outline for this session. Press it again to hide the outline. At 132
columns the pinned outline moves to the left.

Tap a footnote reference to read it in context. With no active search,
`n` opens a visible footnote. Press **Esc** to return to your place.
Pinning the outline also shows footnote previews in the right margin.

## Discussions and touch controls

**Click or tap anywhere on a marked paragraph** to open its discussion.
Tap the passage again or press **Esc** to return to your place. Below 104
columns, comments open under the paragraph. In wider panes they open
on the right. Scroll there to read a long thread while
the passage stays put. In a very short, narrow pane, the latest reply
appears in a compact panel.

Tap the comment count or press `m` to cycle through **Auto** (open one
passage at a time), **All** (show every discussion), and **Hidden** (hide
markers and discussions). Each session starts in Auto. Tap **Reply** on
the thread you want. **Menu** includes **Ask a question** and either
**Resolve thread…** for a discussion or **Exact Markdown** for a suggestion.

In terminals that forward mouse events, you can also tap a paragraph
for its actions, tap a figure to expand it, or use the scroll wheel or
a vertical drag to move through the page. Touch works when the terminal
forwards taps and swipes as mouse events.

## Tables, images and diagrams

Press `v` to expand a visible table, code block, picture or diagram. Use
`←` and `→` to move between figures, **Enter** to switch between the preview
and its Markdown, and **Esc** to return to your place. On a phone you can
also select the figure with the arrows and choose **Expand** from its menu.

The reader previews standalone PNG and JPEG images in the document folder
or its subfolders. Other images show their alt text. It never fetches images
from the web. Pictures appear at full resolution in terminals with Kitty
graphics support, such as Ghostty, Kitty and Rex, and as colored blocks
elsewhere. Expanding a large picture fits it to the window, and `g` switches
between the two versions. Simple Mermaid flows and sequences use text and
arrows. Pie charts use labeled bars with counts and percentages.
Unsupported diagrams stay visible as code.

## Colors

To switch between light and dark, press `t`. By default Readback remembers
your choice when you quit. With no saved choice it uses the terminal's
`COLORFGBG` hint when available and otherwise starts dark. The desktop app
has its own setting.

**To follow your terminal's colors**, try `readback read draft.md --theme system`.
To make this the default, set `theme` under `[terminal]` in
`~/.config/readback/config.toml` (or `$XDG_CONFIG_HOME/readback/config.toml`).

```toml
[terminal]
theme = "system"
```

On Unix, Readback asks the current pane for its background, text and accent
colors. It adjusts them for contrast and uses a built-in theme if it can't
get a readable palette. Terminals that report color changes update the page
in place. For other terminals, reopen the document to refresh the colors.

Both the setting and `--theme` accept `system`, `light` or `dark`. The flag
wins for that session. While following the terminal or using a configured
theme, `t` switches only for the current session.

The reader uses 256 colors unless the terminal advertises 24-bit color. If
yours supports it but colors look coarse, which can happen over SSH, set
`COLORTERM=truecolor`. With `NO_COLOR=1`, Readback skips color queries
and uses reverse video and underlines for matches.

## Phones and narrow panes

**On a phone or in a narrow pane**, scroll with `↑` / `↓` and move between
blocks with `←` / `→`. Press **Enter** to see what you can do with the
highlighted passage. Use `↑` / `↓` to choose, `Enter` to open and `Esc` to go
back. If you choose **Edit paragraph**, press `Enter` again to save.

On a marked passage, choose **View discussion**. Use `←` / `→` to switch
notes and `Enter` to reply, ask a question or review a suggestion. **Accept**
and **Reject** save immediately and open the next note. When the keyboard
shrinks the pane, a short excerpt stays above your reply.

The footer keeps `.` for the next note, `↵` for the menu and `?` for help
in view as the pane narrows. Open the menu to switch themes, change which
notes you see or compare the original and proposed text. **Original** and
**Proposed** name the view you're reading. When the last suggestion is
gone, Readback returns to **Original** so you can check tasks again.

## Edit a paragraph

To fix a typo, press `/`, type the word, press `Enter`, then `e`. Only this
paragraph shows its Markdown. Type over the selected word and press **Enter**
to save. `Ctrl+S` also saves. Press `Alt+Enter` for a new line, or `Ctrl+J` if
your terminal keeps `Alt+Enter` for itself. If a match crosses formatting, Readback pauses with no selection.
Press `Enter` or move the cursor to edit the Markdown by hand.

You can edit a single paragraph, including a simple quote or list item.
Passages with review markup stay protected. If the file changes while you
type, use `Ctrl+Y` to copy your draft. `Esc` or `Ctrl+C` asks whether to
discard your changes. Press `Enter` to discard and reload or `Esc` to keep
editing.

## While typing

Use the same keys in comments, questions, replies, paragraph edits and search.

| To | Press |
| --- | --- |
| Move to the start or end of the entire draft | `Ctrl+A` / `Ctrl+E` |
| Move back or forward one character | `Ctrl+B` / `Ctrl+F` |
| Move back to a word’s start or forward to its end | `Alt+B` / `Alt+F`, `Ctrl+←` / `Ctrl+→` or `Alt+←` / `Alt+→` |
| Delete the character under the cursor | `Ctrl+D` |
| Delete back to a word’s start | `Ctrl+W` or `Alt+Backspace` |
| Delete forward to a word’s end | `Alt+D` |
| Delete everything before the cursor | `Ctrl+U` |
| Delete to the end of the line, keeping the line break | `Ctrl+K` |

Word shortcuts skip whitespace, then cross one word. A path like
`src/main.rs` counts as one word. In `Check src/main.rs again.`, press
`Alt+B` twice from the end, then `Alt+D` to remove just the path.
Wrapping a line to fit the pane leaves these shortcuts unchanged.

`Esc` or `Ctrl+C` closes the box. In an edit, comment or reply, `Ctrl+Y`
copies your draft and keeps it open.

After canceling an edit, comment, or reply with `Esc` or `Ctrl+C`, press `u` immediately to
reopen the draft at the same cursor position. Another command or a change
on disk clears that option. Restoring a draft leaves the file unchanged.
You can still undo your last save.

## Review a passage

To review a paragraph, move to it with `j` or `k` and press `c`. If a note
already highlights part of the paragraph, `c` opens a reply. If several
notes are marked, choose one with `←` or `→` and press `c` again.
Type your comment and press **Enter to save it in the Markdown file**. If you have a question,
start with `Q:` as in `Q: How did you count the flock?` Press `Alt+Enter` or
`Ctrl+J` for a new line. Pasted line breaks are kept. Press `s` to preview pending
feedback. The preview opens with your first pending response in view.
Use `↑` and `↓` to read the full message. Press `y` to copy the entire
message for your agent, regardless of where you scrolled. If your terminal
blocks clipboard access (OSC 52), ask the agent to run
`readback feedback draft.md --json` in the same directory.

The header shows how many items are waiting on you and how many are
waiting on the agent. Saving a reply updates these counts. The
`s preview` shortcut stays visible while you have feedback to share.
Saving alone never sends a message.

If the file changes while you're reading a discussion, press `Esc` to
reload before replying. If it changes while you write, press `Esc` to
reload and `c` to resume. If Readback can't identify the original passage
or discussion with certainty, it shows the old and new destinations.
Press `Enter` to reopen the draft there, then `Enter` again to save.
Press `Esc` at the prompt to keep the draft and choose another destination.
A kept draft isn't in the file yet, so Readback asks before you quit.

Press `.` or `,` to visit notes and `c` to reply. When a discussion has
no suggested edit, tap **Resolve…** or press `r`. Check how many comments
will be removed, then press **Enter** or tap **Resolve & save**. This
removes the thread and its highlight from the file, keeps the passage,
and updates the pending counts. Press `u` to undo.

Suggestions show removed text with `−` and added text with `+`. Tap **Accept**
or press `a` to use the proposed text. Tap **Reject** or press `x` to keep
the original. **Either choice saves immediately** and covers every edit in
that suggestion. Press `u` or tap **Undo** to undo your last save before
another change arrives.

Readback opens the next discussion in document order, including comments
and questions. Press `c` to reply or `.` to skip a note without deciding.
Use `,` to go back. After the last note, Readback wraps to the first open
discussion. Press `Esc` to return to your reading position. Readback returns
there automatically when no notes remain. Quitting never sends feedback or
approves the draft.
