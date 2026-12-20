# Tackroom

A local desktop app for people who switch between Claude Code, Codex, Antigravity and GitHub Copilot. Open it from the keyboard, find what guides an agent, and change it with confidence. A tack room is where the harnesses hang. The app was called Relay until version 0.3.

## The promise

I can write a rule once, choose who should read it, see the files that will change, and undo the edit later. My setup keeps working if I uninstall Tackroom. I can use an external editor at any time.

Start on macOS, for any Mac with version 13.3 or newer. Resolve paths from the current user, what the login shell sets, linked folders and selected folders, so it works on a Mac it has never seen. Keep the design portable to Windows and Linux. No account, telemetry or network access is required for the core experience.

## What opening the app feels like

The overview opens on **Personal**. One card per tool shows what that tool reads, what needs a look and the latest changes. The sidebar lists two kinds of place. **Personal** applies in every project and holds the profiles. **Projects** apply only in their own folder, and every project added stays listed until it is removed. Picking one changes scope for the entire window. Each harness has a small, distinct animated worker. Motion communicates selection or change, respects reduced motion and never pretends that an agent is running.

Use restrained typography, compact navigation and generous editing space. Keep the everyday actions in reach: the new rule box sits on every page, and filtering the list never changes who gets the rule. Use the keyboard to search across the library or bring up a small capture window from another app. Show the real path and likely readers next to the text. Closing the window only hides the app, so the capture shortcut keeps working. Unsaved text survives a restart and is marked in the list. A detected file is evidence of potential use, not proof that a particular live session loaded it.

## Everyday workflows

1. **Review.** Find instructions, skills and output styles by name, path or content. Distinguish shared files, linked copies and independent files. Follow links and imported files. Surface actionable problems such as ignored overrides, missing imports, missing metadata and broken links. Show the reason behind a warning.
2. **Change.** Edit the native file or add a rule to selected harnesses once. Keep their future edits independent unless they already share the same underlying file. The review shows only the changed lines first, names every destination and any additional readers, and saves with the same keys that opened it. Support native differences such as Claude's coding instructions setting in output styles.
3. **Recover.** Compare revisions side by side. Keep local history for changes made in Tackroom and changes observed outside it. Check again at startup. Edits between observations may be represented by one revision. Restoring an old revision is itself reversible. Offer Undo right after saving, and only where it still works.
4. **Experiment.** Duplicate a trusted personal setup into a profile, change its rules and turn skills on or off. A skill follows the live one until it is changed in that profile. A profile that is not in use says so and offers to use it. Switch one active profile at a time with backups and a preview. Turning a skill off in the profile in use takes its folder and links away after a review, and Tackroom keeps a full copy. Compare profiles and promote individual changes. Keep project snapshots separate by default. Configuration switching does not isolate running processes.
5. **Reuse.** Drag a skill to another harness. Check discovery first, then offer a copy by default or an explicit link. Include the whole folder, explain incompatible metadata and paths, and flag anything that needs human review. Never execute an imported script during inspection.

## Release boundaries

- **V1 · Manage.** Personal and project discovery, overview, instruction editing, multi-apply, Claude output styles, skills browser, unified search, keyboard capture, comparison, history, restoration and basic diagnostics. Include visual polish and worker identities from the start.
- **[V2 · Experiment](V2_PLAN.md).** Named profiles, selective promotion, skill transfer and conversion, broader bulk actions, advanced diagnostics and an interactive relationship view. [Try the workspace design with sample data](V2_DESIGN.html).
- **V3 · Extend.** MCP servers, hooks, custom agents, editable starter templates, optional AI assistance and validation on Windows and Linux. Revisit priorities after using V1.

Avoid account management, billing, chat history and background synchronization between separate files. The first release concerns local files. Website settings, policies, plugins and remote sessions can have additional sources beyond the app's view.

## A successful first week

Add a rule without opening Finder or a terminal. Discover a shared skill once and understand its readers. Catch an external edit before overwriting it. Restore the exact previous text after trying a change. These are hands-on checks, with no usage tracking.
