mod model;
mod view;

#[cfg(test)]
mod ui_tests;

use gpui::*;
use gpui_component::Root;
use model::Lab;

actions!(cache_lab, [Quit]);

fn main() {
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(|cx| {
            gpui_component::init(cx);
            gpui_component::set_locale("zh-CN");
            gpui_component::Theme::change(gpui_component::ThemeMode::Light, None, cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            let shortcut = if cfg!(target_os = "macos") {
                "cmd-q"
            } else {
                "ctrl-q"
            };
            cx.bind_keys([KeyBinding::new(shortcut, Quit, None)]);
            model::bind_keys(cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1280.), px(850.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(940.), px(650.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Cache Lab".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    let lab = cx.new(|cx| Lab::new(window, cx));
                    cx.new(|cx| Root::new(lab, window, cx))
                },
            )
            .expect("open Cache Lab window");
            cx.activate(true);
        });
}
