#!/bin/bash
# Installs the disk image on a Mac that never had Tackroom, uses the real app and checks the files.
# It writes to the real home folder, so it only runs on a throwaway Mac.
set -euo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "Only for a throwaway Mac"; exit 1; }
image=$1
app=/Applications/Tackroom.app
data="$HOME/Library/Application Support/app.tackroom.harnesses/tackroom.sqlite3"
mkdir -p shots
shot() { screencapture -x "shots/$1.png" || true; }
fail() { echo "FAILED: $1"; shot failed; exit 1; }
wait_for() { for _ in $(seq 60); do eval "$2" && { echo "ok: $1"; return; }; sleep 0.5; done; fail "$1"; }
ui() { osascript -l JavaScript tests/fresh-mac.js "$@"; }

sw_vers; uname -m
mkdir -p ~/moved
echo "# Moved" > ~/moved/CLAUDE.md
printf '\nexport CLAUDE_CONFIG_DIR="$HOME/moved"\n' | tee -a ~/.zshrc >> ~/.bash_profile
hdiutil attach -nobrowse -mountpoint /tmp/tackroom "$image" > /dev/null
ditto /tmp/tackroom/Tackroom.app "$app"
hdiutil detach /tmp/tackroom > /dev/null
codesign --verify --strict "$app"

# Like a double click. The open command would pass on the settings of this shell.
osascript -e "tell application \"Finder\" to open POSIX file \"$app\"" > /dev/null
wait_for "the window loads and finds a folder moved in the shell settings" \
  "sqlite3 -readonly '$data' 'SELECT path FROM revisions' 2>/dev/null | grep -q '/moved/CLAUDE.md'"
sleep 2; shot 1-first-start

codex="${CODEX_HOME:-$HOME/.codex}/AGENTS.md"
[ ! -e "$codex" ] || fail "this Mac already has Codex instructions"
ui rule "Always say please." || fail "the shortcut opens the small window and a rule can be saved there"
wait_for "a rule typed after the shortcut reaches both tools" \
  "grep -qs 'Always say please.' ~/moved/CLAUDE.md && grep -qs 'Always say please.' '$codex'"
sleep 2; shot 2-saved
ui undo || fail "Undo can be clicked"
wait_for "Undo takes it back" "! grep -qs 'Always say please.' ~/moved/CLAUDE.md && [ ! -e '$codex' ]"
sleep 1; shot 3-undone

open -n "$app"
sleep 4; shot 4-second-copy
[ "$(pgrep -x tackroom | wc -l)" -le 2 ] || fail "too many copies"
pkill osascript || true
sleep 2
[ "$(pgrep -x tackroom | wc -l)" -eq 1 ] || fail "the second copy leaves and the first stays"
! ls ~/Library/Logs/DiagnosticReports 2>/dev/null | grep -i tackroom || fail "a crash report was written"
echo "ok: a second copy does not crash"
