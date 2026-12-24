# Release notes

See [Readback](packages/cli/CHANGELOG.md) and [Readback Desktop](packages/gui/CHANGELOG.md) for independent releases starting at 0.1.0. The entries below cover the former combined package.

## 0.9.2

- **Follow your Linux desktop's theme.** Choose **System** in the Appearance menu to switch between light and dark automatically. On Ubuntu, this keeps Readback and its title bar in sync.
- **Keep the spacing around front matter.** Adding and removing a document comment now preserves blank lines and leaves the final newline exactly as you had it, even in files containing only front matter.
- **Find markup errors on the right line.** Readback now counts standalone carriage returns as line breaks when reporting errors.

## 0.9.1

- **Follow a note back to its passage.** Rounded brackets and a single connector link the active note to the text. Nearby notes move only as far as needed to avoid overlap.
- **Review tables and code.** Saved notes highlight the quoted text when it appears once in a table or fenced code block. If the text is repeated or missing, the note points to the whole block.
- **Preview what you selected.** Comment drafts show rendered text across paragraphs in block quotes and alerts. Selections across table cells are labeled **Whole table**.
- **Find keyboard shortcuts faster.** Search by action or key. Press Escape to clear the search before closing the shortcuts window.

## 0.9.0

Readback's first public release runs on Apple silicon Macs with macOS 14 or later and on x86_64 Linux with glibc 2.35 or later.

- **Read and edit local Markdown.** Open a file or take the built-in tour. Search headings, follow links across tabs and return to your place when you reopen a document.
- **Keep the discussion in the file.** Select text to ask a question, leave a comment or apply a quick label. Readback saves feedback and suggested edits as CriticMarkup.
- **Decide on each change.** Compare the original with the proposed result. Accept, edit or reject a suggestion, or ask for a revision. Copy clean Markdown when the draft is ready.
- **Review with a coding agent.** Install the bundled skill with `readback skill install`. Send feedback to a waiting session or copy it into chat. Keep the tab open and choose **Review changes** to find new replies and edits.
- **Work from a terminal.** Use `readback open` to open a document and `readback review` to wait for a decision. Read feedback, validate markup and export clean Markdown with `feedback`, `check` and `show`.
