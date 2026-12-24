---
name: Readback
description: Markdown reading and review on desktop and in the terminal.
colors:
  surface: "#fbfaf6"
  surface-dark: "#171714"
  surface-subtle: "#f0eee7"
  surface-subtle-dark: "#262520"
  text: "#1b1b18"
  text-dark: "#f1eee4"
  text-secondary: "#4d4c46"
  text-secondary-dark: "#cbc7bb"
  text-muted: "#65635b"
  text-muted-dark: "#a09c91"
  accent: "#185a96"
  accent-dark: "#76afe0"
  accent-foreground: "#ffffff"
  accent-foreground-dark: "#171714"
  accent-hover: "#104879"
  accent-hover-dark: "#9ac5e8"
  focus: "#185a96"
  focus-dark: "#8fc5ef"
  text-selection: "#9ac9f5"
  text-selection-dark: "#285e96"
  selection-text: "#102a43"
  selection-text-dark: "#ffffff"
  comment: "#a55c20"
  comment-dark: "#dfa367"
  comment-highlight: "#f6dfc5"
  comment-highlight-dark: "#4a3424"
  agent: "#0e6a80"
  agent-dark: "#5cbfd6"
  success: "#17724f"
  success-dark: "#65bd95"
  danger: "#ad2f2f"
  danger-dark: "#dc7777"
  warning: "#9a5700"
  warning-dark: "#d89a45"
  important: "#6e40a8"
  important-dark: "#b69ae6"
  well: "#e3e0d6"
  well-dark: "#141411"
  raised: "#fbfaf6"
  raised-dark: "#34322b"
  raised-edge: "#a8a499"
  raised-edge-dark: "#6a675e"
  border: "#77756d"
  border-dark: "#8f8b81"
  border-muted: "#cbc7bc"
  border-muted-dark: "#484740"
  control-hover: "#e7e4da"
  control-hover-dark: "#3e3c33"
  popover: "#fbfaf6"
  popover-dark: "#292823"
  popover-edge: "#c3bfb4"
  popover-edge-dark: "#666359"
  success-ink: "#14563e"
  success-ink-dark: "#a7dec5"
  danger-ink: "#812525"
  danger-ink-dark: "#efb4b4"
  addition-fill: "#e4ece5"
  addition-fill-dark: "#1f2821"
  deletion-fill: "#f5eae6"
  deletion-fill-dark: "#271f1c"
  terminal-inset: "#efede6"
  terminal-inset-dark: "#25241f"
  terminal-hairline: "#ccc8bc"
  terminal-hairline-dark: "#494841"
  terminal-violet: "#713bb8"
  terminal-violet-dark: "#b59ae1"
  comment-ink: "#834c1e"
  comment-ink-dark: "#e4b686"
  agent-ink: "#0b4d5d"
  agent-ink-dark: "#b0e3ef"
  selected: "#dbe4e9"
  selected-dark: "#242c31"
  terminal-reviewer: "#834c1e"
  terminal-reviewer-dark: "#e4b686"
  terminal-agent: "#0b4d5d"
  terminal-agent-dark: "#b0e3ef"
  terminal-rule: "#77756d"
  terminal-rule-dark: "#8f8b81"
  terminal-progress-ahead: "#8c897f"
  terminal-progress-ahead-dark: "#716f66"
  terminal-comment-badge: "#834c1e"
  terminal-comment-badge-dark: "#dfa367"
  comment-highlight-strong: "#efc59b"
  comment-highlight-strong-dark: "#63432a"
typography:
  heading-1:
    fontFamily: Source Sans 3
    fontSize: 36pt
    fontWeight: 700
    lineHeight: "1.1"
    letterSpacing: -0.015em
  heading-2:
    fontFamily: Source Sans 3
    fontSize: 24pt
    fontWeight: 700
    lineHeight: "1.2"
  heading-3:
    fontFamily: Source Sans 3
    fontSize: 20pt
    fontWeight: 700
    lineHeight: "1.2"
  heading-4:
    fontFamily: Source Sans 3
    fontSize: 18pt
    fontWeight: 700
    lineHeight: "1.2"
  heading-minor:
    fontFamily: Source Sans 3
    fontSize: 18pt
    fontWeight: 600
    lineHeight: "1.2"
  body:
    fontFamily: Source Sans 3
    fontSize: 18pt
    fontWeight: 400
    lineHeight: "1.55"
  body-serif:
    fontFamily: Source Serif 4
    fontSize: 18pt
    fontWeight: 400
    lineHeight: "1.55"
  body-hyperlegible:
    fontFamily: Atkinson Hyperlegible Next
    fontSize: 18pt
    fontWeight: 400
    lineHeight: "1.55"
  code:
    fontFamily: Companion Mono Unison
    fontSize: 15pt
    fontWeight: 400
    lineHeight: "1.5"
  code-hyperlegible:
    fontFamily: Atkinson Hyperlegible Mono
    fontSize: 15pt
    fontWeight: 400
    lineHeight: "1.5"
  note:
    fontFamily: Source Sans 3
    fontSize: 14pt
    fontWeight: 400
    lineHeight: "1.4"
  ui-body:
    fontFamily: Source Sans 3
    fontSize: 13pt
    fontWeight: 400
    lineHeight: "1.4"
  label:
    fontFamily: Source Sans 3
    fontSize: 13pt
    fontWeight: 500
  label-primary:
    fontFamily: Source Sans 3
    fontSize: 13pt
    fontWeight: 600
  status:
    fontFamily: Source Sans 3
    fontSize: 12pt
    fontWeight: 500
  key:
    fontFamily: Companion Mono Unison
    fontSize: 11pt
    fontWeight: 400
rounded:
  mark: 2pt
  small: 3pt
  control: 4pt
  panel: 6pt
  note: 8pt
spacing:
  S1: 2pt
  S2: 4pt
  S3: 6pt
  S4: 8pt
  S5: 12pt
  S6: 16pt
  S7: 24pt
  S8: 32pt
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-foreground}"
    typography: "{typography.label-primary}"
    rounded: "{rounded.control}"
    height: 28pt
    padding: 0pt 12pt
  button-primary-hover:
    backgroundColor: "{colors.accent-hover}"
    textColor: "{colors.accent-foreground}"
  button-secondary:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 28pt
    padding: 0pt 12pt
  button-secondary-hover:
    backgroundColor: "{colors.control-hover}"
    textColor: "{colors.text}"
  button-ghost:
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 28pt
    padding: 0pt 12pt
  button-ghost-small:
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 24pt
    padding: 0pt 8pt
  button-ghost-hover:
    backgroundColor: "{colors.control-hover}"
    textColor: "{colors.text}"
  field-find:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    height: 28pt
    width: 200pt
  segmented:
    backgroundColor: "{colors.well}"
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.panel}"
    height: 28pt
    padding: 0pt 2pt
  segmented-selected:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 24pt
    padding: 0pt 8pt
  outline-current:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.accent}"
    rounded: "{rounded.control}"
  keycap:
    backgroundColor: "{colors.surface-subtle}"
    textColor: "{colors.text-secondary}"
    typography: "{typography.key}"
    rounded: "{rounded.small}"
    height: 18pt
    padding: 0pt 4pt
  keycap-on-accent:
    textColor: "{colors.accent-foreground}"
    typography: "{typography.key}"
    rounded: "{rounded.small}"
    height: 18pt
    padding: 0pt 4pt
  status-waiting:
    textColor: "{colors.comment-ink}"
    typography: "{typography.status}"
    height: 18pt
  note:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
    typography: "{typography.note}"
    rounded: "{rounded.note}"
    padding: "{spacing.S5}"
    width: 320pt
  note-selected:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    typography: "{typography.note}"
    rounded: "{rounded.note}"
  terminal-action:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.accent}"
  terminal-progress:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.agent}"
  terminal-discussion:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.text}"
---

# Design System: Readback

## Overview

**Creative North Star: "The Annotated Manuscript"**

Show each proposed edit in the sentence it changes. In Readback’s tour, the agent suggests changing “Support will reply quickly” to “Support will reply within one business day.” The reader can see that accepting the edit commits the support team to a deadline.

Keep the page quiet and the marks precise. On desktop, a single connector leads from a passage to its note in the margin. In a narrow terminal, the conversation opens under the passage. Both arrangements let the reader look back at the sentence while answering. Avoid a dashboard of separate panels that makes the reader reconstruct that connection.

**Key Characteristics:**

- A steady text column with room for marginal notes.
- Distinct marks for reading position, discussion, and proposed changes.
- Compact controls beside the words they affect.

## Colors

Paper and Ink give both themes a warm base. Blue marks the reader’s place. Ochre draws attention to comments, and Teal identifies the agent’s replies.

| Name | Token | Light | Dark |
| --- | --- | --- | --- |
| Paper | `surface` | `#fbfaf6` | `#171714` |
| Ink | `text` | `#1b1b18` | `#f1eee4` |
| Blue | `accent` | `#185a96` | `#76afe0` |
| Ochre | `comment` | `#a55c20` | `#dfa367` |
| Teal | `agent` | `#0e6a80` | `#5cbfd6` |

### Primary

**Blue** carries the main action and links. A separate `focus` color draws the reading mark and keyboard ring. In the dark theme the ring is lighter than the action. Use the paired foreground for filled buttons. Text selection has its own background and foreground.

### Discussion and changes

| Role | On the page | In a discussion |
| --- | --- | --- |
| Ochre | Marks a commented passage | A dot and **Waiting on you** |
| Teal | Identifies terminal headings and desktop information callouts | Agent identity and **Waiting on agent** |
| Green | Underline for an insertion | Check mark and **Accept**, or a terminal `+` |
| Red | Strike through a deletion | Cross and **Reject**, or a terminal `−` |

**The Change Rule.** A reader must be able to distinguish an insertion from a deletion with the color removed.

On desktop, a selected or hovered comment gets a stronger fill and an underline. A substitution leaves a small gap between old and new wording (4 pt at the default size). The original and replacement use 8% red and 10% green over Paper, respectively. Both increase to 28% on activation. The terminal gives the open suggestion the same 28% fill, with a strike or an underline. It leaves the strike off a full rewrite, where the page holds the only copy of the original. Toned controls mix their color into Paper at 12% for the resting fill, 26% on hover, and 40% for the resting edge. Use the darker or lighter ink designed for that fill.

### Neutrals

**Paper** extends under the text and resting notes. **Ink** carries the document. Secondary ink carries supporting copy, and muted ink serves hints. In the token list, an unsuffixed color is the light value and `-dark` is its dark partner.

Compare `packages/gui/src/theme.rs` with `packages/cli/src/reader/theme.rs` when changing a shared color. The terminal defines its own inset, hairline, and syntax violet pairs. Its selected row matches the desktop mix of 14% Blue over Paper. Use explicit RGB values so the reader’s ANSI palette can vary.

## Typography

**Source Sans 3** sets controls and the default document. Readers can choose **Source Serif 4** for prose or **Atkinson Hyperlegible Next** with **Atkinson Hyperlegible Mono**. Sans and Serif pair with **Companion Mono Unison** for code and Edit. Missing glyphs fall back to egui’s proportional or monospace families. The terminal uses its host’s font and cell size.

### Hierarchy

| Desktop role | Default size | Weight | Reading cue |
| --- | ---: | ---: | --- |
| Title | 36 pt | 700 | The only heading with tighter tracking |
| Headings 2, 3, 4 | 24, 20, 18 pt | 700 | Space above steps down from 40 to 32 to 24 pt |
| Headings 5 and 6 | 18 pt | 600 | Secondary ink at body size |
| Prose | 18 pt | 400 | Line height of 1.55 times the text size |
| Fenced code | 15 pt | 400 | A 22.5 pt line with room to scan operators |
| Discussion | 14 pt | 400 | A step above controls, below the passage |
| Buttons | 13 pt | 500 or 600 | Semibold for the main action |
| Key caps | 11 pt | 400 | Monospaced keys inside a fine edge |

Readers adjust the body from 12 to 28 pt in 2 pt steps. The reading measure, headings, fenced code, and paragraph spacing scale with it. Terminal headings gain emphasis through weight and Teal at the same cell size as the text.

**The Reading Size Rule.** Increasing the document text size must leave the toolbar and its labels at their original size.

## Layout

Desktop measurements use egui logical points. Terminal measurements use columns and rows. Impeccable’s browser examples approximate one logical point with one CSS pixel. The preview tile can wrap a note’s actions to fit. The desktop rail keeps its width.

### Desktop

Center the document on the window when space permits. At the default size the narrow, standard, and wide measures are 512, 640, and 800 pt. Narrow the outer margins before wrapping the text. Paragraphs leave 16 pt below them, list items 8 pt. Controls draw their spacing from the eight steps in `space`.

| Available space | Behavior |
| --- | --- |
| Central panel at least 800 pt wide | With notes, allow at least 384 pt for text, a 48 pt gap, a 320 pt rail, and 24 pt on each outside edge. Below this threshold, keep the page readable and scroll sideways to the rail. |
| Window at least 1440 pt wide | Dock the 264 pt Documents sidebar. At narrower widths it opens as a sheet. |
| Less than 680 pt available | Review hints take two rows. The selection menu drops icons and key caps when its view falls below the same threshold. |

### Terminal

Keep prose at most 68 cells wide. Before applying that cap, subtract five cells from the pane width in panes under 60 columns and eight cells in wider panes.

| Pane width | Where context goes |
| --- | --- |
| Under 104 columns | Discussions and footnotes open in the text flow. At 14 rows or fewer without a margin, a compact discussion keeps the latest reply in view. |
| 104–131 columns | Contents, footnotes, and discussion share the right margin beyond a five-cell gap. An open discussion takes priority. |
| 132 columns and up | Contents move left. Notes remain on the right. Each gap is four cells. |

Below 22 columns or seven rows the reader asks for more space. Choose a footer row that fits in full. A clipped action must have no tap target.

## Elevation & Depth

A resting note shares the page and begins with one faint rule. The selected note gains a raised fill and a focus-colored edge. A hovered neighbor can gain an ordinary edge while the selection stays clear. The terminal uses inset rows, rules, and changes in ink for depth.

**The Shadow Rule.** Reserve shadows for floating menus, popovers, and tooltips. Check the page, rail, and sidebar for stray shadows when all overlays are closed.

**Shadow vocabulary.** The desktop popup shadow falls straight down (5 pt offset, 18 pt blur, zero spread, black at 43/255 opacity). Its CSS equivalent is `0 5px 18px 0 rgb(0 0 0 / 16.86%)`. A modal dims the page with 40% black.

## Shapes

Highlights follow the exact text bounds with square ends. The `rounded` scale steps from a tight bend on the bracket (2 pt) through key caps (3 pt), controls (4 pt), and panels (6 pt) to the softer corners on a note (8 pt). A one-point hairline separates surfaces. A two-point focus ring sits one point outside a control.

The reading bracket occupies a 6 pt strip whose left edge is 18 pt before the text. A closing bracket marks the passage linked to a note. Only the dotted part of the connector can enter the blank end of a text line. Keep all vertical travel within the 48 pt gap, then end the line with a dot at the note. See `packages/gui/src/ui/marks.rs`.

## Components

### Reading mark and section progress

**Keep the current line easy to recover.** The desktop bracket and terminal `▎` share the Blue focus color. On desktop, line focus keeps full ink on the current line, then 65%, 42%, and 30% at increasing distances. In the terminal, the whole passage and its visible discussion keep full ink, the current line adds the `selected` fill, and everything else drops to 42%. Apply the fade to marks, pictures, and code backgrounds as well as letters.

A desktop bracket follows a block in 120 ms, a moving note settles in 200 ms, and a jump glides in 300 ms. Manual scrolling cancels a glide. At a boundary the bracket nudges for 180 ms. With reduced motion or line focus, it thickens to 3 pt for 240 ms instead. Reduced motion also removes the navigation glide.

The terminal progress bar apportions space by wrapped section length. A heavy gray line marks past text, a heavy Teal line marks the viewport, and a thin line marks what lies ahead. An Ochre `◆` returns to the passage left by a jump.

### Notes and decisions

**Let the passage explain the decision.** A desktop note uses 12 pt insets, 8 pt vertical spacing, and a 22 pt avatar. Keep the waiting dot with its label. Show the suggested wording above **Accept** and **Reject**, with **Accept with edits** and **Request revision** on the next row.

In the terminal, a single thread uses `●` when closed and `▾` when active. Multiple threads show a count, or `+` above nine. The discussion uses a thin vertical stroke beside each author’s lines. Clicking anywhere on a marked passage opens its discussion.

### Buttons and choices

**Give the next action the strongest contrast.** A solid button carries the main action. A secondary button has a fine edge. A ghost button stays bare until hover or selection. When an agent is waiting, **Send to waiting session** is primary and **Copy message** is secondary. Without a waiting session, **Copy message** takes the primary role.

Buttons are 28 pt high with 12 pt on each side of a label. Compact buttons are 24 pt high and normally leave 8 pt on each side. Allow 4 pt between icon, label, and key hint. Icon-only buttons are square and have accessible names. Hover changes the fill, an open menu keeps its trigger highlighted, and a held button shifts one point right and down. Disabled buttons retain half opacity and ignore clicks.

**Review** and **Edit** sit in a recessed track with 2 pt between choices. The selected option keeps its border on hover. Keep the weight constant so switching modes never changes the group’s width.

### Fields, shortcuts, and navigation

**Keep labels and actions together.** Find has a visible label and a field up to 200 pt wide. Its edge thickens from one to two points on focus. Invalid input keeps the red edge through focus. The error message stays visible without hovering. A key cap is at least 18 pt square and adds 4 pt on each side of its text.

The current outline row has a Blue label, a tinted background, and a bracket. Each deeper level adds 12 pt of indent. In a terminal action list, the selected row combines a `›` prefix with bold Blue text and a selected fill.

## Do's and Don'ts

### Do:

- **Do** save by default and discard on explicit cancellation. On desktop, leaving a nonempty comment or reply to read another passage or preview feedback saves it to the local file. Escape or Cancel discards the draft. Sending feedback and accepting suggestions require an explicit action.
- **Do** keep the active note connected to its passage as the rail reflows.
- **Do** check line focus in both themes, including a wrapped line in a code block.
- **Do** test a discussion at 103, 104, and 132 columns. Keep the same passage and reply in view.

### Don't:

- **Don't** turn resting notes into a dashboard of boxed panels.
- **Don't** rely on red and green alone to explain an edit.
- **Don't** resize the mode switch when the selected option changes.
