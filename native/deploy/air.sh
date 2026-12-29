#!/bin/sh
# Put this build's `tdx` on the Air and restart the hub there. Run bundle.sh first.
set -eu
cd "$(dirname "$0")/.."
scp -q bedroq.app/Contents/MacOS/tdx air:.local/bin/tdx.new
ssh air 'mv ~/.local/bin/tdx.new ~/.local/bin/tdx && ln -sf tdx ~/.local/bin/bedroq && launchctl kickstart -k gui/$(id -u)/com.hritish.teauxdeaux-hub && sleep 2 && curl -s -o /dev/null -w "hub answers %{http_code} (401 is right)\n" 127.0.0.1:7879/health'
# Hermes' skill for the list and the notes.
ssh air 'cd ~/.hermes/skills/productivity && if [ -d teauxdeaux ]; then mv teauxdeaux bedroq; fi; mkdir -p bedroq'
scp -q deploy/hermes-skill/SKILL.md air:.hermes/skills/productivity/bedroq/SKILL.md
