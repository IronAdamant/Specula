@AGENTS.md
@HANDOFF.md

## Claude Code notes

- Start the engine (`cargo run -p specula`) before using the `specula` MCP server from `.mcp.json`. A session
  that starts with that server refusing the connection has found only that no engine is running.
- Before reporting a visual result as passing, have the `sight-skeptic` subagent check the captures.
- **Subagents are Opus or Sonnet, never the session's own model.** The definitions in `.claude/agents/`
  (`lane-builder`, `lane-finisher`, `lane-reviewer`, `sight-skeptic`, `perf-auditor`) carry their model and
  effort. Any other agent (`general-purpose`, `Explore`) is given `model` in the call, `opus` or `sonnet`:
  left out, it takes the session's model.
- **Commit messages end with the co-author line of the model that wrote the commit and with no session link**
  (AGENTS rule 11), whatever attribution the harness suggests.
- Claude Code is opened in the main checkout, whose branch `m6-first-hour` cannot be the working line itself.
  Edit, commit and gate in `C:/sf-una` (`m6-una`), then fast-forward here:
  `git -C "D:/Coding Projects/Specula" merge --ff-only m6-una`.
