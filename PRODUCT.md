# Relay

A local desktop app for people who switch between Claude Code, Codex, Antigravity and GitHub Copilot. Open it from the keyboard, find what guides an agent, and change it with confidence. Relay is a working name.

## The promise

I can write a rule once, choose who should read it, see the files that will change, and undo the edit later. My setup keeps working if I uninstall Relay. I can use an external editor at any time.

Start with a personal installation on macOS. Resolve paths from the current user, environment overrides and selected folders. Keep the design portable to Windows and Linux. No account, telemetry or network access is required for the core experience.

## What opening the app feels like

The overview opens on **Personal**. A folder picker and recent projects change scope for the entire window. Each harness has a small, distinct animated worker. Selecting one filters the library. Motion communicates selection or change, respects reduced motion and never pretends that an agent is running.

Use restrained typography, compact navigation and generous editing space. Keep the everyday actions in reach. Use the keyboard to search across the library or bring up a small capture window from another app. Show the real path and likely readers next to the text. A detected file is evidence of potential use, not proof that a particular live session loaded it.

## Everyday workflows

1. **Review.** Find instructions, skills and output styles by name, path or content. Distinguish shared files, linked copies and independent files. Surface actionable problems such as ignored overrides, missing metadata and broken links. Show the reason behind a warning.
2. **Change.** Edit the native file or add a rule to selected harnesses once. Keep their future edits independent unless they already share the same underlying file. Preview every destination and any additional readers. Support native differences such as Claude's coding instructions setting in output styles.
3. **Recover.** Compare revisions side by side. Keep local history for changes made in Relay and changes observed outside it. Check again at startup. Edits between observations may be represented by one revision. Restoring an old revision is itself reversible.
4. **Experiment.** Duplicate a trusted personal setup into an independent profile. Switch one active profile at a time with backups and a preview. Compare profiles and promote individual changes. Keep project snapshots separate by default. Configuration switching does not isolate running processes.
5. **Reuse.** Drag a skill to another harness. Check discovery first, then offer a copy by default or an explicit link. Include the whole folder, explain incompatible metadata and paths, and flag anything that needs human review. Never execute an imported script during inspection.

## Release boundaries

- **V1 · Manage.** Personal and project discovery, overview, instruction editing, multi-apply, Claude output styles, skills browser, unified search, keyboard capture, comparison, history, restoration and basic diagnostics. Include visual polish and worker identities from the start.
- **[V2 · Experiment](V2_PLAN.md).** Named profiles, selective promotion, skill transfer and conversion, broader bulk actions, advanced diagnostics and an interactive relationship view. [Try the workspace design with sample data](V2_DESIGN.html).
- **V3 · Extend.** MCP servers, hooks, custom agents, editable starter templates, optional AI assistance and validation on Windows and Linux. Revisit priorities after using V1.

Avoid account management, billing, chat history and background synchronization between separate files. The first release concerns local files. Website settings, policies, plugins and remote sessions can have additional sources beyond the app's view.

## A successful first week

Add a rule without opening Finder or a terminal. Discover a shared skill once and understand its readers. Catch an external edit before overwriting it. Restore the exact previous text after trying a change. These are hands-on checks, with no usage tracking.
