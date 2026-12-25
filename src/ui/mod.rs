//! The ReStudio window.

mod app;
mod bricks;
pub mod button;
pub mod menu;
mod opening;
mod overlay;
mod theme;
mod wheel;
mod widgets;

use std::borrow::Cow;

use anyhow::Result;
use gpui::{
    App, AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowDecorations,
    WindowOptions, actions, px, size,
};
use restudio::desktop::APP_ID;
use restudio::store::Store;

use crate::View;

actions!(
    restudio,
    [Next, Back, Close, ShowStudio, ShowSettings, ShowLog]
);

pub fn run(store: Store, view: View) -> Result<()> {
    gpui_platform::application().run(move |cx: &mut App| {
        let fonts: [&'static [u8]; 3] = [
            include_bytes!("../../assets/fonts/Rubik_400Regular.ttf"),
            include_bytes!("../../assets/fonts/Rubik_500Medium.ttf"),
            include_bytes!("../../assets/fonts/Rubik_600SemiBold.ttf"),
        ];
        if let Err(e) = cx
            .text_system()
            .add_fonts(fonts.map(Cow::Borrowed).to_vec())
        {
            eprintln!("restudio: the interface font could not be loaded: {e:#}");
        }
        cx.bind_keys([
            KeyBinding::new("tab", Next, None),
            KeyBinding::new("shift-tab", Back, None),
            KeyBinding::new("ctrl-w", Close, None),
            KeyBinding::new("ctrl-q", Close, None),
            KeyBinding::new("ctrl-1", ShowSettings, None),
            KeyBinding::new("ctrl-2", ShowStudio, None),
            KeyBinding::new("ctrl-3", ShowLog, None),
        ]);
        let opening = matches!(view, View::Opening(_));
        let (width, height) = if opening { (600., 300.) } else { (880., 600.) };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            window_min_size: (!opening).then(|| size(px(620.), px(480.))),
            is_resizable: !opening,
            titlebar: Some(TitlebarOptions {
                title: Some(restudio::NAME.into()),
                ..Default::default()
            }),
            app_id: Some(APP_ID.into()),
            // The desktop's own title bar, where it offers one.
            window_decorations: Some(if opening {
                WindowDecorations::Client
            } else {
                WindowDecorations::Server
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            cx.new(|cx| app::ReStudio::new(store, view, window, cx))
        });
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| match opened {
                Ok(_) => cx.activate(true),
                Err(e) => {
                    eprintln!("restudio: the window could not be opened: {e:#}");
                    cx.quit();
                }
            });
        })
        .detach();
    });
    Ok(())
}
