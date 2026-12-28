#!/usr/bin/env bash

# A dot while a teauxdeaux timer runs; hover for the task, click to open it. Only a dot because
# a title here covers the usage meters. Event-driven: idle until `sketchybar --trigger teauxdeaux`.
sketchybar --add event teauxdeaux \
	--add item teauxdeaux right \
	--set teauxdeaux \
	drawing=off \
	updates=on \
	icon="●" \
	icon.color="$RED" \
	label.drawing=off \
	popup.align=right \
	script="$PLUGIN_DIR/teauxdeaux.sh" \
	click_script="$HOME/.local/bin/tdx go" \
	--subscribe teauxdeaux teauxdeaux mouse.entered mouse.exited mouse.exited.global \
	--add item teauxdeaux.title popup.teauxdeaux \
	--set teauxdeaux.title icon.drawing=off label.padding_left=10 label.padding_right=10
