# Readback

Readback is a desktop Markdown editor for reviewing drafts with a coding agent. Select a passage, ask for a change, and decide which edits to keep. Comments and suggestions stay in the Markdown file as CriticMarkup.

## Install

Readback runs on Apple silicon Macs with macOS 14 or later and on x86_64 Linux with glibc 2.35 or later (Wayland or X11).

```sh
curl -fsSL https://github.com/pmbaumgartner/readback/releases/latest/download/install.sh | sh
```

If your shell can’t find `readback`, add `export PATH="$HOME/.local/bin:$PATH"` to your shell profile and open a new terminal. Linux users can also install a [`.deb` or `.rpm` package](https://github.com/pmbaumgartner/readback/releases/latest).

## Open a draft

Launch Readback and choose **Take the tour** to practice on a sample document. To open your own file, drag it into the window or run `readback open draft.md`.

Choose **Review** to read and comment or **Edit** to change the Markdown directly. Edits save automatically. Press `?` in Review for keyboard shortcuts.

## Review with a coding agent

Install the Readback skill once, then reload your agent’s skills.

```sh
readback skill install
```

1. Ask your agent, “Open `draft.md` in Readback and wait for my review.”
2. Select a passage and choose **Comment**. Write a request like “Add an example here.” Choose **Save**.
3. Choose **Send feedback** → **Send to waiting session**. If the agent isn’t waiting, choose **Copy message** and paste it into chat.
4. Keep the tab open. When the agent updates the file, choose **Review changes**. Accept, edit, or reject each suggestion.
5. To sign off, choose **Approve…** → **Approve** for a waiting session or tell the agent in chat. Approval accepts the agent’s recommendations on unanswered questions.

To export the proposed text without comments or review markup, write it to a separate file.

```sh
readback show draft.md > clean.md
```

Run `readback doctor` to check your setup or `readback help` to see all commands.
