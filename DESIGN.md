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

<!-- impeccable:design-map -->
Name: Readback
Colors: primary: accent #185a96; secondary: comment #a55c20; tertiary: success #17724f; neutral: surface #fbfaf6; primary: accent-dark #76afe0; primary: accent-foreground #ffffff (+78 more in the sidecar)
Fonts: Source Sans 3 (heading-1, heading-2, heading-3, heading-4, heading-minor, body, note, ui-body, label, label-primary, status); Source Serif 4 (body-serif); Atkinson Hyperlegible Next (body-hyperlegible); Companion Mono Unison (code, key); Atkinson Hyperlegible Mono (code...
Type sizes: heading-1 36pt, heading-2 24pt, heading-3 20pt, heading-4 18pt, heading-minor 18pt, body 18pt, body-serif 18pt, body-hyperlegible 18pt, code 15pt, code-hyperlegible 15pt, note 14pt (+5 more in the frontmatter)
Spacing: S1 2pt, S2 4pt, S3 6pt, S4 8pt, S5 12pt, S6 16pt, S7 24pt, S8 32pt
Radius: mark 2pt, small 3pt, control 4pt, panel 6pt, note 8pt
North Star: "The Annotated Manuscript"
Rules:
- The Change Rule. A reader must be able to distinguish an insertion from a deletion with the color removed.
- The Reading Size Rule. Increasing the document text size must leave the toolbar and its labels at their original size.
- The Shadow Rule. Reserve shadows for floating menus, popovers, and tooltips.
Don't:
- Don't turn resting notes into a dashboard of boxed panels.
- Don't rely on red and green alone to explain an edit.
- Don't resize the mode switch when the selected option changes.
Do:
- Do save by default and discard on explicit cancellation.
- Do keep the active note connected to its passage as the rail reflows.
- Do check line focus in both themes, including a wrapped line in a code block.
- Do test a discussion at 103, 104, and 132 columns.
Components (10): Buttons and choices, Send feedback, Copy message, Request revision, Find, Review and Edit, Comment shortcut, Note actions, Section progress, Inline discussion
Map: packages/gui/src/theme.rs
Map: packages/cli/src/reader/theme.rs
Map: packages/gui/src/ui/marks.rs
Full: .impeccable/design-full.md (read a section when you need its detail)
