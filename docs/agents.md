# Agent setup and handoffs

Run `readback setup` to choose your agents and where you want to review
their drafts. Review the proposed changes before confirming. **Restart your
agents** to load the instructions. Run `readback doctor` to check your setup.

- **Terminal** is the default. It gives you a command to run in an interactive terminal.
  With [tmux](https://github.com/tmux/tmux/wiki), [Zellij](https://zellij.dev),
  [Herdr](https://herdr.dev), [Rex](https://www.superlogical.com/rex/docs)
  or [cmux](https://cmux.com/docs/api), Readback can open the reader beside
  your agent when there's room, or in a new tab. The agent keeps focus by
  default. Press `q` in the reader to close it.
- **Desktop** opens a window or tab in the optional app.

Try `readback handoff draft.md` on an existing file. To switch viewers for
one handoff, add `--viewer desktop` or `--viewer terminal`. The direct commands
stay the same. `open` opens the desktop app, `review` waits for a desktop
decision, and `read` runs in the terminal where you typed it.

## Personal instructions and settings

Setup installs the review skill and adds a short instruction to use it when
presenting a plan, proposal, specification or draft for your review. It leaves
project instructions and hooks alone.

| Agent | Personal instructions | Skill directory |
| --- | --- | --- |
| Codex | A marked section in `~/.codex/AGENTS.md` | `~/.agents/skills/readback` |
| Claude Code | `~/.claude/rules/readback.md` | `~/.claude/skills/readback` |
| Pi and other agents (`--agent other`) | Copy the instructions printed by setup | `~/.agents/skills/readback` |

Setup respects `CODEX_HOME` and `CLAUDE_CONFIG_DIR`. It reports a Codex
override, linked instruction file or changed Readback section and leaves it
alone. For just the skill, use `readback skill install`.

Codex's sandbox blocks the connection that opens a pane. With terminal panes
enabled, setup offers to add `~/.codex/rules/readback.rules`, which lets
`readback handoff` run outside the sandbox without asking. Your other commands
stay sandboxed. Without prompts, add it with `--codex-rule`.
`readback setup --remove` and `readback uninstall` remove the unmodified file.

## Open a terminal pane

Preview setup for two agents with a terminal pane. Replace `--dry-run` with
`--yes` to apply the choices without prompting.

```sh
readback setup --agent codex --agent claude --viewer terminal --panes rex --dry-run
```

`--panes` takes `tmux`, `zellij`, `herdr`, `rex` or `cmux`. It names every
terminal that should open panes and turns the others off, so list them together,
as in `--panes tmux,rex`. With `--panes none`, terminal handoffs print a command
instead. Earlier flags such as `--tmux` and `--no-tmux` still change one terminal
and leave the rest alone.

Readback needs tmux 3.2 or Zellij 0.45, or later. Herdr support was tested with
0.9.5. To try one handoff without changing settings, run
`readback handoff draft.md --pane tmux` inside tmux, or name another terminal.

For cmux, run `readback setup --panes cmux`. To try one handoff without changing
settings, run `readback handoff draft.md --pane cmux` inside a local cmux terminal.
Check `readback doctor` there if you get a manual command. Readback uses
cmux's bundled CLI or finds `cmux` on PATH. It needs socket access and
support for `system.top` and
`surface.split`. The [SSH relay](https://github.com/manaflow-ai/cmux/blob/main/Packages/macOS/CmuxRemoteWorkspace/Sources/CmuxRemoteWorkspace/Relay/RemoteRelayCommandPolicy.swift)
blocks startup commands. Use `readback read draft.md` in a remote terminal.

## Pane size and placement

Rerun setup to change viewers. You can also edit `~/.config/readback/config.toml`
(or `$XDG_CONFIG_HOME/readback/config.toml`). For example, to open a right-hand
pane with half the available width, use the following settings.

```toml
[handoff]
viewer = "terminal"

[terminal.rex]
enabled = true
split = "right"
ratio = 50
focus = false
additional = "tab"
```

For another terminal, use `[terminal.tmux]`, `[terminal.zellij]`,
`[terminal.herdr]` or `[terminal.cmux]` with the same keys. Choose `left`,
`right`, `above` or `below`. The ratio is the reader's share of the split, 1–99
percent in Rex or 10–90 percent elsewhere. Zellij ignores it and splits the
space evenly, because its command line has no size option for these panes.

Readback checks the pane it would split. It leaves at least 80 columns for
the agent, 70 for the reader and 20 rows for each, allowing for a divider.
For example, a 50/50 side split needs 161 columns. If the pane is too small
or its size is unknown, Readback opens a tab in the same session.

**When another document is already open**, choose what happens to the next one
in the same terminal settings table.

| Setting | Where the next document opens |
| --- | --- |
| `additional = "tab"` (default) | In a new tab, even when there's room for another split. |
| `additional = "stack"` | Below the most recent reader in this tab, dividing its height equally. If either reader would have fewer than 70 columns or 20 rows, the document opens in a new tab. |

A tab is a window in tmux and a surface inside a pane in cmux. With
`focus = false`, new tabs open in the background.

If you enable more than one, Readback uses the innermost terminal around your
agent. For an agent in tmux inside Rex, that's tmux. Use `--pane` with `tmux`,
`zellij`, `herdr`, `rex` or `cmux` to choose for one handoff.
Use `--no-pane` to print the command without opening a pane in any terminal.

New panes show the folder and filename, such as `docs/plan.md · Readback`.
A repeat handoff reuses a live reader for the same file in the same tmux
window, Zellij or Rex tab, or Herdr or cmux workspace. It also finds a
separate reader tab opened from here. It keeps any custom name.

Readback uses a new tab when tmux, Zellij or Herdr reports a zoomed or
fullscreen target. If floating panes prevent Zellij from splitting, you get
a manual command instead.

Herdr handles copying itself. On your own Linux computer, `y` in the reader
needs `wl-copy` or `xclip` installed. Over SSH it needs neither.

An anchored handoff jumps in that pane and leaves keyboard focus where it
was. Press **Backspace** to return to your previous passage. If you're
editing, replying or using a menu, the caller gets a busy message. The
request expires immediately. Return to reading before trying again.

## Background agents

Readback checks that the agent runs under the terminal's process. In cmux
it checks the workspace and surface against the live process tree. If a
background agent loses that link, name the pane with `--pane`, as in
`readback handoff draft.md --pane tmux:%3`.

| Terminal | `--pane` | Where to find the ID |
| --- | --- | --- |
| tmux | `tmux:%3` | `tmux list-panes -a` |
| Zellij | `zellij:4`, or `zellij:SESSION/4` for another session | `zellij action list-panes` |
| Herdr | `herdr:w1:p2` | `herdr pane list` |
| Rex | `rex:SESSION/BLOCK` | `rex whoami --json` in that pane |
| cmux | `cmux:WORKSPACE/SURFACE` | `CMUX_WORKSPACE_ID` and `CMUX_SURFACE_ID` in that terminal |

Use full IDs for Rex and cmux. A surface is a tab inside a cmux pane.

In Rex, a background agent can lose that link or inherit a stale pane ID.
Readback uses a bundled Lua script to find exactly one local pane whose
foreground agent reported the current session to Rex. You don't need to
install Lua or edit your Rex configuration to run the script.

- **Claude Code** reports sessions through the hook installed by
  `rex skill setup`.
- **Codex** can run commands for several panes through one shared server.
  Readback uses the Codex thread ID to find the requesting pane, even when
  the server started in another Rex session. Codex reports a new thread when
  its first turn ends. During that turn, including after `/new` or `/clear`,
  Readback looks for the one Codex pane that began working after the thread
  was created. If the match is unclear, the handoff returns a manual command.
- **Pi** reports saved interactive sessions directly. Run
  `readback setup --agent other --panes rex` to install the shared skill and
  open panes in Rex only. Pi's shell tools supply `PI_SESSION_ID`.
  A new session has no resume record until Pi saves it. With `--no-session`,
  the usual process check still works.

Readback only accepts the resume record Rex selected for the foreground
process. It never runs the command or chooses a pane by focus. If the match
is missing or ambiguous, Readback returns a manual command.
To target a known pane from a background session, use
`readback handoff draft.md --pane rex:SESSION/BLOCK` with the full IDs.

## Set up from a script

Add `--json` to `readback setup` with `--dry-run` or `--yes`. It never asks
questions and prints one object.

| Field | Value |
| --- | --- |
| `outcome` | `previewed` or `applied` |
| `viewer`, `panes` | The viewer and the terminals that open panes. Left out with `--remove`. |
| `changes` | Each file's `path`, `kind` and `action`, with a `status` when setup leaves an instruction file or rule alone |
| `notes` | What setup noticed but didn't change |
| `manualInstructions` | Text to copy for agents you manage yourself, when needed |

`kind` is `config`, `skill`, `instructions` or `codex-rule`. For a skill,
`action` is `install`, `shared` or `linked`. For other files it is `create`,
`update`, `remove` or `keep`.

## Handoff results

`readback handoff --json draft.md` reports one of four values in `outcome`.

| `outcome` | Meaning | Other fields |
| --- | --- | --- |
| `opened` | A new pane or tab, or Desktop | In a terminal, `terminal`, `id` and a `placement` of `pane` or `tab` |
| `queued` | Desktop opens it when a window is ready | |
| `reused` | A reader that already had the file open | `terminal` and `id` |
| `manual` | No pane opened | `command`, `reason`, the `terminal` it tried, if any, and sometimes `reasonCode` |

Every result includes `path` and `viewer`. Desktop results also have
`delivered`, which is false when `queued`. `terminal` is `tmux`, `zellij`,
`herdr`, `rex` or `cmux`, and `id` is the pane's ID there.

If `reasonCode` is `access-denied`, the initial connection to `terminal` was
blocked before any split. A sandboxed agent can request permission to retry
that handoff with access to the local socket. Never retry a split that timed
out.

## Remove agent instructions

Use `readback setup --remove` to remove managed instructions while keeping
your skill and preferences. Add `--agent codex` or `--agent claude` to
select just one. `readback uninstall` also removes unmodified installed
skills and keeps your configuration file. It lists what it will remove and
asks first. Without a terminal, pass `--dry-run` to preview or `--yes` to apply. For a package-manager installation,
remove the instructions before removing the package.
