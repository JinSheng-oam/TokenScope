---
name: tokenscope-manage
description: Manage the user's shared TokenScope skill library and MCP server configurations across coding agents (Codex, Claude Code, Claude Desktop, Antigravity, Pi Agent, DeepSeek Harness) via `tokenscope-cli`. Use whenever the user wants to inspect, install, check, update, bind, deploy, undeploy, remove, restore, or organize skills/presets, or list, add, edit, enable, disable, import, or remove MCP servers across agents. Prefer `tokenscope-cli` over manually editing agent config files because it shares the exact core implementation with TokenScope desktop, preserves atomic writes, source metadata, presets, trash recovery, and default secret redaction.
---

## Before doing anything

1. **Resolve the CLI first, then substitute the exact path it prints into every command.**

   On Windows (PowerShell 7):

   ```powershell
   $homeDir = if ($env:TOKENSCOPE_HOME) { $env:TOKENSCOPE_HOME } else { Join-Path $env:USERPROFILE ".tokenscope" }
   $binDir = Join-Path $homeDir "bin"
   $bin = Join-Path $binDir "tokenscope-cli.exe"
   $stamp = Join-Path $binDir ".version"
   if ((Test-Path $stamp -PathType Leaf) -and (Get-Item $stamp).Length -gt 0 -and (Test-Path $bin -PathType Leaf)) {
     $bin
   } elseif ((Test-Path $stamp -PathType Leaf) -or (Test-Path $bin -PathType Leaf)) {
     "BRIDGE_BROKEN"
   } else {
     $cmd = Get-Command tokenscope-cli -ErrorAction SilentlyContinue
     if ($cmd) { $cmd.Source }
   }
   ```

   On POSIX shells (macOS / Linux):

   ```bash
   D="${TOKENSCOPE_HOME:-$HOME/.tokenscope}/bin"
   B="$D/tokenscope-cli"
   if [ -s "$D/.version" ] && [ -x "$B" ]; then
     echo "$B"
   elif [ -s "$D/.version" ] || [ -e "$B" ]; then
     echo BRIDGE_BROKEN
   else
     P="$(command -v tokenscope-cli 2>/dev/null || true)"
     [ -x "$P" ] && echo "$P"
   fi
   ```

   The three outcomes:
   - **Path under `~/.tokenscope/bin/`** — published and SHA-256 verified by the TokenScope desktop app. Use it.
   - **`BRIDGE_BROKEN`** — an incomplete copy was left behind (binary without `.version` or stamp without binary). **Stop.** Ask the user to open TokenScope desktop once so it republishes a verified binary.
   - **Path from `PATH`** — standalone/CLI-only build. Usable, though it may differ in version from the desktop app.

   If nothing is printed, tell the user `tokenscope-cli` is not installed yet (or open TokenScope desktop once to publish it).

2. **Always pass `--json` when parsing output.**
   - Success writes `{"ok": true, "data": ...}` to stdout and exits `0`.
   - Errors write `{"ok": false, "code": "...", "message": "...", "details": ...}` to stderr with a non-zero exit code:
     - `1` (`ERROR` / `NOT_FOUND`): general failure
     - `2` (`USAGE_ERROR` / `AMBIGUOUS_CANDIDATE`): invalid arguments or multiple remote skill candidates
     - `3` (`TARGET_CONFLICT`): destination path already contains an unmanaged non-skill file/directory
     - `4` (`CONFIRMATION_REQUIRED`): destructive/removal action requires explicit `--yes`

## Mental model

TokenScope keeps **one central configuration home** at `~/.tokenscope/` (override with `TOKENSCOPE_HOME`):

- **Skills library**: `~/.tokenscope/skills/<name>/` (providers: `codex`, `claude`, `antigravity`, `pi`, `deepseek`).
  - **Library** (`install` / `remove`): owns the skill in `~/.tokenscope/skills/`. `remove` moves managed entries into `.tokenscope-trash/` (recoverable via `skills trash restore`).
  - **Deployment** (`deploy` / `undeploy`): controls which agents see the skill (`link` junction/symlink by default, or `copy`). Undeploying disables/removes the agent entry without deleting the library copy.
  - **Source binding** (`bind-source` / `.tokenscope-source.json`): links a skill to its GitHub or `skills.sh` origin for `check` and `update`.
  - **Presets** (`skill-presets.json`): reusable snapshots of the skill × agent enable matrix, shared with TokenScope desktop.
- **MCP unified library**: `~/.tokenscope/mcp.json` (providers: `codex`, `claude`, `claude-desktop`, `antigravity`, `pi`, `deepseek`).
  - Central definitions live in `mcp.json`; each agent has its own native config (TOML/JSON/YAML).
  - `mcp enable/disable` toggles a server for one or more agents without losing the central template.
  - `env` and `headers` values are **redacted as `<redacted>` by default** in CLI output.

## Quick diagnostics

```bash
"$TS" --json repo status
"$TS" --json agents list
```

Always check these first when an agent is missing a skill/MCP or reports a config error.

## Skills workflows

### List, inspect, and check status

```bash
"$TS" --json skills list
"$TS" --json skills list --provider codex --enabled-only
"$TS" --json skills list --source-type skills.sh --tag frontend
"$TS" --json skills list --include-builtin
"$TS" --json skills show <name>
"$TS" --json skills status <name>
```

### Install from local folder, GitHub URL, or skills.sh

```bash
# Inspect remote candidates first (read-only)
"$TS" --json skills inspect vercel-labs/agent-skills@vercel-composition-patterns

# Install into central library only (default)
"$TS" --json skills install owner/repo@skill

# Install from GitHub subpath or local directory and deploy immediately
"$TS" --json skills install https://github.com/owner/repo/tree/main/skills/demo --agent codex --agent claude
"$TS" --json skills install ./my-skill --name my-skill --local --agent antigravity
```

If `install` returns `AMBIGUOUS_CANDIDATE` (exit `2`), show the candidate list in `details.candidates` and ask the user which `--skill-path` to install.

### Check, update, detect, and bind sources

```bash
"$TS" --json skills check --all
"$TS" --json skills update <name>
"$TS" --json skills update --all
"$TS" --json skills detect-source --all
"$TS" --json skills bind-source <name> https://github.com/owner/repo/tree/main/skills/demo
```

`update` uses TokenScope's saved proxy configuration (`update-network.json`) automatically. When a batch update reports per-skill `ok: false`, surface every failed skill's exact `error` string.

### Deploy / undeploy per agent

```bash
"$TS" --json skills deploy <skill> --agent codex --agent claude
"$TS" --json skills deploy <skill> --agent antigravity --mode copy
"$TS" --json skills undeploy <skill> --agent codex
```

If `deploy` exits `3` (`TARGET_CONFLICT`), nothing was touched. Report every path in `details.conflicts` and ask the user how to handle it; never delete unmanaged files for them.

### Remove and trash recovery

Always preview with `--dry-run` before removing, and only pass `--yes` after user confirmation:

```bash
"$TS" --json skills remove <name> --dry-run
"$TS" --json skills remove <name> --yes

"$TS" --json skills trash list
"$TS" --json skills trash restore "<slot-path>"
"$TS" --json skills trash purge "<slot-path>" --yes
```

### Presets and manifests

```bash
"$TS" --json skills presets list
"$TS" --json skills presets save "Work"
"$TS" --json skills presets apply "Work" --dry-run
"$TS" --json skills presets apply "Work"
"$TS" --json skills presets delete "Old" --yes

"$TS" --json skills manifest export
"$TS" --json skills manifest preview ./manifest.json
```

## MCP workflows

### List and inspect (redacted by default)

```bash
"$TS" --json mcp list
"$TS" --json mcp list --provider codex
"$TS" --json mcp show <name>
"$TS" --json mcp show <name> --provider claude-desktop
```

Never pass `--include-secrets` unless the user explicitly asks to inspect a raw secret value, and never copy secret values into logs, docs, or summaries.

### Add / update an MCP server

Prefer `--from-json -` (stdin) or a JSON file when passing `env` / `headers` so secrets never appear in command-line arguments or shell history:

```bash
# Simple stdio server via flags
"$TS" --json mcp upsert codegraph --transport stdio --command codegraph --arg serve --arg --mcp --agent codex --agent antigravity

# With env/headers via stdin JSON (preferred for secrets)
cat <<'EOF' | "$TS" --json mcp upsert my-api --from-json - --agent codex
{"transport":"http","url":"https://example.com/mcp","headers":{"Authorization":"Bearer ..."}}
EOF

# Agent-specific override without changing the central template
"$TS" --json mcp upsert my-api --from-json ./override.json --provider-override claude
```

### Enable / disable per agent

```bash
"$TS" --json mcp enable <name> --agent codex --agent claude
"$TS" --json mcp disable <name> --agent claude-desktop
"$TS" --json mcp enable <name> --all
"$TS" --json mcp disable <name> --all
```

### Remove and batch import

Always preview removal with `--dry-run` before passing `--yes`:

```bash
"$TS" --json mcp remove <name> --dry-run
"$TS" --json mcp remove <name> --agent codex --yes
"$TS" --json mcp remove <name> --delete-central --yes

# Import from {"mcpServers": {...}}, a server map, or a JSON array
"$TS" --json mcp import ./mcp-snippet.json --agent codex --agent antigravity
"$TS" --json mcp import - --agent claude --overwrite < ./mcp-snippet.json
```

## Pitfalls

- **`skills install` without `--agent`** only adds the skill to `~/.tokenscope/skills/`. Follow up with `skills deploy` when the user wants an agent to see it.
- **Claude Code vs Claude Desktop MCP**: use `--agent claude` for Claude Code (`~/.claude.json`) and `--agent claude-desktop` for Claude Desktop (`claude_desktop_config.json`).
- **Missing `--yes` exits `4`**: never bypass safety confirmations without asking the user first, especially for `skills remove`, `skills trash purge`, `skills presets delete`, and `mcp remove`.
- **Do not manually edit agent config files** when `tokenscope-cli` supports the operation — manual edits risk corrupting TOML/YAML formatting or bypassing central-library sync tracking.
- **MCP output is redacted by default**: seeing `"<redacted>"` means the key is present and protected, not empty.
