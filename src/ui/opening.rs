//! The small window shown until Studio's own appears.

use gpui::{
    ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Role, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use super::app::ReStudio;
use super::theme::{self, Theme};
use super::widgets::{button, main_button};

impl ReStudio {
    pub(super) fn opening_page(
        &mut self,
        t: Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let problem = self.problem.clone();
        let failed = problem.is_some();
        let retry = Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.open_studio(this.opening_args());
            cx.notify();
        }));
        let settings = Box::new(cx.listener(|_, _: &ClickEvent, _, cx| {
            // A window of its own, because this one is only for opening.
            if let Ok(exe) = std::env::current_exe()
                && std::process::Command::new(exe)
                    .arg("settings")
                    .spawn()
                    .is_ok()
            {
                cx.quit();
            }
        }));
        let own_frame = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );
        div()
            .id("opening")
            .size_full()
            .p(theme::GUTTER)
            .flex()
            .flex_col()
            .justify_between()
            .when(own_frame, |d| {
                d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            })
            .child(
                div()
                    .id("name")
                    .role(Role::Heading)
                    .text_size(theme::NAME)
                    .line_height(theme::NAME)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(restudio::NAME),
            )
            .when(self.installing() && !failed, |d| d.child(self.strip(t, cx)))
            .child(match problem {
                None => div()
                    .text_color(t.quiet)
                    .child(self.status())
                    .into_any_element(),
                Some(text) => div()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(
                        div()
                            .id("problem")
                            .role(Role::Alert)
                            .max_h(px(88.))
                            .overflow_y_scroll()
                            .text_color(t.problem)
                            .child(text),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(main_button("Try again", t, true, retry))
                            .child(button("to-settings", "Settings", t, true, settings)),
                    )
                    .into_any_element(),
            })
    }
}
