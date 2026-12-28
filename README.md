# Readback

**Review your agent’s Markdown draft as soon as it’s ready.** Ask your coding agent for a plan in chat. It writes the file and can open it in a [terminal pane beside the conversation](#open-beside-your-agent).

Leave a comment or question on any paragraph. When you’re ready, ask your agent to read your notes from the same file. There’s no need to copy passages back into chat.

![A reviewer asks for a time limit in a bird survey plan. The agent suggests ten minutes per stop. Pressing “a” in Readback saves the edit and opens the next question with Undo available.](docs/screenshots/review-loop.gif)

## Install Readback

Readback runs on Apple silicon Macs (macOS 14+) and on Linux (64-bit Intel/AMD or ARM64), including Ubuntu 22.04+ and Debian 12+. See the [install guide](docs/install.md) for details.

```sh
curl -fsSL https://raw.githubusercontent.com/pmbaumgartner/readback/distribution/install.sh | sh
```

**Set up your agent during installation.** Press **Enter** when the installer offers agent setup. Choose your coding agent and the terminal reader. If prompted, you can [open Readback beside your agent](#open-beside-your-agent). Confirm the changes and **restart your agent** to load the review skill.

Already installed? Run `readback setup` to get the same prompts.

## Review a draft with your agent

Try this prompt in your agent’s chat.

> Draft a bird survey plan for the salt marsh. Save it as plan.md and open it in Readback.

Your agent writes `plan.md` and runs `readback handoff plan.md`. If Readback doesn’t open automatically, run the command your agent gives you in another terminal.

1. **Pick a passage.** In Readback, use `j` or `k` to move to the instructions for counting birds.
2. **Leave a comment.** Press `c` and type “Set a time limit per stop.” Press **Enter** to save. You can also ask a question by starting your comment with `Q:`, as in `Q: Do we count birds we only hear?`
3. **Check your note.** Press `.` to see your comment alongside the passage. Press **Esc** to return to reading.
4. **Share your feedback.** Back in chat, say “Read my comments in plan.md and suggest an edit.” Or press `s` in Readback to preview your feedback, press `y` to copy it and paste it into chat.

**Saving a comment doesn’t send it.** Readback stores comments and suggestions as CriticMarkup in the Markdown file, so you can close the reader and pick up the review later.

### Review a suggested edit

When your agent updates the file, press `.` to see the suggestion alongside your comment. Press `a` to accept or `x` to reject. **Readback saves immediately and opens the next discussion**, including comments and questions. Press `u` to undo your last save or `Esc` to return to your reading position.

Tell your agent in chat when you approve the whole draft. Quitting never signals approval.

## Practice without an agent

Open a fresh copy of [A field guide to the salt marsh](docs/tour.md) with suggestions already in place.

```sh
readback read "$(readback tour)"
```

1. Press `.` to see the first suggestion. How long should each team count birds?
2. Press `a` to accept “ten minutes” or `x` to keep “a while.” Readback saves your choice and opens the discussion about the bend in the boardwalk.
3. Press `c` to reply, `.` to move on or `u` to undo your choice. From a discussion, press `Esc` to return to the page, then `q` to quit.

## Read and edit your own file

Open an existing Markdown file. You can work on your own without an agent or a desktop app.

```sh
readback read plan.md
```

Press `o` to jump to a heading, `/` to find text or `f` to focus on one passage. To fix a typo, press `e` to edit the paragraph and **Enter** to save. Press `?` for shortcuts or see the [terminal guide](docs/terminal.md).

## Open beside your agent

Run `readback setup` inside tmux, Zellij, Herdr, Rex or cmux. Choose the terminal reader and answer **yes** when asked to open beside your agent in that terminal. Confirm the changes and restart your agent there.

If setup skips that question, name your terminal with `readback setup --panes tmux`. It also takes `zellij`, `herdr`, `rex` and `cmux`. Test it with `readback handoff plan.md` on an existing file. If there’s too little room for a split, Readback can open a tab. See [agent setup and handoffs](docs/agents.md).

## Use the CLI

| What you want to do | Command |
| --- | --- |
| Start at a heading | `readback read 'plan.md#counting-birds'` |
| List feedback waiting on the agent | `readback feedback plan.md --json` |
| Check the review markup | `readback check plan.md` |
| Export the proposed text | `readback show plan.md > proposed.md` |
| Export the original text | `readback show plan.md --original > original.md` |

Both exports omit review markup. The proposed version includes pending suggestions. Choose new filenames so you keep the draft and its discussion intact.

## Optional Desktop app

[Add Readback Desktop](docs/install.md#add-desktop) with the installer's `--with-desktop` option. Use `readback open plan.md` for a window or `readback review plan.md` to wait for feedback or approval. Installing Desktop preserves your preferred viewer.

Choose **Take the tour** to review the same field guide, or [open one copy in both readers](docs/tour.md#open-the-guide) to compare them side by side.

![Readback Desktop in light mode shows the ten-minute suggestion with Accept and Reject buttons.](docs/screenshots/tour-light.png)

Select a passage to comment or ask a question. The [Desktop guide](docs/desktop.md) covers editing, feedback and approval.

![In dark mode, selecting “red-winged blackbird” opens the Comment button and quick labels.](docs/screenshots/selection-menu-dark.png)

## Updates and help

Rerun the installer to [update Readback](docs/install.md#updates-and-removal). Run `readback doctor` to check your setup or `readback help handoff` for command options.

For development, see the [architecture guide](docs/architecture.md) and [build, test and release instructions](docs/releases.md).
