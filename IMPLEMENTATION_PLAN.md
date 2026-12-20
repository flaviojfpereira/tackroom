# Relay · V1 implementation plan

Build a macOS desktop utility, first against disposable home and project folders. Each milestone below has a check. A release must pass the combined checks at the end. See [the product brief](PRODUCT.md) for subsequent releases.

## Architecture

Use Tauri 2 and a React / TypeScript interface. The full window and quick capture window share the editor and change preview. Rust owns folder selection, path resolution, file operations and SQLite. Limit the webview to typed app commands and local assets. Never render imported Markdown as executable HTML.

The files each harness reads remain authoritative. Store recent folder choices and observed revisions in an app-private local database, outside projects. History can contain private text. Keep it on this machine, out of logs, and out of version control. Avoid indexing general settings, credentials, sessions and arbitrary project files.

## Delivery order

1. **Desktop foundation.** Build a launchable macOS bundle. Start in Personal, allow native folder selection and retain recent folders. Check launch outside the source directory.
2. **Read-only inventory.** Resolve the OS home and supported overrides. Enumerate known names and bounded skill and rule folders, walking from a chosen project folder toward its repository root where appropriate. Identify files by resolved path. Record every reader and distinguish an ignored file from a missing one. Test with shared skills, nested projects, overrides and a missing installation.
3. **Safe editing.** Begin with one existing Markdown file. Preview the old and new text and resolve its path again at save time. Reject stale, ambiguous or unsafe targets. Snapshot before replacing via a sibling temporary file. Confirm an external edit wins over a stale draft and an undo restores the exact content.
4. **Native formats and multi-apply.** Add each harness's instruction destinations and Claude style files. New destinations require explicit selection. Show additional possible readers, deduplicate targets, validate the entire selection before writing and report any partial completion. Exercise a mixed existing/new selection and a failed write.
5. **Skills.** Read skill descriptions and source paths, group aliases by physical file and surface invalid or broken entries without running code. Verify that same-name independent skills stay distinct.
6. **Everyday UI.** Build the four-worker overview, filters, library, search, editor, side-by-side previews and a global shortcut. Test keyboard navigation, empty states, long paths, compact windows and reduced motion.
7. **Recovery.** Refresh on focus, periodically while open and on startup. Compare observed text to the last snapshot. Keep drafts intact and use the same guarded write path for restoration. Test an external change, deletion, recreation and a conflicting restore.
8. **Packaging.** Build a macOS app and launch the bundle with a disposable setup. Check that the normal app never writes a harness file on initial scan. Local distribution comes first. Signing for other machines and non-macOS validation are separate work.

## Discovery references

| Harness | Personal starting points | Project starting points |
| --- | --- | --- |
| [Claude Code](https://code.claude.com/docs/en/memory) | CLAUDE_CONFIG_DIR or ~/.claude | CLAUDE.md, CLAUDE.local.md, .claude |
| [Codex](https://developers.openai.com/codex/guides/agents-md/) | CODEX_HOME or ~/.codex, ~/.agents/skills | AGENTS.override.md before AGENTS.md, .agents/skills |
| [Antigravity](https://antigravity.google/docs/rules/) | ~/.gemini, ~/.gemini/config, ~/.agents/skills | GEMINI.md, AGENTS.md, .agents and legacy .agent |
| [Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) | ~/.copilot, ~/.agents/skills | .github, AGENTS.md, CLAUDE.md, GEMINI.md, .claude/rules and shared skill folders |

Also consult [Claude styles](https://code.claude.com/docs/en/output-styles), [Codex skills](https://developers.openai.com/codex/skills/), [Antigravity skills](https://antigravity.google/docs/skills/) and [Copilot skills](https://docs.github.com/en/copilot/concepts/customizations/agent-skills). Treat this as a map of local sources. Trust, launch arguments, application version, managed policies and dynamic imports can change runtime behavior.

## Acceptance

With Node, npm, Rust and the macOS command line tools installed, run `npm ci` once after checkout. For development run `npm run tauri -- dev`. For release run the following from the repository root.

```sh
npm run build && cargo test --manifest-path src-tauri/Cargo.toml && npm run tauri -- build --bundles app
```

Open the resulting app. In an isolated project, add a rule to two destinations, compare, save, edit externally, verify the conflict warning and restore. Check search, a shared skill, a Claude style and quick capture. Record untested surfaces separately. Do not treat compilation alone as acceptance.

## Local build notes

- **Shortcuts.** ⌘K searches the library. ⌘N starts an instruction. ⇧⌘Space opens quick capture while Relay is running. The sidebar opens the same window if the shortcut is taken. ⌘Return reviews an edit.
- **Storage.** Relay observes the selected scope on focus and every 12 seconds while visible. On macOS, recent project paths and full instruction and style revisions are kept in `~/Library/Application Support/app.relay.harnesses/relay.sqlite3`. This is a private local directory. Its database is unencrypted and has no automatic expiry. Removing the app does not remove that history.
- **Limits.** Text files must be UTF-8 and at most 1 MiB. Skill sources are read-only. V1 creates and edits Claude styles. Select a style in Claude Code to activate it. Linked instruction files and linked folder roots are skipped. Discovery covers conventional local locations, without evaluating arbitrary custom manifests or launching a harness.
- **Recovery.** Relay checks every destination before the first write. Each file is replaced separately. If a later write fails, check the reported file count and use History to restore any successful changes. External changes between observations can be missed.
- **Local distribution.** The app uses an ad-hoc macOS signature. Notarization, Windows and Linux packaging remain outside this build.
