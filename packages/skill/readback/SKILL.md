---
name: readback
description: Hand local Markdown to the user to review and mark up themselves in Readback, or address the review feedback saved in a document. Use when presenting a plan, proposal, spec or draft for human review, when the user pastes a Readback feedback message, or asks you to handle the CriticMarkup comments, suggestions or review threads in a Markdown file.
---

# Readback

Readback saves review feedback in the Markdown file itself, as CriticMarkup threads. The file on disk is the source of truth, so reread it before each edit.

`readback help <command>` covers flags, output and exit codes. If `readback` is not on `PATH`, try `~/.local/bin/readback`. If it is missing, give the user the install command for the host running the agent: `curl -fsSL https://raw.githubusercontent.com/pmbaumgartner/readback/distribution/install.sh | sh`.

## Hand over a document

Use this for a plan, spec or draft that needs the user's review, not for routine repository edits or short answers.

1. Save it as one local `.md` file. Use `/tmp` if it exists only for this review, or the project if the user will keep it.
2. If the user has decisions to make, end with a **Decisions** section. Number each one and recommend an option, so they can answer by number.
3. Run `readback handoff "/absolute/path/to/file.md" --json` from the main agent, because a Codex subagent has no pane to open beside. It opens the user's configured viewer and returns without waiting. Pass `--viewer` only if they ask for a different one. To open at a heading, append its ID, as in `plan.md#open-questions`.
4. Check the `outcome`:
   - **`manual`:** no pane opened. Show the user the `command` to run in their terminal and the `reason`. The reader is interactive, so don't run it yourself, and don't guess a pane or retry, which can open a second reader. There are two exceptions. If `reasonCode` is `access-denied`, your sandbox blocked the connection, so request permission and run the same handoff once more. If the user names a pane, target it with the options in `readback help handoff`.
   - **`opened`, `reused` or `queued`:** it is open, or with `queued` will be once a Desktop window is ready. It follows changes you save, so don't open it again.
5. Ask the user to read it, comment in the file and reply in chat when ready. Then end your turn.

**Before acting on the user's next message, run `readback feedback "/absolute/path/to/file.md" --json`**, even if they only say "approved" or don't mention the document. Comments they saved are part of the reply.

- **Nothing pending:** act on the message.
- **Feedback pending:** say what you found and address it (below). If they also approved the work, settle the comments before starting, and ask if one conflicts with the approval.
- **The message is about something else:** do that, mention the pending feedback and leave it for them to raise.

If a command fails, run `readback doctor` and report the problem. Leave the user's setup and choice of viewer alone.

### Wait for the review

`readback review "/absolute/path/to/file.md"` opens the document in Readback Desktop and blocks until the user responds. Use it instead of `handoff` only when you need the feedback to continue, `readback doctor --json` shows `handoff.viewer` as `desktop`, and your harness can wait:

- **Claude Code:** run it with `run_in_background: true` and end your turn. Its exit starts your next turn. In a JavaScript REPL, start it without awaiting it and log the output when it settles.
- **Pi:** run it with the bash tool, which has no timeout.
- **Codex and others:** use `handoff`, unless you know a background command's exit starts a new turn.

Ask the user to choose **Send feedback** › **Send to waiting session**, or **Approve…** › **Approve**. Don't poll or run it again.

- **Sent:** the output is the pending feedback. Address it.
- **Approved:** see **Approval**.
- **Closed:** stop and tell the user. They may have saved feedback without sending it, so don't act on it yet.
- **Error:** saved feedback is still in the file. Ask how to continue.

## Address feedback

1. Run `readback help criticmarkup` for the markup and the rules for replying. Sign as `@ai:claude` in Claude Code, `@ai:codex` in Codex or `@ai:pi` in Pi.
2. Run `readback feedback "/absolute/path/to/file.md" --json` to list the threads waiting on you. A comment on a table or code block sits after it, and `blockAnchor` identifies the block. Exit 3 means markup errors, so the list can be incomplete. Fix errors in your own markup, and ask before repairing the user's if their intent is unclear.
3. Edit the file directly. Answer questions with a reply and leave the text alone. Propose changes as suggestions, so the user can accept or reject each one. To ask something, end the thread with a reply that starts with `Question:` and gives the option you recommend.
4. Run `readback check "/absolute/path/to/file.md"`.
5. Summarize what you proposed and any open questions, then hand the document back for another round.

`readback show <path>` prints the document with every suggestion applied, or without them with `--original`.

## Approval

Start work that needs sign-off only after the user approves it in chat or `readback review` reports `approved`. A closed reader, a sent review or an empty feedback list is not approval, since they may have rejected every suggestion. If they approve with your questions unanswered, go with the options you recommended and say which you assumed.

## Tour

If the user asks for the tour or how to use Readback, run `readback tour`. It writes a practice copy and prints the path. Hand it over as above. The last chapter has them send you feedback: address it, hand the copy back and stop when they approve. Change nothing but the copy.
