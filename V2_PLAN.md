# Relay V2 · Experiment

**First useful release** — Duplicate Daily, try a change in Experimental, compare it with the real setup and keep just the part that worked. A user should always know which profile is on disk and how to get back.

[Interactive design study](V2_DESIGN.html) · [Product brief](PRODUCT.md) · [V1 implementation and limits](IMPLEMENTATION_PLAN.md)

This is the implementation proposal. The design study uses fictional data in memory. It cannot change a harness. V1 stays installed until a V2 build passes the release checks.

## The everyday flow

1. Open **Personal**. The first run labels the current setup **Daily · Active**. No harness file changes during onboarding.
2. Duplicate Daily as **Experimental**. Paste a rule, bring in a skill or change an output style. A draft belongs to the selected profile. Leaving the view preserves it.
3. **Compare** shows what differs from the active setup, including omissions, links and extra readers. Choose **Try profile** to review the complete switch, or **Promote selected** to bring only chosen changes into Daily.
4. Before touching disk, show the destination, exact changes, backup and any sessions that might need a restart. Confirm once. The active badge moves only after verification. A fresh harness session is the best way to evaluate a change.
5. Keep useful changes, switch back to Daily or undo the operation from History. Switching is local to this machine. Already-running agents may retain context.

## A workspace closer to T3 Code

Keep the unified Personal overview and four harness filters. Move the files and the current task into the foreground. Use the same layout for browsing, comparing and editing.

| Area | V2 decision |
| --- | --- |
| Left sidebar | A small Relay wordmark beside the macOS window controls, search with ⌘K, then Overview, Instructions, Skills, Output styles and History. Group profile rows below with a quiet monogram, short status and selected-row fill. Show recent projects under their own heading. |
| Top bar | A 48–52 px draggable strip. Use a scope / profile / view breadcrumb, back and forward, search and panel toggles. Keep the active profile in view even when another profile is selected. |
| Center | Open files inline. Replace the four large gradient cards with compact filter rows and 16–20 px worker glyphs. Show file path, type, likely readers and time. Switch between source, diff and history without losing scroll or selection. |
| Right inspector | A single collapsible panel for the selected item. Show the real location, aliases, readers and why each can see it. Selecting a reader traces the path back to the file. Put compatibility issues and suggested actions here. |
| Bottom composer | A restrained rounded input for a new rule, with destination and harness chips plus a single review action. Show **Draft in Experimental** or **Writes to Daily** in text. Keep ⇧⌘Space as a compact version of this interaction. |

**Visual direction.** Follow the current T3 Code desktop layout, with near-black canvas, subtle dividers, charcoal selected rows and restrained icons. Use 13–14 px system UI text, 12 px metadata, 13 px monospace paths and diffs, and one bright primary action. Reserve color for worker identity, changes and warnings. Animate a worker briefly after a successful operation. Remove continuous idle animation and respect reduced motion. Pair every status color with a word or symbol.

**Layout checks.** At the current 1160 × 780 default, use roughly 236 px for navigation and 250 px for the inspector. At the 900 × 610 minimum, turn the inspector into a sheet and prefer a unified diff. At 1440 px, allow side-by-side comparison. Preserve the 570 × 430 capture minimum. Long paths must be copyable and expandable. Arrow keys move through rows, Enter opens, Space selects, ⌘Return reviews and Escape dismisses one layer. Keep native text shortcuts and never discard a dirty draft on a scope change.

## Scope and ownership

| Context | Authoritative content | Effect of saving |
| --- | --- | --- |
| Active personal profile | Current native files plus observed history | Preview, verify and write to the declared destinations. |
| Inactive personal profile | Independent local snapshot and draft revisions | Update Relay storage only. Activation and promotion are separate explicit actions. |
| Project | Files under the selected project and its known ancestor scopes | Keep V1 project editing. Personal switches never rewrite a repository. A project snapshot can be compared or restored independently. |
| Shared skill | One physical folder, possibly reached by many paths | List all known aliases and readers. A linked item stays explicitly shared or becomes a private copy through a reviewed operation. |

The initial managed set covers personal instructions, modular rules, Claude output styles and explicitly included skill folders. Preview the coverage and exclusions when creating a profile. Only track files that Relay can recover. An omitted or newly discovered file stays untouched. A recorded absence is a distinct state. Remove a previously managed item only when the reviewed change explicitly calls for it. Never sweep a whole harness directory to match a profile.

Exclude credentials, session logs, databases owned by harnesses, provider settings, entire plugin caches, MCP configuration and hooks. Do not copy every discovered skill automatically. Offer inclusion for user-owned skill bundles after review. Project-bound or externally maintained links stay visible with a reason when excluded. Keep new snapshots locally in the same private data area as V1. Explain the existing lack of database encryption and show storage usage before importing bundles.

## Build order and exit conditions

### 1 · Workspace and comparison

- Reshape [the app shell](src/main.tsx) and [styles](src/styles.css) first using the existing inventory. Reuse [workers and reader badges](src/library.tsx). Move the [editor and comparison](src/Editor.tsx) into the center pane. Keep a modal for confirming a risky write.
- Add a selected file, selected profile and active profile as separate state. Key drafts by scope, profile and destination. Use the same state rules in quick capture. A refresh can flag a conflict but must preserve typed text.
- Replace the current first-to-last-change highlight with line-level differences for separated edits. Offer side-by-side and unified layouts. Keep additions, deletions, binary resources and link changes distinguishable.

**Exit check.** Complete all V1 tasks at default and minimum window sizes. Editing an inactive sample and switching tabs produces zero native writes. The reader inspector works from both a file and a harness.

### 2 · Independent profiles and migration

- Extend [the local store](src-tauri/src/store.rs) with a versioned migration. Preserve V1 projects, revision IDs and restore behavior. Back up the database before migration. Create Daily exactly once and keep previous records accessible as earlier history. Do not rewrite the live configuration to initialize it.
- Store a stable profile ID, display name, parent snapshot, current revision and one active personal ID. Record each entry by logical root plus relative path, kind, contents or explicit absence, mode and link metadata. Re-resolve roots on every preview. Require review if an override moved.
- Duplicate, rename, compare, archive and restore inactive profiles. A duplicate can reference immutable content until edited. Never point two independent drafts at the same mutable object. Block archival of the active or last profile.
- Associate external changes with the active profile only. V1 observes on focus and every 12 seconds while visible. Rescan immediately before review and commit. If Daily and Experimental changed the same file since duplication, compare against the common base and require a resolution.

**Exit check.** Upgrade a populated V1 fixture twice, restart, recover a V1 revision, edit both copies independently and observe an external change. A dry run and a canceled switch leave the original tree byte-identical.

### 3 · Reversible switching and promotion

V1 accepts up to four text edits and replaces each file independently. A profile switch can span many paths. Removing the four-file guard alone could leave half a profile installed.

1. Have Rust derive the operation from profile IDs, selected changes and trusted roots. Return a frozen preview with expected profile generation, paths, before and after identities, affected readers and conflicts. Keep the current direct-edit guard until the new path is tested.
2. Serialize commits from both windows and prevent overlapping writers from a second app instance. Recheck source and destination contents, aliases, permissions, roots, free space and expected absence before the first write. Reject stale or redirected paths. Invalidate outdated capture previews after a switch.
3. Persist a recovery record and complete before-images before replacing anything. Stage replacements beside their destinations. Preserve bytes, modes and link identity. Record each replacement and verify it. Local database transactions cannot roll back filesystem operations on their own.
4. Change the active ID and finalize grouped history only after all destinations match. Broadcast the result to both windows. Undo uses a new reviewed operation, keeping the prior record intact.
5. On failure or restart, reconcile each path against its before and after states. Restore only changes attributable to Relay. Pause on unfamiliar contents, preserve the external edit and show exact recovery choices. Block competing writes while recovery is outstanding.

**Promotion** targets selected text changes or complete skill bundles. If the destination profile is inactive, update its snapshot only. If active, use the same reviewed commit. Preserve all unrelated changes. Switching profiles always reviews the entire switch.

**Exit check.** Inject failure after each stage of a six-file switch, including termination after the last file and before the active ID changes. Restart twice. Confirm a consistent setup or an explicit blocked conflict. No write outside the manifest, duplicate history record or silent external overwrite is acceptable.

### 4 · Skill transfer and conversion

Extend [discovery](src-tauri/src/discovery.rs) to retain each discovery route and its scope. The existing inventory groups resolved skill files and marks them read-only. Add a complete folder manifest before enabling transfer. Use a drag target on a harness or profile and an equivalent **Copy to…** menu. Dropping always opens a preview.

| Target | Suggested personal folder | Suggested project folder |
| --- | --- | --- |
| [Claude Code](https://code.claude.com/docs/en/skills) | Claude configuration root / skills | `.claude/skills` |
| [Codex](https://developers.openai.com/codex/skills/) | `~/.agents/skills` | `.agents/skills` |
| [Antigravity](https://antigravity.google/docs/skills/) | `~/.gemini/config/skills` | `.agents/skills` |
| [Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) | `~/.copilot/skills` | `.github/skills` |

These are candidate locations. Check the actual discovery routes, target client and local overrides first. A Codex destination in a shared folder can also reach Antigravity and Copilot. Show any extra readers before confirmation.

- **Already available** opens the current source. Same name with different content offers compare, rename or explicit replacement. Never duplicate a physical target because it has two aliases.
- **Copy** is the default. Preserve supporting scripts, templates, references, assets, binary bytes and executable modes. Leave portable relative references alone. Rewrite only unambiguous references into the copied tree and show each change.
- **Link** is opt-in. Show the shared source and consequences. Permit it only for supported, validated destinations whose source will remain available across profiles. Refuse cycles, escaping links, special files and ambiguous targets. Removing a link must never delete its source.
- **Conversion** reports preserved, converted, unresolved and blocking items. Check required metadata, tool names, root variables, dependencies and invocation restrictions. For example, a Claude manual-only skill needs a reviewed equivalent in Codex's `agents/openai.yaml`. Do not silently drop tool restrictions, shell behavior or forked execution. Block installation when missing behavior would broaden permissions or automatic execution. Leave the source untouched and never run bundled code.

**Exit check.** Exercise all twelve directed harness pairs with personal and project fixtures. Include a shared destination, existing alias, name collision, missing dependency, executable helper, unresolved variable and escaping link. Verify round-trip undo and that inspection runs no skill scripts.

### 5 · Bulk changes, diagnostics and relationships

- Support multi-selection for copy, promotion and restoration. Show selection count, unique destinations, additional readers, warnings and blockers. Exclude hidden rows unless explicitly selected. Reuse the same preview and recovery path. No mass deletion or automatic sync.
- Feed the inspector and an expandable relationship view from the same evidence. Trace **harness → discovery path → resolved item → other readers** in either direction. Separate observed paths from inferred readers. Show why a file may be ignored.
- Flag divergent copies, broken links, shadowing, invalid activation metadata, missing resources and unsupported conversions. Each result includes the affected path, evidence and a direct action. Deterministic checks only.

**Exit check.** Two aliases and one divergent copy appear as two physical items. A bulk selection writes each destination once. Fixing a problem externally removes its warning on rescan without losing the selection.

## Release gate

Keep the current Tauri, Rust, React and SQLite stack. Extend [native commands](src-tauri/src/main.rs) narrowly and keep paths and write decisions in Rust. Reuse [the disposable test fixtures](src-tauri/src/tests.rs). Add coverage for every exit condition above and keep the original eleven tests running.

Run from the repository root on macOS with the V1 prerequisites installed.

```sh
npm run build && cargo test --manifest-path src-tauri/Cargo.toml && cargo clippy --manifest-path src-tauri/Cargo.toml --tests -- -D warnings && npm run tauri -- build --bundles app
codesign --verify --strict src-tauri/target/release/bundle/macos/Relay.app
```

Open the candidate with a disposable home and project. Duplicate Daily, try an instruction and skill, compare, activate, edit externally, promote only one change, return to Daily and undo. Check across-app capture, simultaneous windows, keyboard-only navigation, reduced motion, narrow layouts and restart recovery. Compare the fixture trees and history after each operation. Verify the app offline. Preserve a recoverable V1 database and bundle before installing over V1.

**First development handoff.** Deliver the new workspace and the independent profile comparison flow together. Demonstrate that drafts survive restart and never touch live files. Gate activation and live promotion on recovery testing. Keep MCP management, hooks, custom agents, templates, AI support and cross-platform release work in V3.
