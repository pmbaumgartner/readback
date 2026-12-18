# Readback

Readback is a desktop Markdown editor. Select a passage, ask your coding agent for a change, and decide which edits to keep. Readback saves comments and suggestions in the Markdown file as CriticMarkup.

## 1. Install Readback

Readback runs on macOS 14 or later (Apple silicon) and Linux (x86_64).

Run the installer in a terminal to get the app and the `readback` command.

```sh
curl -fsSL https://github.com/pmbaumgartner/readback/releases/latest/download/install.sh | sh
```

Run `readback --version` to check the installation. If you get `command not found`, run this in the same terminal and try again.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

To keep that change in new terminals, add the same line to `~/.zshrc` (Zsh) or `~/.bashrc` (Bash).

**Linux alternative** — Install a [`.deb` or `.rpm` package](https://github.com/pmbaumgartner/readback/releases/latest) with your package manager instead of running the installer.

## 2. Try your first review

Launch **Readback** from Applications on macOS or your app menu on Linux. Choose **Take the tour** to practice without an agent. Click “quickly” in the first example and choose **Accept** to replace it with “within one business day.”

![The tour suggests replacing “quickly” with “within one business day” and shows the Accept and Reject buttons](docs/screenshots/macos/tour-light.png)
*Readback on macOS in light mode.*

Drag your own Markdown file into the window. To open it from a terminal, run `readback open draft.md` in the file’s folder, replacing `draft.md` with your filename.

Use **Review** to read and comment or **Edit** to change the Markdown directly. Edits save automatically. Press `?` in Review for shortcuts.

## 3. Install the agent skill (optional)

The skill teaches your agent to read comments and suggest edits. Run these two commands once in your terminal.

```sh
readback skill install
readback doctor
```

Look for `Agent skill` followed by a path ending in `.agents/skills/readback`. If `~/.claude` exists, Readback also installs the skill in `~/.claude/skills/readback`. **Restart your agent** to load the skill.

## 4. Review a draft with your agent

Start a chat with an agent that can edit files in your project. Try this prompt.

> Write a short launch plan in a new Markdown file. Open it in Readback for my review.

For an existing draft, click **Copy path** in Readback and paste the path after “Open this file in Readback for my review.”

1. Select a passage and choose **Comment**. Type a request like “Add an example here.” Choose **Save** to write it to the file.

   ![A selected passage with the Comment button and a conversation in the margin](docs/screenshots/linux/selection-menu-dark.png)
   *Readback on Linux in dark mode.*

2. Choose **Send feedback** to preview your message. Choose **Send to waiting session** if available. Otherwise, choose **Copy message** and paste it into chat.
3. Keep the tab open. When the agent updates the file, choose **Review changes**. Click a suggestion and choose **Accept**, **Accept with edits**, or **Reject**.
4. To sign off, tell the agent in chat or choose **Approve…** → **Approve** if it’s waiting. Approval accepts the agent’s recommendations on unanswered questions.

## Save a clean copy

Click the word count in the toolbar and choose **Copy clean Markdown**.

You can also export from the terminal. Replace `draft.md` with your filename and choose a new name for the output. The export includes pending suggestions and removes review markup.

```sh
readback show draft.md > clean.md
```

## Development

The [architecture guide](docs/architecture.md) explains where changes belong,
which boundaries the tests enforce and how to tighten them incrementally.

### Mutation testing

Use [cargo-gamma](https://github.com/microsoft/ox-tools/tree/main/crates/cargo-gamma)
to check whether the tests in `readback-core` catch small changes in behavior.
Start with one file from the workspace root.

```sh
cargo install --locked --version '=0.9.2' cargo-gamma
./dev mutate --file packages/core/src/question.rs
```

Open `target/cargo-gamma/gamma-report.html` to review surviving mutations.
After improving a test, run `./dev mutate --only-survivors` to retry the survivors
from the last report. Run `./dev mutate` for all of core.

The **Core mutation testing** workflow checks changed core lines on pull requests
and uploads the reports as the `core-mutations` artifact. Survivors are advisory.
For test-only changes, run the workflow manually to check all of core.
