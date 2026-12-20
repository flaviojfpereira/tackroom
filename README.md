# Tackroom

System Settings for your AI coding tools. A local macOS menu bar app for managing instructions, skills, MCP servers and output styles across **Claude Code, Codex, Cursor, Antigravity and GitHub Copilot**.

## What it does

- **Menu bar first.** Switch profiles, check config warnings, or press `⇧⌘Space` from any app to capture a rule without leaving your editor.
- **Auto-detects your tools.** Shows only the harnesses installed on your Mac (with `+ Add tool` to reveal others) and discovers recent Git repositories automatically, showing the combined Personal + Project context per tool.
- **Unifies MCP servers.** Discovers, adds, toggles and syncs MCP servers between native JSON (`~/.claude.json`, `~/.cursor/mcp.json`, `~/.gemini`, `~/.copilot`) and Codex TOML (`~/.codex/config.toml`) while keeping unrelated keys, comments and secret values safe.
- **Shares instead of duplicating.** Link instructions via `@import` or symlinks so edits stay in sync, compare drifted files side by side, and sync missing skills from the coverage matrix.
- **Safe profiles & 15 workflow templates.** Experiment in a separate draft—including turning skills or MCP servers off per profile—review every diff before writing, and undo any save in one click.
- **Zero lock-in & portable.** Edits your native files directly (including Git dotfiles repos) with no account or server. Export a redacted `.tackroom.json` bundle to move setups to another Mac, always importing as a draft first.

## Workflow templates

Open **Templates** on the Overview (or **Personal → New profile → Starting point**) to preview 15 workflow presets—including **Everyday coding**, **Idea to feature**, **Production fix**, **Ponytail**, **Matt Pocock**, **UB Mode**, **Grug** and focused task workflows. Every instruction, skill and Claude output style can be inspected and toggled individually without touching your active profile.

## Install

For macOS 13.3 or newer (Apple Silicon and Intel).

1. Download the disk image from [Releases](https://github.com/flaviojfpereira/tackroom/releases/latest) and drag **Tackroom** to Applications.
2. On first launch, open **System Settings → Privacy & Security** and click **Open Anyway**.

Tackroom resolves custom paths from `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME` and symlinked dotfiles repositories automatically.

## Build & test

Requires Xcode Command Line Tools, Node 22.12+ and Rust 1.91+.

```sh
npm ci
npm run tauri -- build --bundles app
open src-tauri/target/release/bundle/macos/Tackroom.app
```

Run `npm test` (after `npx playwright-core install webkit` once) to run all Rust unit tests and WebKit window tests against disposable home directories.
