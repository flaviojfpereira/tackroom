# Tackroom

A tack room is where the harnesses hang. This one is a Mac app for the files that guide your coding agents: the instructions, skills and output styles of **Claude Code, Codex, Antigravity and GitHub Copilot**.

Write a rule once, choose which tools get it, see the exact lines that will change, and save. One click takes it back.

## What sets it apart

- **It knows who reads what.** Tools share files, follow links and import other files. Tackroom traces all of it, so you see which tools an edit will reach, and which imports lead nowhere.
- **It checks a skill before copying it.** Where tools differ, it adapts the copy. Where the copy would behave differently, it stops and says why.
- **It never overwrites blindly.** You review every change first. If the file was edited elsewhere in the meantime, the save is refused. Earlier versions stay within reach.
- **It lets you experiment.** Make a profile, change its rules and turn off skills you don't want there. Use it, then switch back.
- **It leaves your files yours.** Tackroom edits the real files where they already live, with no account and no server. Remove the app and your setup still works. Only skills you turned off live inside Tackroom, so turn those back on first.

Press ⇧⌘Space to add a rule from any app while Tackroom is running.

## Install

For macOS 13.3 or newer, on Apple and Intel Macs.

1. Download the disk image from [Releases](https://github.com/flaviojfpereira/tackroom/releases/latest), open it and drag Tackroom to Applications.
2. Open Tackroom. Apple has not checked this app, so macOS blocks it the first time. Go to System Settings, Privacy & Security, and click **Open Anyway**.

It finds your files by itself, also in a dotfiles repository or in a folder you set with `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or `COPILOT_HOME`.

## Build it yourself

You need the Xcode command line tools, Node 22.12+ and Rust 1.91+.

```sh
npm ci
npm run tauri -- build --bundles app
open src-tauri/target/release/bundle/macos/Tackroom.app
```

`npm test` runs every check against a throwaway home folder. Run `npx playwright-core install webkit` once before it.

The thinking behind it is in [PRODUCT.md](PRODUCT.md).
