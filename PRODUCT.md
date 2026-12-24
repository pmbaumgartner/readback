# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Users

Readback is for people reviewing a coding agent’s plans, proposals, and drafts.
They need to understand what the agent proposes, question a specific passage,
and decide which changes to keep. They can also read and edit their own
Markdown without an agent.

## Product Purpose

Give the reviewer control over the document and the decision to proceed.
A review succeeds when the reader can explain what changed, see what still
needs an answer, and approve the draft on their own terms.

## Positioning

The reviewer decides when to involve the agent. They can discuss one
passage as they read or finish the entire draft before sending all their
comments together. Readback saves comments, replies, and suggestions as
CriticMarkup beside the relevant passages in the local Markdown file.
That lets reviewers mark up a draft without an agent session open and
share their feedback later.

## Operating Context

Readback starts in a terminal and includes the CLI and agent tools. Readback Desktop is a separately versioned, optional app for windowed editing and waiting reviews. Adding it preserves the preferred viewer. Readback runs on
macOS 14 or later on Apple silicon and on x86_64 and ARM64 Linux. Phone use means
accessing the terminal reader through a terminal client.

- **Desktop.** Open a file in Review, switch to Edit for source changes, and
  use Review changes to find the agent’s latest work. Send feedback to a
  waiting session or copy a message into chat.
- **Terminal.** Read beside the agent in a split pane or in a standalone
  terminal. Review a passage, preview pending feedback, and copy it into
  chat. The reader works independently of the desktop app.

## Capabilities and Constraints

- A question asks for an answer. A request for a change invites a suggestion
  the reviewer can accept or reject. Desktop reviewers can also accept with
  edits or request a revision. One option under consideration would let
  reviewers authorize specific small fixes, such as correcting typos, without
  a second review. That permission would cover only those fixes.
- **Waiting on you** and **Waiting on agent** identify whose turn it is.
  Saving a comment writes it to the file. Sending feedback is a separate act.
- The reviewer signs off in chat or explicitly approves a waiting desktop
  review. Desktop approval accepts the agent’s recommendations on unanswered
  questions. Closing either reader never sends feedback or signals approval.
- Both readers check for changes on disk before saving. Protect newer work
  when the agent and reviewer edit the same file.
- The original and proposed versions can be compared without changing the
  file. Exporting the proposed result includes pending suggestions and
  removes review markup.

## Product Principles

1. **Keep the reviewer in control.** Make the consequences of a decision
   clear before the reviewer commits to it. Accepting one edit leaves the
   decision about the whole draft open.
2. **Keep feedback in context.** Show which passage prompted a discussion,
   who replied, and what remains unresolved.
3. **Preserve the reader’s place.** Make it easy to return after checking a
   footnote, following a discussion, or inspecting a revision.
4. **Keep decisions consistent across readers.** A saved reply or an
   accepted suggestion means the same thing in a narrow pane and a desktop
   window.

## Accessibility & Inclusion

Support keyboard navigation and review in both readers. Preserve line focus
for people who follow one line at a time. On desktop, respect reduced motion,
allow adjustable text size and reading width, and distinguish edits without
relying on color alone. In narrow terminals, keep the passage available
while the reader replies, including when an on-screen keyboard takes up space.

## Evidence on Hand

- `docs/field-guide.md` is the shared example for the terminal, Desktop,
  screenshots and `./dev inspect`. Both readers use it for the built-in tour.
- `docs/tour.md` explains how to compare the readers on one practice copy.
- `docs/screenshots/terminal-dark.png` and `docs/screenshots/tour-light.png`
  show the same edit. `docs/screenshots/selection-menu-dark.png` shows how to
  start a comment in Desktop.
- `packages/bundle/icon.svg` is the Readback app icon.
