#!/usr/bin/env bash

# The bedroq watch, only while its timer runs: hover for the task, click to open it. No title,
# because one here covers the usage meters. Idle until `sketchybar --trigger bedroq`.
read -r img width < <("$PLUGIN_DIR/app_icons.sh" "#${RED: -6}" bedroq)
sketchybar --add event bedroq \
	--add item bedroq right \
	--set bedroq \
	drawing=off \
	updates=on \
	icon.drawing=off \
	label.drawing=off \
	width=$((width + 8)) \
	background.drawing=on \
	background.color=0x00000000 \
	background.image="$img" \
	background.image.scale=0.5 \
	popup.align=right \
	script="$PLUGIN_DIR/bedroq.sh" \
	click_script="$HOME/.local/bin/tdx go" \
	--subscribe bedroq bedroq mouse.entered mouse.exited mouse.exited.global \
	--add item bedroq.title popup.bedroq \
	--set bedroq.title icon.drawing=off label.padding_left=10 label.padding_right=10
