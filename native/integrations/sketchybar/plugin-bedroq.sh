#!/usr/bin/env bash

case "$SENDER" in
mouse.entered) sketchybar --set bedroq popup.drawing=on; exit ;;
mouse.exited*) sketchybar --set bedroq popup.drawing=off; exit ;;
esac
title=$("$HOME/.local/bin/tdx" running 2>/dev/null)
if [[ -n "$title" ]]; then
	sketchybar --set bedroq drawing=on --set bedroq.title label="$title"
else
	sketchybar --set bedroq drawing=off popup.drawing=off
fi
