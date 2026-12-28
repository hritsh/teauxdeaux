#!/usr/bin/env bash

case "$SENDER" in
mouse.entered) sketchybar --set teauxdeaux popup.drawing=on; exit ;;
mouse.exited*) sketchybar --set teauxdeaux popup.drawing=off; exit ;;
esac
title=$("$HOME/.local/bin/tdx" running 2>/dev/null)
if [[ -n "$title" ]]; then
	sketchybar --set teauxdeaux drawing=on --set teauxdeaux.title label="$title"
else
	sketchybar --set teauxdeaux drawing=off popup.drawing=off
fi
