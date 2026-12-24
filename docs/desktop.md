# Readback Desktop

[Install Desktop](install.md#add-desktop) for a separate window or a review that waits for your decision.

Launch **Readback** from Applications on macOS or your app menu on Linux. Choose **Take the tour** to open [A field guide to the salt marsh](tour.md). Click “a while” and choose **Accept** to give every team ten minutes to count birds.

Drag your own Markdown file into the window. To open it from a terminal, run `readback open draft.md` in the file’s folder, replacing `draft.md` with your filename.

Use **Review** to read and comment or **Edit** to change the Markdown directly. Edits save automatically. Press `?` in Review for shortcuts.

## Reading controls

In Review or the terminal, press **`f`** to keep one line at eye level. Use
`↓` and `↑` to bring the next or previous line to the blue mark. The surrounding
text fades, even within a paragraph. Click a line to read from there. Press
`f` again to restore the page’s usual contrast.

**Check off a task** in desktop Review or the terminal by clicking its box.
You can also use `j` or `k` to mark a task and press **Shift+T**. Readback
saves the change immediately. Tap **Undo** in the save notice, press `u`
in the terminal, or use `⌘Z` or `Ctrl+Z` on desktop. Tasks in previews are
read-only. If a suggestion changes the box, review that suggestion first.

## Review a draft with your agent

After [setting up your agent](agents.md), run `readback handoff draft.md --viewer desktop` or ask your agent to open a draft in Readback Desktop.

**On the desktop**, for an existing draft, click **Copy path** in Readback and paste the path after “Open this file in Readback for my review.”

1. Select a passage and choose **Comment**. Type a request like “Add an example here.” Choose **Save** to write it to the file.
2. Choose **Send feedback** to preview your message. Choose **Send to waiting session** if available. Otherwise, choose **Copy message** and paste it into chat.
3. Keep the tab open. When the agent updates the file, choose **Review changes**. Click a suggestion and choose **Accept**, **Accept with edits**, or **Reject**.
4. To sign off, tell the agent in chat or choose **Approve…** → **Approve** if it’s waiting. Approval accepts the agent’s recommendations on unanswered questions.

## Save a clean copy

Click the word count in the toolbar and choose **Copy clean Markdown**.

You can also export from the terminal. Replace `draft.md` with your filename and choose a new name for the output. The export includes pending suggestions and removes review markup.

```sh
readback show draft.md > clean.md
```
