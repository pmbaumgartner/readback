-- rex do agent.lua pi=UUID      (also codex=UUID and claude=UUID)
-- Give every candidate when agents are nested. Only a unique live match
-- returns IDs. Never print or run a resume command. It can contain secrets.
local args = rex.args
local deadline = os.time() + 5

-- Any failed call invalidates the scan, even if we already found a match.
local function call(method, params)
    local reply = assert(rex.call(method, params))
    assert(os.time() < deadline, "Rex agent lookup timed out")
    return reply
end

local function names(path, program)
    return type(path) == "string" and path:match("([^/]+)$") == program
end

local function runs(process, program)
    -- Claude's process name can be a version number and Pi's can be node.
    return names(process.name, program) or names(process.argv0, program)
        or names(process.invoked_path, program) or names(process.script, program)
end

local function reported(record, foreground, program, id)
    if record.chosen ~= true or record.source ~= nil or record.program ~= program
        or record.owner.pid ~= foreground.pid or record.owner.name ~= foreground.name then
        return false
    end
    local cmd = record.reported_command or record.command
    if not names(cmd[1], program) then return false end
    if program == "codex" then
        return #cmd == 3 and cmd[2] == "resume" and cmd[3] == id
    elseif program == "claude" then
        return cmd[2] == "--resume" and cmd[3] == id
    end

    -- Pi puts profile directories before --session and tool flags after it.
    -- Sessions outside the session directory are reported by absolute path.
    local i = 2
    for _, flag in ipairs({"--agent-dir", "--session-dir"}) do
        if cmd[i] == flag then
            if not (cmd[i + 1] and cmd[i + 1]:sub(1, 1) == "/") then return false end
            i = i + 2
        end
    end
    return cmd[i] == "--session" and (cmd[i + 1] == id
        or (args.pi_file and args.pi_file:sub(1, 1) == "/" and cmd[i + 1] == args.pi_file))
end

-- Codex reports a new session only when its first turn ends, and /new withdraws
-- the previous one. Return what Rex knows about such a pane, for the caller to
-- compare with the time our session was created.
local function unreported(records, process, status)
    local fg = process.foreground
    for _, record in ipairs(records) do
        if record.program == "codex" and record.owner.pid == fg.pid then return end
    end
    -- Codex hides its own directory on Linux. Its shell is usually still there.
    local shell = process.ancestors and process.ancestors[1]
    local pane = {pid=fg.pid, cwd=fg.cwd or (shell and shell.cwd)}
    for _, record in ipairs(status and status.records or {}) do
        if record.app == "codex" and record.owner and record.owner.pid == fg.pid then
            pane.state, pane.since = record.state, record.updated_at
        end
    end
    return pane
end

-- Return the agent that reported our session, or else a Codex pane that has not
-- reported one yet.
local function matching(session, block)
    local function terminal(method)
        return call("block.method", {session_id=session, block_id=block, method=method})
    end
    local process = terminal("process")
    local fg = process.foreground
    if not (process.child and type(process.child.pid) == "number"
        and process.child.pid > 0 and fg) then return end
    local records, silent
    for _, program in ipairs({"codex", "claude", "pi"}) do
        local id = args[program]
        if id and runs(fg, program) then
            assert(type(fg.pid) == "number" and fg.pid > 0 and fg.name)
            records = records or terminal("program_resume_records").records
            for _, record in ipairs(records) do
                if reported(record, fg, program, id) then return program end
            end
            if program == "codex" then
                -- Status only narrows the choice, so an older Rex can lack it.
                silent = unreported(records, process, (rex.call("block.method",
                    {session_id=session, block_id=block, method="program_status"})))
            end
        end
    end
    return nil, silent
end

-- Recheck the selected agent after the caller has verified the pane's placement.
if args.verify then
    local pane = args.verify
    call("session.attach", {session_id=pane.session_id})
    local agent, silent = matching(pane.session_id, pane.block_id)
    return {matches=agent ~= nil or (silent ~= nil and silent.pid == pane.pid)}
end

local host = assert(call("server.status").host_id)
local found, unreported_panes
for _, session in ipairs(call("session.list").sessions) do
    local sid = assert(session.session_id)
    call("session.attach", {session_id=sid})
    for _, block in ipairs(call("session.list_blocks", {session_id=sid}).blocks) do
        if block.host_id == host and block.placement == "placed"
            and block.creator_name == "com.superlogical.terminal" then
            local bid = assert(block.block_id)
            local agent, silent = matching(sid, bid)
            if agent then
                if found then return {status="ambiguous"} end
                found = {status="found", agent=agent, host_id=host, session_id=sid,
                    window_id=assert(block.window_id), block_id=bid}
            elseif silent then
                silent.session_id, silent.block_id = sid, bid
                silent.window_id = assert(block.window_id)
                unreported_panes = unreported_panes or {}
                table.insert(unreported_panes, silent)
            end
        end
    end
end
return found or {status="missing", host_id=host, unreported=unreported_panes}
