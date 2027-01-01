# Where this stopped
1 Jan 2027. Version 3.8 is built, tested and in use. Branch `native`, not pushed.
**Next:** rows marked `partly` or `built` in `REQUESTS.md`. Most need a hand on the Mac: ⌥E, the fingerprint, the real ChatGPT export (then the mood graph on real words), pasting a picture on a canvas, the ⌃⌥N window over a full-screen app.

- The mood model is asked for words, never numbers: asked for 1 to 9 it gave the darkest passages a 9. Change `asks` in `helper/main.swift` only with a fresh test on made-up passages.
- A second window must never read `Tdx` while drawing (`app/src/compose.rs`): gpui then takes it for the main window, and closing it leaves the app deaf. bedroq is assigned to a desktop in the Dock, which drags every window there: `stay_here` moves the note back.
- Reels: `core/src/reels.rs`. The item is the record; the note or moodboard card is made from it on the Mac with the app, and remembered in `meta.reels` there. The reading part is in `homelab/air/goysleoop-dm`.
- The Space (`app/src/space.rs`): a card is a `space` placement (x, y, width, scale) and a `split` one (section + fraction across). The stage decides a task's section. On the board a free card in an afternoon, evening or night stores its height from that line (`rest_at`, `top_at`). Drawings (`draw.rs` in `app` and `core`) are `pref` rows named `draw:*`; the map and zoom bar are `hud.rs`; steps are ordered by `item.sub_ord`. A panel's size is `zoom.rs`: use its `px`, not gpui's, and `real` inside a canvas.
- A card's size is `item.size`, a height in points; `app/src/size.rs` fits what is in it. Floating cards use the placement's `w` and `h`.
- A new scrolling list needs `track_scroll(&self.track(key, selected))`, or the selection walks out of sight.
- `self.n` holds the tab in use; the others wait in `n.grid`. Change the grid only through `regrid` in `app/src/tabs.rs`.
- The Pro runs `/Applications/bedroq.app`, the Air runs the same `tdx`. Change the hub or sync: install both.
- Old app and data: `~/.config/teauxdeaux/native/backups/`. Testing with `TDX_DIR` set uses made-up data and never reaches the real blog.
