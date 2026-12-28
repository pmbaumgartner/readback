# Readback releases

## 0.2.1

- `readback setup` groups questions under bold headings, highlights answer choices in cyan and lists the affected files together before you confirm. Set `NO_COLOR=1` to keep the layout in plain text.
- Agent instructions now say explicitly to skip Readback for ordinary repository edits and short conversational answers. Run `readback setup` again to update the instructions. Setup leaves customized instructions and linked files alone.

## 0.2.0

- Fixed a bug that could accept or reject several suggestions when you held the key down. After a key saves a change, Readback ignores it until you let go or press another key.
- **Update scripts that use earlier pane flags.** For `handoff`, replace `--rex` with `--pane rex`, `--rex-session S --rex-block B` with `--pane rex:S/B`, `--cmux-workspace W --cmux-surface S` with `--pane cmux:W/S`, and flags such as `--no-rex` with `--no-pane`. For `setup`, replace flags such as `--tmux` and `--no-tmux` with `--panes`, and list every terminal that should open panes.

## 0.1.2

- **Accept or reject a suggestion in one step.** Press `a` to accept or `x` to reject. Readback saves immediately and opens the next discussion, including comments and questions. Press `u` to undo your last save or `Esc` to return to your reading position.
- **Use shell shortcuts while typing.** In comments, replies, edits and search, move by character with `Ctrl+B` and `Ctrl+F` or by word with `Alt+B` and `Alt+F`. Delete the next character with `Ctrl+D`, delete to the end of a word with `Alt+D` or clear the rest of the line with `Ctrl+K`.

## 0.1.1

- Fixed a bug that opened drafts in the wrong Rex session when several Codex conversations shared a server. Readback now uses the Codex thread ID to find the pane that requested the review.

## 0.1.0

- Install the terminal reader, CLI and agent skill separately from Readback Desktop.
- Run Readback on ARM64 Linux. The installer selects the correct archive, and Debian and RPM packages are available for both Linux architectures.
- Run `readback read draft.md` to read, edit and review Markdown. Use `readback setup` to configure agent handoffs in a terminal, tmux, Zellij, Herdr, Rex or cmux.
- Copy feedback, links and file paths from the reader inside tmux with its default settings.
- See local PNG and JPEG pictures at full resolution in terminals with Kitty graphics support, including Ghostty and Rex. Other terminals show a block preview.
- Press `f` to focus on a passage. The whole paragraph, list item, table or code block stays bright with your line marked inside it. Pictures around it, or behind the file path panel, fade at full resolution, and `↓` passes a picture in one step.
- Choose the terminal for one handoff with `--pane`, including `--pane rex` and `--pane cmux`. Use `--no-pane` to print the command instead. Earlier flags such as `--no-rex` still work.
- Choose which terminals open panes with `readback setup --panes tmux,rex`, or `--panes none`. Earlier flags such as `--tmux` still work. Add `--json` to `setup` to use it from a script.
- Scroll, close and get help with the same keys in every panel, including open discussions. **Enter** or **Ctrl+S** saves edits and comments, and **Alt+Enter** starts a new line. Reload moved to `R` and **Ask a question** to `Q`.
- Use an action's key with or without its menu. Press `t` to switch between light and dark, and `Q` to ask about any passage. The menu shows each key.
- Edit text with the same keys in edits, comments and search, including **Ctrl+W** and **Ctrl+U**. **Ctrl+U** now keeps the text after the cursor. **Ctrl+C** closes search instead of quitting.
- See what `readback uninstall` will remove before it asks. Scripts now need `--yes`.
- **Update scripts that read JSON.** `handoff` reports `opened`, `queued`, `reused` or `manual` in `outcome`, with the pane in `terminal` and `id`. A blocked connection has the `reasonCode` `access-denied`. `feedback` names authors in `author`. `doctor` groups terminals under `terminals`, names agents `codex` and `claude` as `setup --agent` does, and exits 1 if your configuration can't load. Errors use the codes `config` and `internal` where they used `app`.
- Add Desktop when you want a window or a waiting review. Existing viewer preferences are preserved.
