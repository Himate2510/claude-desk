# Claude Desk

Local Tauri v2 desktop GUI for Claude Code. It authenticates **only** through the
official `claude` CLI's OAuth (Claude Pro/Max) login. Every spawned `claude` process has
`ANTHROPIC_API_KEY`, `CLAUDE_API_KEY` and `ANTHROPIC_AUTH_TOKEN` removed, and the app has no
API-key field anywhere.

## Run the prebuilt tarball (Arch / Arch-based)

```bash
sudo pacman -S --needed webkit2gtk-4.1 gtk3 librsvg libayatana-appindicator openssl
tar xzf claude-desk-linux-x86_64.tar.gz && cd claude-desk && ./claude-desk
```
The `claude` CLI must be installed and on `PATH`; sign in from the app ("Sign in with Claude Pro (OAuth)").

## Build from source

Linux build deps — Arch: `webkit2gtk-4.1 base-devel openssl librsvg libayatana-appindicator xdotool`;
Debian/Ubuntu: `libwebkit2gtk-4.1-dev build-essential libssl-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev pkg-config`.
Also Rust (stable) and Node 18+.

```bash
npm install
npm run build              # tsc: ui/src -> ui/js
cd src-tauri && cargo build --release   # binary: src-tauri/target/release/claude-desk
```
Dev: `npm run tauri dev`.

## Slash commands
Type `/` in the composer for a palette. App commands: `/new`, `/clear`, `/model`, `/mode`, `/theme`, `/stop`.
Everything else (`/advisor opus`, `/context`, `/compact`, skills, custom commands…) is forwarded to `claude -p`;
the command list comes from the CLI's `init` event and its output is shown in the chat.
The session list only shows chats created in Claude Desk (other apps' transcripts still count toward usage totals).

## Notes
- Prompts run as `claude -p --output-format stream-json --verbose --include-partial-messages --forward-subagent-text` (+ `--resume`, `--model`, `--permission-mode`); the prompt is sent on stdin.
- In `-p` mode tools that need approval are denied under `default` mode; use `acceptEdits` or `plan`. Denials are shown in the chat.
- Usage is cached in SQLite (`usage.sqlite` in the app data dir) from live streams and a background scan of `~/.claude/projects/**/*.jsonl`. "API-equivalent value" comes from `result.total_cost_usd`/`modelUsage`, so it only covers runs made through this app.
- Theme: Dark / Light / System, cycle with the header button or Ctrl/Cmd+Shift+L.
