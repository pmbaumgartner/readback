-- Run the bundled script against an in-memory Rex server, without touching
-- the developer's actual terminals.
local lookup = ...
local id = "01234567-89ab-7cde-8012-3456789abcde"
local file = "/tmp/Pi session.jsonl"
local function pane(block)
    return {block_id=block, window_id="w", host_id="local", placement="placed",
        creator_name="com.superlogical.terminal"}
end
local remote, hidden, other = pane("remote"), pane("hidden"), pane("other")
remote.host_id, hidden.placement, other.creator_name = "remote", "detached", "other"
local blocks = {one={remote, hidden, other, pane("shell"), pane("agent")}, two={}}
local agents = {}
local attached
rex = {}
function rex.call(method, args)
    if method == "server.status" then return {host_id="local"} end
    if method == "session.list" then
        return {sessions={{session_id="one"}, {session_id="two"}}}
    end
    if method == "session.attach" then
        attached = args.session_id
        return {}
    end
    assert(attached == args.session_id)
    if method == "session.list_blocks" then
        if not blocks[attached] then return nil, "incomplete listing" end
        return {blocks=blocks[attached]}
    end
    assert(method == "block.method")
    if args.block_id == "shell" then
        assert(args.method == "process", "never request a shell's records")
        return {child={pid=1}, foreground={pid=1, name="zsh"}}
    end
    local agent = assert(agents[args.block_id], "inspected an ineligible pane")
    if args.method == "process" then return agent.process end
    if args.method == "program_status" then
        if not agent.status then return nil, "method not found" end
        return {records={agent.status}}
    end
    assert(args.method == "program_resume_records")
    return {records={agent.record}}
end

local function agent(program, name, command)
    return {
        process={child={pid=1}, foreground={pid=42, name=name, argv0=program}},
        record={chosen=true, program=program, owner={pid=42, name=name},
            command=command, env={"PRIVATE=secret"}},
    }
end

local codex = agent("codex", "codex", {"/bin/codex", "resume", id})
local claude = agent("claude", "2.1.354", {"claude", "--resume", id, "--model", "opus"})
local pi = agent("pi", "node", {"pi", "--session", id})
for _, current in ipairs({codex, claude, pi}) do
    agents.agent = current
    local record = current.record
    local program = record.program
    rex.args = {[program]=id}
    local found = lookup()
    assert(found.status == "found" and found.agent == program)
    assert(found.host_id == "local" and found.session_id == "one")
    assert(found.window_id == "w" and found.block_id == "agent")
    for key in pairs(found) do
        assert(({status=true, agent=true, host_id=true, session_id=true,
            window_id=true, block_id=true})[key], "leaked a private record field")
    end
    local function rejects(key, value)
        local original = record[key]
        record[key] = value
        assert(lookup().status == "missing", key)
        record[key] = original
    end
    rejects("owner", {name="sh", pid=42})
    rejects("owner", {name=record.owner.name, pid=18})
    rejects("source", "detected")
    rejects("chosen", false)
    rejects("program", "other")
    rejects("command", {"other", record.command[2], id})
    rejects("command", {program, "exec", id})
    rejects("command", {program, record.command[2]})
    rejects("reported_command", {program, record.command[2], id .. "-extra"})
    rex.args.verify = found
    assert(lookup().matches)
    record.reported_command = {program, record.command[2], "different"}
    assert(lookup().matches == false)
    record.reported_command = nil
end

-- A new Codex session has no record until its first turn ends. The pane may
-- still hold one from an earlier process.
agents.agent = codex
rex.args = {codex=id}
codex.record.owner.pid = 7
local missing = lookup()
assert(missing.status == "missing" and missing.host_id == "local")
assert(#missing.unreported == 1)
local new = missing.unreported[1]
assert(new.pid == 42 and new.session_id == "one")
assert(new.window_id == "w" and new.block_id == "agent")
assert(new.state == nil and new.cwd == nil, "an older Rex has no status")
codex.status = {app="codex", owner={pid=42}, state="working", updated_at="then"}
codex.process.ancestors = {{cwd="/project"}, {cwd="/"}}
new = lookup().unreported[1]
assert(new.state == "working" and new.since == "then" and new.cwd == "/project")
codex.process.foreground.cwd = "/project/worktree"
assert(lookup().unreported[1].cwd == "/project/worktree")
codex.status.owner.pid = 7
assert(lookup().unreported[1].state == nil, "that status is from an earlier process")
rex.args.verify = {session_id="one", block_id="agent", pid=42}
assert(lookup().matches)
rex.args.verify.pid = 43
assert(lookup().matches == false)
rex.args.verify.pid = nil
assert(lookup().matches == false)
rex.args.verify = nil
codex.record.owner.pid = 42
codex.record.command[3] = "different"
assert(lookup().unreported == nil, "it already reported another session")
codex.record.command[3] = id
agents.agent = claude
rex.args = {claude="different"}
assert(lookup().unreported == nil, "only Codex reports late")

agents.agent = pi
rex.args = {pi=id, pi_file=file}
pi.record.command = {"pi", "--agent-dir", "/profile", "--session-dir", "/sessions",
    "--session", id, "-t", "read,grep"}
assert(lookup().status == "found")
pi.record.command = {"pi", "--session", file}
assert(lookup().status == "found")
rex.args.pi_file = file .. ".other"
assert(lookup().status == "missing")
pi.record.command = {"pi", "--system-prompt", "--session", id}
assert(lookup().status == "missing")
pi.record.command = {"pi", "--session", id}
pi.process.foreground.argv0 = "node"
assert(lookup().status == "missing")
pi.process.foreground.script = "/bin/pi"
assert(lookup().status == "found")

blocks.two = {pane("second")}
agents.second = codex
rex.args.codex = id
assert(lookup().status == "ambiguous")
codex.record.command[4] = "--extra"
assert(lookup().agent == "pi")
agents.second = pi
assert(lookup().status == "ambiguous")
blocks.two = nil
assert(not pcall(lookup), "a partial scan cannot prove uniqueness")
blocks.two = {}
local now = 0
os.time = function() now = now + 1; return now end
assert(not pcall(lookup), "a timed-out scan cannot prove uniqueness")
