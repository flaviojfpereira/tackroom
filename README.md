# Tackroom

A tack room is where the harnesses hang. This one is a Mac menu bar app for the files that guide your coding agents: the instructions, skills, MCP servers and output styles of **Claude Code, Codex, Cursor, Antigravity and GitHub Copilot**.

Write a rule once, choose which harnesses get it, see the exact lines that will change, and save. One click takes it back.

![The Overview: one card per harness with its instructions, skills and MCP servers, above the skill gaps](screenshots/home.png)

## See what every harness reads

One card per harness: its instructions, their token cost, its skills and MCP servers. No more digging through hidden folders.

## Write once, review, save

Pick who should hear the rule. You see the exact lines that change in each file before anything is written.

![Review dialog showing the same new line added to three instruction files](screenshots/review.png)

## Capture a thought from anywhere

Press `⇧⌘Space` in any app, type the rule, and get back to work. Tackroom waits in your menu bar.

<img src="screenshots/quick-rule.png" width="640" alt="Quick rule window with a rule aimed at Claude Code, Codex and Cursor">

## Close the skill gaps

The skill you love in Claude is probably missing in Codex. Spot it, click `+`, done.

![Matrix of skills against the five harnesses, with gaps marked](screenshots/skills.png)

## MCP servers, one switchboard

Add a server once and copy it across harnesses. JSON or TOML, your comments and secrets stay where they are.

![MCP servers listed with a toggle for each harness](screenshots/mcp.png)

## Try a new way of working, safely

Start from one of 15 templates, such as **Idea to feature**, **Ponytail** or **Grug**, and keep only the parts you want. It opens as a draft, so your current setup stays untouched until you switch.

![New profile dialog with the Idea to feature template and its parts](screenshots/templates.png)

## Yours, and reversible

Tackroom edits your own files, with no account and no server. Every save can be undone. Instructions can be shared by link or `@import` so they never drift apart, and a redacted export moves your setup to another Mac.

## Install

For macOS 13.3 or newer (Apple Silicon and Intel).

1. Download the disk image from [Releases](https://github.com/flaviojfpereira/tackroom/releases/latest) and drag **Tackroom** to Applications.
2. On first launch, open **System Settings → Privacy & Security** and click **Open Anyway** (if macOS says the app is damaged because it is unsigned, run `xattr -cr /Applications/Tackroom.app` once).

Tackroom resolves custom paths from `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME` and symlinked dotfiles repositories automatically.

## Build & test

Requires Xcode Command Line Tools, Node 22.12+ and Rust 1.91+.

```sh
npm ci
npm run tauri -- build --bundles app
open src-tauri/target/release/bundle/macos/Tackroom.app
```

Run `npm test` (after `npx playwright-core install webkit` once) to run all Rust unit tests and WebKit window tests against disposable home directories. `npm run build && node tests/screenshots.mjs` retakes the pictures from a made-up setup, except the top one, a real window.
