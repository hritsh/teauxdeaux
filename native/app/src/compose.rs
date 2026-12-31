//! Writing a note. The bar of buttons above every note being written, and the little window
//! ⌃⌥N opens in whatever space you are in: a panel that takes the keys without bringing the
//! app forward, so the app you were in stays the one in front. Pinned, it lies on top of
//! everything in every space; ⌘↵ files it as a note.

use crate::{app::{Tdx, View}, notes::styles, pix::pix, theme::*, pen::{self, Pen}, vim::Mode};
use gpui_kit::{component::{input::{Editor, EditorState, InputEvent, TextDecorationCollection}, tooltip::Tooltip}, prelude::FluentBuilder, *};
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, ops::Range, rc::Rc, time::{Duration, Instant}};
use tdx_core::{reader, safe::{self, Entry}, store::{data_dir, new_id}, vault::{self, Saved}};

// ---- formatting ----------------------------------------------------------------------------

/// Name, what the button says, what it does, and its key in the little window.
const BAR: [(&str, &str, &str, &str); 14] = [
    ("title", "Title", "Title", ""),
    ("heading", "Heading", "Heading", ""),
    ("body", "Body", "Plain text", ""),
    ("bold", "B", "Bold", "b"),
    ("italic", "I", "Italic", "i"),
    ("strike", "S", "Struck out", ""),
    ("mark", "A", "Highlight", ""),
    ("bullet", "•", "List", ""),
    ("number", "1.", "Numbered list", ""),
    ("check", "[ ]", "Checklist", ""),
    ("quote", "“", "Quote", ""),
    ("0", "", "All of it to the left", "⇧{"),
    ("1", "", "All of it centred", "⇧|"),
    ("2", "", "All of it to the right", "⇧}"),
];

/// What a line starts with, past its indent: `## `, `- [ ] `, `3. `, `> `.
fn lead(l: &str) -> &str {
    let hashes = l.bytes().take_while(|b| *b == b'#').count();
    let nums = l.bytes().take_while(u8::is_ascii_digit).count();
    let n = if (1..7).contains(&hashes) && l[hashes..].starts_with(' ') {
        hashes + 1
    } else if nums > 0 && (l[nums..].starts_with(". ") || l[nums..].starts_with(") ")) {
        nums + 2
    } else if ["- [ ] ", "- [x] ", "- [X] "].iter().any(|p| l.starts_with(p)) {
        6
    } else if ["- ", "* ", "+ ", "> "].iter().any(|p| l.starts_with(p)) {
        2
    } else {
        0
    };
    &l[..n]
}

/// What a button changes: the range, what goes there, and what is selected afterwards.
/// Pressing the same one again takes it off.
fn change(text: &str, sel: Range<usize>, what: &str) -> (Range<usize>, String, Range<usize>) {
    let mark = match what { "bold" => "**", "italic" => "*", "strike" => "~~", "mark" => "==", _ => "" };
    if !mark.is_empty() {
        // Markdown's marks do not reach over a line's end, so each line gets its own.
        if text[sel.clone()].trim().contains('\n') {
            let full: Vec<&str> = text[sel.clone()].split('\n').collect();
            let ranges = |l: &str| { let i = l.len() - l.trim_start().len(); i + lead(&l[i..]).len() };
            let on = |l: &str| { let t = l[ranges(l)..].trim(); t.len() > 2 * mark.len() && t.starts_with(mark) && t.ends_with(mark) };
            let off = full.iter().filter(|l| !l[ranges(l)..].trim().is_empty()).all(|l| on(l));
            let new: Vec<String> = full
                .iter()
                .map(|l| {
                    let i = ranges(l);
                    let (t, end) = (l[i..].trim(), &l[i..][l[i..].trim_end().len()..]);
                    match (t.is_empty(), off, on(l)) {
                        (true, ..) | (_, false, true) => l.to_string(),
                        (_, true, _) => format!("{}{}{end}", &l[..i], &t[mark.len()..t.len() - mark.len()]),
                        _ => format!("{}{mark}{t}{mark}{end}", &l[..i]),
                    }
                })
                .collect();
            let new = new.join("\n");
            let at = sel.start..sel.start + new.len();
            return (sel, new, at);
        }
        // `** bold**` is not bold, so the spaces at the ends stay outside.
        let s = &text[sel.clone()];
        let from = sel.start + (s.len() - s.trim_start().len());
        let r = if s.trim().is_empty() { sel.start..sel.start } else { from..from + s.trim().len() };
        let (s, n) = (&text[r.clone()], mark.len());
        // One star inside two is bold, not italic.
        let bare = |a: &str, b: &str| mark != "*" || (!a.ends_with("**") || a.ends_with("***")) && (!b.starts_with("**") || b.starts_with("***"));
        if text[..r.start].ends_with(mark) && text[r.end..].starts_with(mark) && bare(&text[..r.start], &text[r.end..]) {
            return (r.start - n..r.end + n, s.into(), r.start - n..r.end - n);
        }
        // Pressed again at the end of what it began, it steps out, as in any editor.
        let line = &text[text[..r.start].rfind('\n').map_or(0, |i| i + 1)..r.start];
        if s.is_empty() && text[r.end..].starts_with(mark) && bare("", &text[r.end..]) && line.matches(mark).count() % 2 == 1 {
            return (r.clone(), String::new(), r.end + n..r.end + n);
        }
        if s.len() > 2 * n && s.starts_with(mark) && s.ends_with(mark) && (mark != "*" || !s.starts_with("**") || s.starts_with("***")) {
            return (r.clone(), s[n..s.len() - n].into(), r.start..r.end - 2 * n);
        }
        return (r.clone(), format!("{mark}{s}{mark}"), r.start + n..r.end + n);
    }
    let a = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection that ends at the start of a line does not include that line.
    let end = if sel.end > sel.start && text[..sel.end].ends_with('\n') { sel.end - 1 } else { sel.end };
    let b = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let lines: Vec<&str> = text[a..b].split('\n').collect();
    let split = |l: &str| { let i = l.len() - l.trim_start().len(); let p = lead(&l[i..]).len(); (i, i + p) };
    let has = |l: &str| {
        let (i, p) = split(l);
        let p = &l[i..p];
        match what {
            "title" => p == "# ",
            "heading" => p == "## ",
            "bullet" => ["- ", "* ", "+ "].contains(&p),
            "number" => p.starts_with(|c: char| c.is_ascii_digit()),
            "check" => p.len() == 6 && p.starts_with("- ["),
            "quote" => p == "> ",
            _ => false,
        }
    };
    let many = lines.len() > 1;
    let off = lines.iter().filter(|l| !many || !l.trim().is_empty()).all(|l| has(l));
    let mut n = 0;
    let new: Vec<String> = lines
        .iter()
        .map(|l| {
            if many && l.trim().is_empty() {
                return l.to_string();
            }
            n += 1;
            let (i, p) = split(l);
            let put = match what { _ if off => String::new(), "title" => "# ".into(), "heading" => "## ".into(), "bullet" => "- ".into(), "number" => format!("{n}. "), "check" => "- [ ] ".into(), "quote" => "> ".into(), _ => String::new() };
            // A heading is only one at the very start of its line.
            let indent = if what == "title" || what == "heading" { "" } else { &l[..i] };
            format!("{indent}{put}{}", &l[p..])
        })
        .collect();
    let new = new.join("\n");
    // The cursor stays by the letter it was at.
    let at = if many { a..a + new.len() } else { let c = (a + new.len()).saturating_sub(b - sel.end.min(b)).max(a); c..c };
    (a..b, new, at)
}

fn apply(ed: &Entity<EditorState>, sel: Range<usize>, what: &str, window: &mut Window, cx: &mut App) {
    ed.update(cx, |e, cx| {
        let text = e.value().to_string();
        let (r, new, at) = change(&text, sel, what);
        e.replace_ranges([(r, new.as_str())], window, cx);
        e.set_selected_range(at, cx);
        e.focus(window, cx);
    });
}

/// The buttons. `press` gets the name of the one pressed.
pub fn bar(k: Ink, keys: bool, press: impl Fn(&'static str, &mut Window, &mut App) + Clone + 'static) -> Div {
    let group = |r: Range<usize>| {
        div().flex().flex_none().border_1().border_color(k.ink).children(BAR[r].iter().enumerate().map(|(i, (id, label, tip, key))| {
            let press = press.clone();
            let tip = if !key.is_empty() && (keys || key.starts_with('⇧')) { format!("{tip}  ⌘{}", key.to_uppercase()) } else { tip.to_string() };
            div()
                .id(*id)
                .h(px(22.))
                .min_w(px(24.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .bg(k.sheet)
                .when(i > 0, |d| d.border_l_1().border_color(k.ink))
                .cursor_pointer()
                .hover(|d| d.bg(k.hover))
                .active(|d| d.bg(k.ink).text_color(k.sheet))
                .child(match *id {
                    "bold" => div().font_weight(FontWeight::BOLD).child(*label),
                    "italic" => div().italic().child(*label),
                    "strike" => div().line_through().child(*label),
                    "mark" => div().px(px(4.)).bg(k.today).text_color(black()).child(*label),
                    // Four lines of text, long and short.
                    "0" | "1" | "2" => div().w(px(13.)).flex().flex_col().gap(px(2.)).when(*id == "1", |d| d.items_center()).when(*id == "2", |d| d.items_end()).children([13., 8., 13., 6.].map(|w| div().w(px(w)).h(px(1.)).bg(k.ink))),
                    _ => chicago(*label),
                })
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                // On the way down, so the words that are selected stay selected.
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    cx.stop_propagation();
                    w.prevent_default();
                    press(id, w, cx)
                })
        }))
    };
    let row = div().px_2().py(px(5.)).flex().flex_wrap().gap_2().items_center().text_size(px(13.)).child(group(0..3)).child(group(3..7)).child(group(7..11)).child(group(11..14));
    div().flex_none().flex().flex_col().bg(k.head).border_b_1().border_color(k.ink).child(row)
}

/// TextEdit's ruler: an inch is 72 points, counted from where the words begin.
pub fn ruler(k: Ink, left: f32) -> Div {
    const INCH: f32 = 72.;
    let ticks = canvas(|_, _, _| {}, move |b, _, w, _| {
        let n = (f32::from(b.size.width) / (INCH / 8.)) as usize;
        for i in 0..=n {
            let h = match i % 8 { 0 => 14., 4 => 7., _ => 4. };
            let at = b.origin + point(px(i as f32 * INCH / 8.), b.size.height - px(h));
            w.paint_quad(fill(Bounds { origin: at, size: size(px(1.), px(h)) }, k.ink));
        }
    });
    div()
        .h(px(15.))
        .w_full()
        .flex_none()
        .pl(px(left))
        .bg(k.sheet)
        .border_b_1()
        .border_color(k.ink)
        .child(div().relative().size_full().overflow_hidden().child(ticks.absolute().size_full()).children((0..40).map(|i| div().absolute().top_0().left(px(i as f32 * INCH + 3.)).text_size(px(9.)).line_height(px(9.)).child(i.to_string()))))
}

impl Tdx {
    /// A button above the note in front.
    pub fn format(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(a) = what.parse() {
            return self.align(a, cx);
        }
        let Some((ed, sel)) = self.format_at(cx) else { return };
        apply(&ed, sel, what, window, cx);
        cx.notify();
    }

    // ---- the little window ---------------------------------------------------------------------

    /// ⌃⌥N. Shows it here, or puts it away if it is what you are typing in.
    pub fn sticky(&mut self, cx: &mut Context<Self>) {
        self.stickies.retain(|s| s.2.upgrade().is_some_and(|s| !s.read(cx).gone) && s.1.update(cx, |_, _, _| ()).is_ok());
        let loose = self.stickies.iter().find(|s| s.2.upgrade().is_some_and(|s| !s.read(cx).d.pin)).cloned();
        if let Some((_, w, s)) = loose {
            // Opened anew rather than raised, because a window belongs to the space it was in.
            let busy = w.update(cx, |_, w, cx| {
                let busy = w.is_window_active();
                s.update(cx, |s, cx| s.shut(w, cx)).ok();
                busy
            });
            if busy.unwrap_or(true) {
                return;
            }
        }
        // What was put away unfinished comes back; otherwise a clean one.
        let d = drafts().into_iter().find(|d| !d.pin && !self.stickies.iter().any(|s| s.0 == d.id && s.2.upgrade().is_some_and(|x| !x.read(cx).gone))).unwrap_or_else(|| Draft { id: new_id(), size: [500., 340.], alpha: 1., ..Default::default() });
        self.open_sticky(d, true, cx);
    }

    /// The pinned ones come back with the app.
    pub fn old_stickies(&mut self, cx: &mut Context<Self>) {
        for d in drafts().into_iter().filter(|d| d.pin) {
            self.open_sticky(d, false, cx);
        }
    }

    pub fn open_sticky(&mut self, d: Draft, focus: bool, cx: &mut Context<Self>) {
        wake();
        let (me, shredded, vim) = (cx.weak_entity(), self.shredded.clone(), self.lay.vim);
        let id = d.id.clone();
        let [w, h] = d.size.map(|x| px(x.clamp(220., 1600.)));
        // On the screen the pointer is on, unless it has a place already.
        let at = d.at.map(|[x, y]| Bounds { origin: point(px(x), px(y)), size: size(w, h) }).filter(|b| cx.displays().iter().any(|s| s.bounds().contains(&b.center())));
        let step = self.stickies.len() as f32 * 26.;
        let o = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(at.unwrap_or_else(|| {
                let mut b = Bounds::centered(None, size(w, h), cx);
                b.origin += point(px(step), px(step));
                b
            }))),
            titlebar: Some(TitlebarOptions { title: Some("Note".into()), appears_transparent: true, traffic_light_position: None }),
            window_min_size: Some(size(px(220.), px(120.))),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::PopUp,
            app_owns_titlebar_drag: true,
            is_minimizable: false,
            focus,
            ..Default::default()
        };
        let t = gpui_kit::open_window(o, cx, move |window, cx| cx.new(|cx| Sticky::new(d, me, shredded, vim, window, cx)));
        cx.spawn(async move |me, cx| {
            let Ok((w, s)) = t.await else { return };
            me.update(cx, |t, _| {
                t.stickies.retain(|x| x.0 != id);
                t.stickies.push((id, w, s.downgrade()))
            })
            .ok();
        })
        .detach();
    }

    /// Into the Vault, locked or not. Once it is in, only the Vault can read it.
    fn archive(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let e = Entry { title: reader::title_of(text), body: text.trim_end().into(), day: self.today.clone(), from: "me".into(), ..Entry::new("note") };
        safe::drop_in(&mut self.store, &e).map_err(|e| { let e = e.to_string(); e[..1].to_uppercase() + &e[1..] })?;
        // Straight in if it happens to be open.
        self.vault_synced(cx);
        self.sync();
        Ok(())
    }

    /// Text as a note of its own, named by its first line.
    fn file_note(&mut self, text: &str, cx: &mut Context<Self>) -> Result<String, String> {
        let v = self.vault.clone().ok_or("No Obsidian vault here to put it in")?;
        let p = v.fresh("", &reader::title_of(text), "md");
        match v.write(&p, &format!("{}\n", text.trim_end()), None) {
            Ok(Saved::Ok(_)) => {
                self.added(&p);
                self.look(cx);
                self.say(format!("New note: {}", vault::stem(&p)), cx);
                Ok(p)
            }
            Ok(_) => Err("A note with that name turned up just now. Try again.".into()),
            Err(e) => Err(e.to_string()),
        }
    }
}

// ---- drafts ------------------------------------------------------------------------------------

/// A little window's text and place, kept on this Mac until it is filed.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub id: String,
    pub text: String,
    pub pin: bool,
    pub alpha: f32,
    /// 1 is centred, 2 on the right.
    pub side: u8,
    pub at: Option<[f32; 2]>,
    pub size: [f32; 2],
}

fn drafts() -> Vec<Draft> {
    std::fs::read(data_dir().join("stickies.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Put one draft back in the file, or with None take it out.
fn keep(id: &str, d: Option<&Draft>) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let mut v = drafts();
    v.retain(|x| x.id != id);
    v.extend(d.cloned());
    let (p, tmp) = (data_dir().join("stickies.json"), data_dir().join("stickies.new"));
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.write_all(&serde_json::to_vec(&v)?)?;
    std::fs::rename(tmp, p)
}

// ---- what gpui has no word for --------------------------------------------------------------------

/// The NSWindow itself.
fn native(window: &Window) -> Option<*mut objc2::runtime::AnyObject> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    // SAFETY: the view is alive as long as `window` is, and this is the main thread.
    let w: *mut objc2::runtime::AnyObject = unsafe { objc2::msg_send![h.ns_view.as_ptr().cast::<objc2::runtime::AnyObject>(), window] };
    (!w.is_null()).then_some(w)
}

/// Normal: in this space, among the other windows. Pinned: on top, in every space, over
/// full-screen apps too. Either way it stays when the app itself is hidden with ⌥E.
fn place(window: &Window, pin: bool) {
    use objc2::{msg_send, runtime::AnyObject};
    wake();
    let Some(w) = native(window) else { return };
    // SAFETY: `native` gives a live window, and this is the main thread.
    unsafe {
        let _: () = msg_send![w, setLevel: if pin { 3isize } else { 0 }];
        // CanJoinAllSpaces is 1, FullScreenAuxiliary 256.
        let _: () = msg_send![w, setCollectionBehavior: if pin { 257usize } else { 256 }];
        let _: () = msg_send![w, setCanHide: false];
        let _: () = msg_send![w, setHidesOnDeactivate: false];
        for n in 0..3usize {
            let b: *mut AnyObject = msg_send![w, standardWindowButton: n];
            if !b.is_null() {
                let _: () = msg_send![b, setHidden: true];
            }
        }
        let _: () = msg_send![w, orderFrontRegardless];
        if !pin && !stay_here(w) {
            // In every space is better than in the wrong one.
            let _: () = msg_send![w, setCollectionBehavior: 257usize];
        }
    }
}

/// Put a window in the space on screen. An app assigned to a desktop in the Dock has all its
/// windows sent there, and AppKit has no way around it; the window server does. False if the
/// window is not in that space afterwards.
///
/// # Safety
/// `w` is a live NSWindow, on the main thread.
unsafe fn stay_here(w: *mut objc2::runtime::AnyObject) -> bool {
    use objc2::{class, msg_send, runtime::{AnyObject, Bool}};
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlsym(from: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    // SAFETY: looked up by name, so a macOS without them only means false. -2 is RTLD_DEFAULT.
    unsafe {
        let find = |n: &std::ffi::CStr| Some(dlsym(-2isize as *mut c_void, n.as_ptr())).filter(|p| !p.is_null());
        let (Some(cid), Some(now), Some(put), Some(which)) = (find(c"CGSMainConnectionID"), find(c"CGSGetActiveSpace"), find(c"CGSMoveWindowsToManagedSpace"), find(c"CGSCopySpacesForWindows")) else { return false };
        let cid = std::mem::transmute::<*mut c_void, extern "C" fn() -> c_int>(cid)();
        let space = std::mem::transmute::<*mut c_void, extern "C" fn(c_int) -> u64>(now)(cid);
        let id: isize = msg_send![w, windowNumber];
        let id: *mut AnyObject = msg_send![class!(NSNumber), numberWithInteger: id];
        let ids: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: id];
        std::mem::transmute::<*mut c_void, extern "C" fn(c_int, *mut AnyObject, u64)>(put)(cid, ids, space);
        let got = std::mem::transmute::<*mut c_void, extern "C" fn(c_int, c_int, *mut AnyObject) -> *mut AnyObject>(which)(cid, 7, ids);
        if got.is_null() {
            return false;
        }
        let space: *mut AnyObject = msg_send![class!(NSNumber), numberWithUnsignedLongLong: space];
        let there: Bool = msg_send![got, containsObject: space];
        let _: () = msg_send![got, release];
        there.as_bool()
    }
}

thread_local! {
    /// Windows put aside by `wake`, to come back when bedroq itself is brought forward.
    static ASIDE: RefCell<Vec<*mut objc2::runtime::AnyObject>> = const { RefCell::new(vec![]) };
}

/// While bedroq is hidden with ⌥E, macOS shows no new window of it. So stop being hidden, but
/// with the main window put aside, and without coming to the front.
fn wake() {
    use objc2::{class, msg_send, runtime::{AnyObject, Bool}};
    // SAFETY: ordinary AppKit calls on the main thread; the windows put aside are never closed.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let hidden: Bool = msg_send![app, isHidden];
        if !hidden.as_bool() {
            return;
        }
        let all: *mut AnyObject = msg_send![app, windows];
        let n: usize = msg_send![all, count];
        for i in 0..n {
            let w: *mut AnyObject = msg_send![all, objectAtIndex: i];
            let (main, can): (Bool, Bool) = (msg_send![w, canBecomeMainWindow], msg_send![w, canHide]);
            if main.as_bool() && can.as_bool() {
                let _: () = msg_send![w, orderOut: std::ptr::null_mut::<AnyObject>()];
                ASIDE.with_borrow_mut(|a| if !a.contains(&w) { a.push(w) });
            }
        }
        let _: () = msg_send![app, unhideWithoutActivation];
    }
}

/// Bring back what `wake` put aside, whenever bedroq becomes the app in front. Once is enough.
pub fn watch_front() {
    use objc2::{class, msg_send, runtime::AnyObject};
    let name = c"NSApplicationDidBecomeActiveNotification";
    let back = block2::RcBlock::new(|_: *mut AnyObject| {
        for w in ASIDE.take() {
            // SAFETY: as in `wake`.
            unsafe {
                let _: () = msg_send![w, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
            }
        }
    });
    // SAFETY: the block is copied by the notification center and runs on the main thread.
    unsafe {
        let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: name.as_ptr()];
        let nc: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let nil = std::ptr::null_mut::<AnyObject>();
        let _: *mut AnyObject = msg_send![nc, addObserverForName: name, object: nil, queue: nil, usingBlock: &*back];
    }
}

/// Stop being the window that is typed in, but stay in sight.
fn let_go(window: &Window) {
    use objc2::{msg_send, runtime::AnyObject};
    wake();
    let Some(w) = native(window) else { return };
    // SAFETY: as in `place`.
    unsafe {
        let _: () = msg_send![w, setIgnoresMouseEvents: true];
        // Or it would play out in another space.
        let _: () = msg_send![w, setCollectionBehavior: 257usize];
        let _: () = msg_send![w, orderOut: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![w, orderFrontRegardless];
    }
}

// ---- the way out --------------------------------------------------------------------------------

/// The show is written in these steps and played `QUICK` times as fast: a fifth of a second in
/// all. The words are already where they belong.
const SHOW: f32 = 760.;
const QUICK: f32 = 3.8;

/// From 0 to 1 between two moments.
fn part(ms: f32, from: f32, to: f32) -> f32 {
    ((ms - from) / (to - from)).clamp(0., 1.)
}

/// The watch's way of moving: hold, jump, overshoot, settle. 0 to 1, a little past, and back.
fn spring(ms: f32, from: f32) -> f32 {
    if ms <= from { 0. } else { (1. - crate::motion::moook(ms - from, 100.).unwrap_or(0.) / 100.).min(1.04) }
}

/// Everything is flat blocks. The page folds down to a card in the middle and flies off to the
/// notes, drops into a strongbox, or goes through the shredder.
fn show(how: Exit, ms: f32, size: Size<Pixels>, k: Ink) -> Div {
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let (cx, cy) = (w / 2., h / 2.);
    let at = |x: f32, y: f32, w: f32, h: f32| div().absolute().left(px(x.round())).top(px(y.round())).w(px(w.max(0.).round())).h(px(h.max(0.).round()));
    // The page: paper, its yellow strip, and lines for words.
    let page = |x: f32, y: f32, w: f32, h: f32| {
        let bar = (h * 0.16).min(28.);
        at(x, y, w, h).overflow_hidden().bg(k.sheet).border_2().border_color(black()).child(div().h(px(bar)).w_full().bg(k.today)).children([0.86, 0.6, 0.74, 0.4].iter().enumerate().map(|(i, f)| div().absolute().left(px(w * 0.08)).top(px(bar + (h - bar) * (0.16 + 0.2 * i as f32))).w(px(w * 0.84 * f)).h(px((h * 0.045).clamp(2., 6.))).bg(k.soft)))
    };
    let stage = div().relative().size_full().overflow_hidden();
    let small = 64f32.min(w * 0.4).min(h * 0.4);
    match how {
        Exit::Notes => {
            let t = spring(ms, 0.);
            let mix = |a: f32, b: f32| a + (b - a) * t;
            // A step back, then gone.
            let go = part(ms, 420., 700.);
            let dx = if go < 0.3 { -14. * (go / 0.3) } else { -14. + (w / 2. + small + 14.) * ((go - 0.3) / 0.7).powi(2) };
            let (pw, ph) = (mix(w, small * 0.84), mix(h, small));
            let x = cx - pw / 2. + dx;
            let speed = if go > 0.3 { 1. } else { 0. };
            stage
                .children([-0.3, 0.05, 0.36].iter().enumerate().map(|(i, f)| {
                    let long = (dx.max(0.) * (0.7 - 0.15 * i as f32)) * speed;
                    at(x - long - 6., cy + small * f, long, 4.).bg(k.go)
                }))
                .child(page(x, cy - ph / 2., pw, ph))
                .when(ms > 230., |d| {
                    let s = small * 0.5 * spring(ms, 230.);
                    d.child(at(x + pw - s * 0.7, cy + ph / 2. - s * 0.7, s, s).bg(k.go).border_2().border_color(black()).flex().items_center().justify_center().child(pix("check", 16.)))
                })
        }
        Exit::Vault => {
            let t = spring(ms, 0.);
            let mix = |a: f32, b: f32| a + (b - a) * t;
            let (bw, bh) = (small * 1.5, small);
            let floor = (cy + small * 0.95).min(h - 6.);
            // The box comes up from below, takes the page, squashes, and sinks again.
            let up = spring(ms, 90.);
            let hit = part(ms, 440., 560.);
            let squash = if hit > 0. && hit < 1. { (hit * std::f32::consts::PI).sin() * 8. } else { 0. };
            let sink = part(ms, 610., SHOW).powi(2) * (h - floor + bh + 20.);
            let top = floor - bh * up + (1. - up) * (h - floor) + squash + sink;
            let fall = part(ms, 280., 440.).powi(2);
            let (pw, ph) = (mix(w, small * 0.84), mix(h, small));
            let rest = cy - small * 0.75;
            let y = mix(0., rest - ph / 2.) + fall * (top + 6. - (rest - ph / 2.));
            let open = ms < 440.;
            stage
                // The page goes in behind the front of the box.
                .when(ms < 450., |d| d.child(page(cx - pw / 2., y, pw, ph)))
                .child(at(cx - bw / 2., top, bw, bh + 4.).bg(k.solid("purple").0).border_2().border_color(black()).flex().items_center().justify_center().child(pix("lock", 32.)))
                .child(if open {
                    // The lid stands to one side until it is in.
                    at(cx + bw / 2. - 4., top - small * 0.5, 10., small * 0.55).bg(k.solid("purple").0).border_2().border_color(black())
                } else {
                    at(cx - bw / 2. - 4., top - 10. + squash * 0.3, bw + 8., 12.).bg(k.solid("purple").0).border_2().border_color(black())
                })
        }
        Exit::Shred => {
            // Through a slot across the middle, out below in strips.
            let slot = cy;
            let t = part(ms, 60., 560.);
            // It starts as the window itself and is squeezed to the slot's width.
            let fit = part(ms, 0., 60.);
            let (pw, ph) = (w * (1. - 0.2 * fit), h * (1. - 0.3 * fit));
            let down = t * t * (3. - 2. * t) * h;
            let n = 9;
            let sw = w * 0.8 / n as f32;
            let rattle = if t > 0. && t < 1. { ((ms / 28.) as i32 % 2) as f32 * 2. - 1. } else { 0. };
            let away = part(ms, 580., SHOW).powi(2);
            stage
                .child(div().absolute().left_0().top_0().w_full().h(px(slot)).overflow_hidden().child(page((w - pw) / 2., down - slot * 0.35 * fit, pw, ph)))
                .children((0..n).map(|i| {
                    // No two strips fall alike.
                    let j = ((i * 5) % n) as f32 / n as f32;
                    let long = (down - 20.).clamp(0., h * 0.34) * (0.7 + 0.3 * j);
                    let drop = part(ms, 380. + 120. * j, SHOW).powi(2) * h * 0.7;
                    let sway = ((ms / 60.) + i as f32).sin() * 2.;
                    at(w * 0.1 + i as f32 * sw + sway, slot + 8. + drop, sw - 3., long).bg(if i % 3 == 1 { k.today } else { k.sheet }).border_1().border_color(black())
                }))
                .child(at(w * 0.06 + rattle, slot - 8. + away * h * 0.6, w * 0.88, 18.).bg(k.solid("red").0).border_2().border_color(black()).child(div().absolute().left(px(8.)).right(px(8.)).top(px(5.)).h(px(4.)).bg(black())))
        }
    }
}

// ---- the window --------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Exit {
    Notes,
    Vault,
    Shred,
}

pub struct Sticky {
    pub d: Draft,
    ed: Entity<EditorState>,
    marks: TextDecorationCollection,
    /// Never read while drawing: gpui would take this window for the main one's.
    main: WeakEntity<Tdx>,
    /// The last one deleted, in memory only.
    shredded: Rc<RefCell<Option<String>>>,
    /// Vim's state, if vim keys are on.
    pen: Option<Pen>,
    /// Where the see-through slider is.
    track: Rc<Cell<Bounds<Pixels>>>,
    sliding: bool,
    dirty: bool,
    pub gone: bool,
    note: String,
    /// On its way out: how, and since when.
    exit: Option<(Exit, Instant)>,
    _keys: Subscription,
}

impl Sticky {
    fn new(d: Draft, main: WeakEntity<Tdx>, shredded: Rc<RefCell<Option<String>>>, vim: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ed = cx.new(|cx| EditorState::new(window, cx).soft_wrap(true).line_number(false).folding(false).placeholder("Write").default_value(d.text.clone()));
        cx.subscribe_in(&ed, window, |t: &mut Self, _, e: &InputEvent, w, cx| if let InputEvent::Change = e { t.changed(w, cx) }).detach();
        let k = Self::ink(cx);
        let marks = ed.update(cx, |e, cx| {
            e.set_selected_range(d.text.len()..d.text.len(), cx);
            e.create_decorations_collection(styles(&d.text, k), cx)
        });
        ed.update(cx, |e, cx| e.focus(window, cx));
        let (me, mine) = (cx.weak_entity(), window.window_handle());
        // Before the editor sees them: ⌘↵ is a new line to it.
        let keys = cx.intercept_keystrokes(move |e, w, cx| {
            if w.window_handle() == mine && me.update(cx, |t, cx| t.key(&e.keystroke, w, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        cx.observe_window_bounds(window, |t, w, cx| {
            if let WindowBounds::Windowed(b) = w.window_bounds() {
                t.d.at = Some([b.origin.x.into(), b.origin.y.into()]);
                t.d.size = [b.size.width.into(), b.size.height.into()];
                t.soon(cx);
            }
        })
        .detach();
        cx.observe_window_appearance(window, |t, w, cx| t.changed(w, cx)).detach();
        // Once it is on screen, or it would be put back where gpui wants it.
        let pin = d.pin;
        window.defer(cx, move |w, _| place(w, pin));
        Self { d, ed, marks, main, shredded, pen: vim.then(Pen::default), track: Rc::default(), sliding: false, dirty: false, gone: false, note: String::new(), exit: None, _keys: keys }
    }

    fn ink(cx: &App) -> Ink {
        Ink::of(cx).accent(0x00735c, 0x2cc9a4, 0xffffff)
    }

    fn changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.d.text = self.ed.read(cx).value().to_string();
        self.marks.set(styles(&self.d.text, Self::ink(cx)), cx);
        self.note.clear();
        self.soon(cx);
        cx.notify();
    }

    /// Written down half a second after the last change.
    fn soon(&mut self, cx: &mut Context<Self>) {
        if self.dirty || self.gone {
            return;
        }
        self.dirty = true;
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            t.update(cx, |t, _| t.write()).ok();
        })
        .detach();
    }

    fn write(&mut self) {
        self.dirty = false;
        if self.gone {
            return;
        }
        let d = (!self.d.text.trim().is_empty()).then_some(&self.d);
        if let Err(e) = keep(&self.d.id, d) {
            self.note = format!("Not saved: {e}");
        }
    }

    fn shut(&mut self, window: &mut Window, _: &mut Context<Self>) {
        // Closing takes the pin off, or it would be back at the next start.
        self.d.pin = false;
        self.write();
        self.gone = true;
        window.remove_window();
    }

    /// To the notes, the Vault, or nowhere. It is safely there before anything moves.
    fn leave(&mut self, how: Exit, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.ed.read(cx).value().to_string();
        if text.trim().is_empty() {
            return self.shut(window, cx);
        }
        let side = self.d.side;
        let done = self.main.update(cx, |t, cx| {
            let r = match how {
                Exit::Notes => t.file_note(&text, cx).map(|p| {
                    if side != 0 {
                        t.lay.aligned.insert(p, side);
                        t.lay.save();
                    }
                }),
                Exit::Vault => t.archive(&text, cx),
                Exit::Shred => {
                    *t.shredded.borrow_mut() = Some(text.clone());
                    Ok(())
                }
            };
            if r.is_ok() {
                t.tap(crate::motion::Tap::Land);
            }
            r
        });
        match done.unwrap_or(Err("bedroq is not ready yet".into())) {
            Ok(()) => {
                keep(&self.d.id, None).ok();
                self.gone = true;
                if cx.reduce_motion() {
                    return window.remove_window();
                }
                self.exit = Some((how, Instant::now()));
                // The keys go back to the app you were in now, not when the show is over.
                let_go(window);
                cx.notify();
            }
            // It stays, with every word.
            Err(e) => {
                self.note = e;
                cx.notify();
            }
        }
    }

    /// A button. In vim's normal mode the letter under the cursor is not a selection.
    fn apply(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut sel = self.ed.read(cx).selected_range();
        if let Some(p) = &mut self.pen {
            if p.vim.mode == Mode::Normal && p.normal(self.ed.entity_id()) {
                sel = sel.start..sel.start;
            }
            p.vim.mode = Mode::Insert;
        }
        apply(&self.ed, sel, what, window, cx);
    }

    fn pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.d.pin = !self.d.pin;
        place(window, self.d.pin);
        self.write();
        cx.notify();
    }

    fn fade(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let b = self.track.get();
        if b.size.width > px(0.) {
            self.d.alpha = ((x - b.origin.x) / b.size.width).clamp(0.1, 1.);
            self.soon(cx);
            cx.notify();
        }
    }

    fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.exit.is_some() {
            return true;
        }
        let m = &k.modifiers;
        if m.platform && m.shift && !m.control && !m.alt && ["enter", "backspace"].contains(&k.key.as_str()) {
            self.leave(if k.key == "enter" { Exit::Vault } else { Exit::Shred }, window, cx);
            return true;
        }
        if let Some(a) = pen::align_key(k) {
            self.d.side = a;
            self.soon(cx);
            cx.notify();
            return true;
        }
        // Vim first: Escape leaves insert mode, and only then the window.
        if let Some(p) = &mut self.pen {
            if p.key(&self.ed, k, window, cx) {
                cx.notify();
                return true;
            }
        } else if k.key == "enter" && !m.modified() {
            return pen::enter(&self.ed, window, cx);
        }
        if k.key == "escape" && !m.modified() {
            // A pinned one is meant to stay; Esc only gives the keys back.
            if !self.d.pin {
                self.shut(window, cx);
            }
            return !self.d.pin;
        }
        if !m.platform || m.control || m.alt || m.shift {
            return false;
        }
        match k.key.as_str() {
            "enter" => self.leave(Exit::Notes, window, cx),
            "z" if self.d.text.is_empty() => {
                let Some(t) = self.shredded.take() else { return false };
                self.ed.update(cx, |e, cx| {
                    e.replace_ranges([(0..0, t.as_str())], window, cx);
                    e.set_selected_range(t.len()..t.len(), cx);
                });
            }
            "w" => self.shut(window, cx),
            "p" => self.pin(window, cx),
            "n" => {
                let d = Draft { id: new_id(), size: self.d.size, at: self.d.at.map(|[x, y]| [x + 26., y + 26.]), alpha: 1., ..Default::default() };
                self.main.update(cx, |t, cx| t.open_sticky(d, true, cx)).ok();
            }
            key => {
                let Some(b) = BAR.iter().find(|b| b.3 == key) else { return false };
                self.apply(b.0, window, cx);
            }
        }
        true
    }
}

impl Render for Sticky {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Self::ink(cx);
        if let Some((how, since)) = self.exit {
            // BEDROQ_SLOW=10 shows it ten times slower, in debug builds.
            let slow = if cfg!(debug_assertions) { std::env::var("BEDROQ_SLOW").ok().and_then(|s| s.parse().ok()).unwrap_or(1.) } else { 1. };
            let ms = crate::motion::ms(since) * QUICK / slow;
            if ms >= SHOW {
                window.remove_window();
                return div();
            }
            window.request_animation_frame();
            return show(how, ms, window.viewport_size(), k);
        }
        let (pin, alpha) = (self.d.pin, self.d.alpha);
        let side = pen::side(self.d.side);
        let normal = self.pen.as_ref().is_some_and(|p| p.normal(self.ed.entity_id()));
        self.ed.update(cx, |e, _| e.no_caret = normal);
        let caret = normal.then(|| pen::caret(&self.ed, k.go, false));
        let title = self.d.text.lines().find(|l| !l.trim().is_empty()).map_or("New note".into(), |l| l.trim_start_matches(['#', ' ', '-', '>', '*', '=', '~']).trim_end_matches(['*', '=', '~']).chars().take(60).collect::<String>());
        // The strip across the top is ruled, and whatever lies on it has paper of its own.
        let faint = alpha.max(0.35);
        let on = move || div().relative().h(px(16.)).flex().flex_none().items_center().bg(k.sheet);
        let b = |id: &'static str, tip: &'static str| on().id(id).px(px(4.)).cursor_pointer().tooltip(move |w, cx| Tooltip::new(tip).build(w, cx)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let square = || div().size(px(12.)).border_1().border_color(k.ink).flex().items_center().justify_center();
        let track = self.track.clone();
        let slider = on()
            .id("fade")
            .px(px(4.))
            .cursor_pointer()
            .tooltip(|w, cx| Tooltip::new("How see-through it is").build(w, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                t.sliding = true;
                t.fade(e.position.x, cx)
            }))
            .child(
                div()
                    .relative()
                    .w(px(52.))
                    .h(px(12.))
                    .child(div().absolute().top(px(5.)).w_full().h(px(2.)).bg(k.ink))
                    .child(div().absolute().left(px((alpha * 52. - 6.).clamp(0., 46.))).w(px(6.)).h_full().bg(k.sheet).border_1().border_color(k.ink))
                    .child(canvas(move |b, _, _| track.set(b), |_, _, _, _| {}).absolute().size_full()),
            );
        let head = div()
            .relative()
            .h(px(24.))
            .flex_none()
            .px(px(6.))
            .flex()
            .gap_1()
            .items_center()
            .bg(k.sheet.opacity(faint))
            .border_b_1()
            .border_color(k.ink)
            .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
            .children((0..6).map(|i| div().absolute().left(px(2.)).right(px(2.)).top(px(4. + 3. * i as f32)).h(px(1.)).bg(k.ink)))
            .child(b("shut", "Put away  esc").child(square().hover(|d| d.bg(k.ink))).on_click(cx.listener(|t, _, w, cx| t.shut(w, cx))))
            .child(div().flex_1().min_w_0().flex().justify_center().child(on().flex_shrink(1.).min_w_0().px_2().child(chicago(title).truncate())))
            .child(slider)
            .child(b("pin", if pin { "Unpin  ⌘P" } else { "Keep on top  ⌘P" }).when(pin, |d| d.bg(k.today)).child(pix("pin", 16.)).on_click(cx.listener(|t, _, w, cx| t.pin(w, cx))));
        let me = cx.weak_entity();
        let bar = (!pin).then(|| {
            bar(k, true, move |what, w, cx| {
                me.update(cx, |t, cx| {
                    if let Ok(a) = what.parse() {
                        t.d.side = a;
                        t.soon(cx);
                        return cx.notify();
                    }
                    t.apply(what, w, cx)
                })
                .ok();
            })
            .opacity(alpha.max(0.6))
        });
        let words = reader::words(&self.d.text);
        let back = self.d.text.is_empty() && self.shredded.borrow().is_some();
        let count = if back { "⌘Z: undo delete".into() } else { format!("{words} word{}", if words == 1 { "" } else { "s" }) };
        let out = |id: &'static str, s: &'static str, tip: &'static str, how: Exit| div().id(id).px(px(8.)).h(px(20.)).border_1().border_color(k.ink).rounded(px(4.)).flex().flex_none().items_center().cursor_pointer().child(chicago(s)).tooltip(move |w, cx| Tooltip::new(tip).build(w, cx)).on_click(cx.listener(move |t, _, w, cx| t.leave(how, w, cx)));
        let foot = div()
            .flex_none()
            .h(px(28.))
            .pl_2()
            .flex()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(k.ink)
            .text_size(px(12.))
            .text_color(if self.note.is_empty() { k.soft } else { k.red })
            .child(div().flex_1().min_w_0().truncate().child(if self.note.is_empty() { count } else { self.note.clone() }))
            .child(out("shred", "Delete", "Delete it  ⌘⇧⌫", Exit::Shred).text_color(k.ink).hover(|d| d.bg(k.hover)))
            .child(out("archive", "Vault", "Lock it away in the Vault  ⌘⇧↵", Exit::Vault).text_color(k.ink).hover(|d| d.bg(k.hover)))
            .child(out("send", "Notes  ⌘↵", "Save to your notes  ⌘↵", Exit::Notes).bg(k.ink).text_color(k.sheet))
            // The corner you pull it by.
            .child(div().relative().size(px(27.)).flex_none().border_l_1().border_color(k.ink).child(div().absolute().left(px(6.)).top(px(6.)).size(px(9.)).border_1().border_color(k.ink)).child(div().absolute().left(px(10.)).top(px(10.)).size(px(11.)).border_1().border_color(k.ink).bg(k.sheet)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .border_1()
            .border_color(k.ink)
            .bg(k.sheet.opacity(alpha))
            .text_color(k.ink)
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| {
                if t.sliding && e.pressed_button == Some(MouseButton::Left) {
                    t.fade(e.position.x, cx);
                } else {
                    t.sliding = false;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, _| t.sliding = false))
            .child(head)
            .children(bar)
            .when(!pin, |d| d.child(ruler(k, 20.).opacity(alpha.max(0.6))))
            .child(div().relative().flex_1().min_h_0().px_2().pt_1().child(Editor::new(&self.ed).text_align(side).text_size(px(15.)).line_height(px(22.)).font_family("Helvetica").appearance(false).bordered(false).h(relative(1.))).children(caret))
            .when(!pin || !self.note.is_empty(), |d| d.child(foot))
    }
}

impl Tdx {
    /// The note in front and what is selected in it, for the bar.
    fn format_at(&mut self, cx: &mut Context<Self>) -> Option<(Entity<EditorState>, Range<usize>)> {
        if !matches!(self.view, View::Notes | View::Vault) {
            return None;
        }
        let vim = self.lay.vim;
        let n = self.n.note.as_mut().filter(|n| !n.reading)?;
        let mut sel = n.ed.read(cx).selected_range();
        // Vim's block cursor is a selected letter, not a selection.
        if vim && n.vim.mode == Mode::Normal {
            sel = sel.start..sel.start;
        }
        if vim {
            n.vim.mode = Mode::Insert;
        }
        Some((n.ed.clone(), sel))
    }
}

/// A note made just now has no name until its first line is written.
pub fn first_line(text: &str, whole: bool) -> Option<String> {
    let t = text.trim_start();
    let (l, more) = t.split_once('\n').map_or((t, false), |l| (l.0, true));
    (!l.trim().is_empty() && (more || whole)).then(|| reader::title_of(l)).filter(|t| !t.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// `|` marks the selection's ends.
    fn go(s: &str, what: &str) -> String {
        let a = s.find('|').unwrap();
        let b = s.rfind('|').unwrap();
        let t = s.replace('|', "");
        let (r, new, at) = change(&t, a..if b > a { b - 1 } else { a }, what);
        let mut o = t.clone();
        o.replace_range(r, &new);
        o.insert(at.end, '|');
        if at.start != at.end {
            o.insert(at.start, '|');
        }
        o
    }

    #[test]
    fn a_button_goes_on_and_comes_off() {
        for (what, from, to) in [
            ("bold", "a |wörd| b", "a **|wörd|** b"),
            ("italic", "|x|", "*|x|*"),
            ("italic", "**|x|**", "***|x|***"),
            ("bold", "a |word |b", "a **|word|** b"),
            ("bold", "a |b", "a **|**b"),
            ("bold", "**word|** b", "**word**| b"),
            ("italic", "*word|*", "*word*|"),
            ("bold", "**a** b |**c**", "**a** b **|****c**"),
            ("bold", "|one\n\n- two|", "|**one**\n\n- **two**|"),
            ("bold", "|**one**\n- **two**|", "|one\n- two|"),
            ("title", "héllo| you", "# héllo| you"),
            ("check", "  mi|lk", "  - [ ] mi|lk"),
            ("bullet", "|", "- |"),
        ] {
            assert_eq!(go(from, what), to, "{what}");
        }
        assert_eq!(go("a **|wörd|** b", "bold"), "a |wörd| b");
        assert_eq!(go("|**x**|", "bold"), "|x|");
        assert_eq!(go("***|x|***", "italic"), "**|x|**");
        assert_eq!(go("# hi|", "title"), "hi|");
        assert_eq!(go("# hi|", "heading"), "## hi|");
        assert_eq!(go("- [x] hi|", "body"), "hi|");
        assert_eq!(go("|a\n\nb\n|c", "number"), "|1. a\n\n2. b|\nc", "the line after the selection is left alone");
        assert_eq!(go("|- a\nb|", "bullet"), "|- a\n- b|");
    }

    #[test]
    fn a_new_note_waits_for_its_first_line() {
        assert_eq!(first_line("Groc", false), None);
        assert_eq!(first_line("Groc", true), Some("Groc".into()));
        assert_eq!(first_line("\n# Groceries\nmilk", false), Some("Groceries".into()));
        assert_eq!(first_line("  \n", true), None);
    }
}
