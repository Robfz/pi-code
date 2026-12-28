#!/bin/sh
# Builds Pi Code.app, replaces the one in /Applications with it, and opens it.
set -eu
cd "$(dirname "$0")/.."
built="${CARGO_TARGET_DIR:-target}/Pi Code.app"
installed="/Applications/Pi Code.app"

running() { pgrep -f "^$installed/Contents/MacOS/" > /dev/null; }

dev/bundle.sh

if running; then
  osascript -e "quit app \"$installed\""
  tries=0
  while running; do
    tries=$((tries + 1))
    if [ "$tries" -gt 50 ]; then
      echo "Pi Code is still running; quit it and try again." >&2
      exit 1
    fi
    sleep 0.2
  done
fi

rm -rf "$installed"
ditto "$built" "$installed"
open "$installed"
