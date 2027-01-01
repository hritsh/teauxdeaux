mod agent;
mod app;
mod board;
mod brain;
mod canvas;
mod compose;
mod docks;
mod docview;
mod draw;
mod hud;
mod keys;
mod layout;
mod lists;
mod locker;
mod month;
mod motion;
mod mood;
mod notes;
mod order;
mod overlay;
mod panes;
mod pi;
mod pix;
mod settings;
mod size;
mod space;
mod sweep;
mod tabs;
mod tree;
mod theme;
mod views;
mod pen;
mod vim;
mod zoom;

use gpui_kit::*;
use tdx_core::APP;

fn main() {
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open(cx);
        }
        cx.activate(true);
    });
    app.run(|cx| {
        gpui_kit::init(cx);
        theme::fonts(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-w", CloseWindow, None), KeyBinding::new("cmd-h", Hide, None), KeyBinding::new("cmd-m", Minimise, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &Minimise, cx| {
            if let Some(w) = cx.active_window() {
                w.update(cx, |_, w, _| w.minimize_window()).ok();
            }
        });
        {
            let l = layout::Layout::load();
            menus(&lists::bar(&l.bar, &l.bar_off).0, cx);
        }
        compose::watch_front();
        open(cx);
        if std::env::var_os("GPUI_KIT_DRIVER").is_none() || std::env::var_os("BEDROQ_FRONT").is_some() {
            cx.activate(true);
        }
    });
}

/// The menu bar. The View menu follows the order of the tabs.
pub fn menus(bar: &[usize], cx: &mut App) {
    let go = |name: &'static str, cmd: &'static str| MenuItem::action(name, keys::Run(cmd.into()));
    cx.set_menus([
        Menu::new(APP).items([go("Settings…", "settings"), go("What changed", "changelog"), MenuItem::separator(), MenuItem::action(format!("Hide {APP}"), Hide), MenuItem::action(format!("Quit {APP}"), Quit)]),
        Menu::new("File").items([go("New Task", "new-inbox"), go("New Note", "new-note"), go("New Canvas", "new-canvas"), go("New Tab", "tab-new"), go("Bring Back Closed Tab", "tab-reopen"), go("Open Markdown…", "import"), MenuItem::separator(), MenuItem::action("Close Tab or Window", CloseWindow)]),
        Menu::new("Edit").items([go("Undo", "undo"), go("Redo", "redo"), MenuItem::separator(), go("Paste", "paste")]),
        Menu::new("View").items(bar.iter().enumerate().map(|(i, v)| MenuItem::action(app::VIEWS[*v].name, keys::Run(format!("view-{i}").into()))).chain([MenuItem::separator(), go("Sidebar", "sidebar"), go("Agent", "agent"), go("Scratchpad", "toggle-pad"), go("Inbox", "toggle-inbox"), go("Lists", "toggle-lists"), go("Split Right", "split-right"), go("Split Down", "split-down"), go("Put the panels back", "reset-layout"), MenuItem::separator(), go("Search", "palette"), go("Commands", "commands")])),
        Menu::new("Window").items([MenuItem::action("Minimise", Minimise)]),
        Menu::new("Help").items([go("Shortcuts", "help")]),
    ]);
}

actions!(tdx, [Quit, CloseWindow, Hide, Minimise]);

fn open(cx: &mut App) {
    let was = layout::Layout::load().window.map(|[x, y, w, h]| Bounds { origin: point(px(x), px(y)), size: size(px(w.max(720.)), px(h.max(480.))) });
    // Only if some screen still has its middle; the display it was on may be gone.
    let was = was.filter(|b| cx.displays().iter().any(|d| d.bounds().contains(&b.center())));
    let o = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(was.unwrap_or_else(|| Bounds::centered(None, size(px(1320.), px(840.)), cx)))),
        titlebar: Some(TitlebarOptions { title: Some(APP.into()), appears_transparent: true, traffic_light_position: Some(point(px(12.), px(12.))) }),
        window_min_size: Some(size(px(720.), px(480.))),
        // The tabs up there can be dragged, so the window is moved by hand from the empty parts.
        app_owns_titlebar_drag: true,
        ..Default::default()
    };
    gpui_kit::open_window(o, cx, |window, cx| cx.new(|cx| app::Tdx::new(window, cx))).detach_and_log_err(cx);
}
