mod app;
mod board;
mod docview;
mod keys;
mod overlay;
mod panes;
mod pi;
mod theme;

use gpui_kit::*;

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
        cx.bind_keys(keys::bindings());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-w", CloseWindow, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus([
            Menu::new("teauxdeaux").items([MenuItem::action("Quit teauxdeaux", Quit)]),
            Menu::new("File").items([
                MenuItem::action("New Task", keys::Run("new-inbox")),
                MenuItem::action("Open Markdown…", keys::Run("import")),
                MenuItem::action("Close Window", CloseWindow),
            ]),
            Menu::new("View").items([
                MenuItem::action("Board", keys::Run("view-0")),
                MenuItem::action("Kanban", keys::Run("view-1")),
                MenuItem::action("Matrix", keys::Run("view-2")),
                MenuItem::action("Shelf", keys::Run("view-3")),
                MenuItem::separator(),
                MenuItem::action("Scratchpad", keys::Run("toggle-pad")),
                MenuItem::action("Pi", keys::Run("pi")),
                MenuItem::action("Commands", keys::Run("palette")),
            ]),
        ]);
        open(cx);
        if std::env::var_os("GPUI_KIT_DRIVER").is_none() {
            cx.activate(true);
        }
    });
}

actions!(tdx, [Quit, CloseWindow]);

fn open(cx: &mut App) {
    let o = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1320.), px(840.)), cx))),
        titlebar: Some(TitlebarOptions { title: Some("teauxdeaux".into()), appears_transparent: true, traffic_light_position: Some(point(px(12.), px(12.))) }),
        window_min_size: Some(size(px(720.), px(480.))),
        ..Default::default()
    };
    gpui_kit::open_window(o, cx, |window, cx| cx.new(|cx| app::Tdx::new(window, cx))).detach_and_log_err(cx);
}
