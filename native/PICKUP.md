# Where this stopped

30 Dec 2026. Version 3.4 is built, tested and in use. Branch `native`, not pushed.

**Next**
Rows marked `partly` or `built` in `REQUESTS.md`. Most need a hand on the Mac: ⌥E, the fingerprint, the real ChatGPT export, pasting a picture on a canvas.

**Traps**
- A card's size is `item.size`, a height in points; `app/src/size.rs` fits what is in it. Floating cards use the placement's `w` and `h`.
- A new scrolling list needs `track_scroll(&self.track(key, selected))`, or the selection walks out of sight.
- `self.n` holds the tab in use; the others wait in `n.grid`. Change the grid only through `regrid` in `app/src/tabs.rs`.
- The Pro runs `/Applications/bedroq.app`, the Air runs the same `tdx`. Change the hub or sync: install both.
- Old app and data: `~/.config/teauxdeaux/native/backups/`.
- Testing with `TDX_DIR` set uses made-up data and never reaches the real blog.
