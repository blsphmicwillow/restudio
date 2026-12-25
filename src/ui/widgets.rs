//! Controls shared by the pages.

use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Toggled, Window, div,
    prelude::FluentBuilder, px, rgb, transparent_black,
};

use restudio::config::Colour;

use super::theme::{self, Theme};

pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn control(id: impl Into<ElementId>, label: &SharedString, t: Theme) -> Stateful<Div> {
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS)
        // Always present, so that focus does not move anything.
        .border_2()
        .border_color(transparent_black())
        .focus_visible(move |s| s.border_color(t.focus))
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    t: Theme,
    enabled: bool,
    click: Click,
) -> Stateful<Div> {
    let label = label.into();
    control(id, &label, t)
        .h(theme::CONTROL)
        .px(px(14.))
        .bg(t.raised)
        .child(label)
        .map(|b| match enabled {
            true => b
                .cursor_pointer()
                .hover(|s| s.bg(t.line))
                .active(|s| s.bg(t.pressed))
                .on_click(click),
            false => b.text_color(t.quiet),
        })
}

/// One of a few alternatives, lit when it is the current one.
pub fn choice(
    id: &'static str,
    label: &'static str,
    on: bool,
    t: Theme,
    click: Click,
) -> Stateful<Div> {
    let (rest, over, press) = match on {
        true => (t.accent, t.accent_hover, t.accent_pressed),
        false => (t.raised, t.line, t.pressed),
    };
    control(id, &label.into(), t)
        .role(Role::RadioButton)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .h(theme::CONTROL)
        .px(px(14.))
        .bg(rest)
        .when(on, |b| b.text_color(t.on_accent))
        .cursor_pointer()
        .hover(move |s| s.bg(over))
        .active(move |s| s.bg(press))
        .child(label)
        .on_click(click)
}

/// A colour to choose, shown as a dot. The chosen one has a ring.
pub fn swatch(
    name: &'static str,
    colour: Colour,
    on: bool,
    t: Theme,
    click: Click,
) -> Stateful<Div> {
    let [r, g, b] = colour.0.map(u32::from);
    control(name, &name.into(), t)
        .role(Role::RadioButton)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .size(theme::CONTROL)
        .border_2()
        .border_color(if on { t.quiet } else { transparent_black() })
        .cursor_pointer()
        .hover(move |s| s.bg(t.raised))
        .active(move |s| s.bg(t.pressed))
        .child(
            div()
                .size(theme::SWATCH)
                .rounded_full()
                .bg(rgb(r << 16 | g << 8 | b)),
        )
        .on_click(click)
}

pub fn main_button(
    label: impl Into<SharedString>,
    t: Theme,
    enabled: bool,
    click: Click,
) -> Stateful<Div> {
    let label = label.into();
    control("main-action", &label, t)
        .h(theme::MAIN_ACTION)
        .px(px(26.))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
        .map(|b| match enabled {
            true => b
                .bg(t.accent)
                .text_color(t.on_accent)
                .cursor_pointer()
                .hover(|s| s.bg(t.accent_hover))
                .active(|s| s.bg(t.accent_pressed))
                .on_click(click),
            false => b.bg(t.raised).text_color(t.quiet),
        })
}

pub fn tab(
    id: &'static str,
    label: &'static str,
    selected: bool,
    t: Theme,
    click: Click,
) -> Stateful<Div> {
    control(id, &label.into(), t)
        .role(Role::Tab)
        .aria_selected(selected)
        .h(theme::CONTROL)
        .px(px(12.))
        .cursor_pointer()
        .child(label)
        .map(|b| match selected {
            true => b.bg(t.raised).font_weight(FontWeight::MEDIUM),
            false => b.text_color(t.quiet).hover(|s| s.text_color(t.text)),
        })
        .on_click(click)
}

pub fn switch(
    id: &'static str,
    label: &'static str,
    on: bool,
    t: Theme,
    click: Click,
) -> Stateful<Div> {
    control(id, &label.into(), t)
        .role(Role::Switch)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .cursor_pointer()
        .child(
            div()
                .w(px(44.))
                .h(px(24.))
                .p(px(3.))
                .rounded(px(5.))
                .flex()
                .when(on, |d| d.justify_end())
                .bg(if on { t.accent } else { t.brick })
                .child(div().size(px(18.)).rounded(px(3.)).bg(if on {
                    t.on_accent
                } else {
                    t.ground
                })),
        )
        .on_click(click)
}

/// A setting: what it does on the left, its control on the right.
pub fn setting(title: &'static str, detail: impl Into<SharedString>, t: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .py(px(16.))
        .border_b_1()
        .border_color(t.line)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_size(theme::SMALL)
                        .text_color(t.quiet)
                        .child(detail.into()),
                ),
        )
}
