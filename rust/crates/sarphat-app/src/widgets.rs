//! Small building blocks shared by the views: icons, buttons, segmented
//! choices, progress bars, sheets.

use crate::theme::Palette;
use gpui::{
    div, prelude::*, px, relative, svg, AnyElement, Div, ElementId, Hsla, MouseButton, SharedString, Stateful, Svg,
};

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// A rounded text button. `primary` uses the accent colour.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, p: &Palette, primary: bool) -> Stateful<Div> {
    let (bg, fg, hover) =
        if primary { (p.accent, p.accent_text, p.accent.opacity(0.85)) } else { (p.surface2, p.text, p.border) };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1()
        .px_3()
        .py(px(6.))
        .rounded(px(6.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

/// A button with an icon and an optional label.
pub fn icon_button(id: impl Into<ElementId>, name: &str, p: &Palette, size: f32) -> Stateful<Div> {
    let hover = p.surface2;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1()
        .p(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_color(p.text)
        .hover(move |s| s.bg(hover))
        .child(icon(name, size, p.text))
}

/// One option of a segmented control.
pub fn seg_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    p: &Palette,
) -> Stateful<Div> {
    let (bg, fg) = if selected { (p.accent, p.accent_text) } else { (p.surface2, p.text) };
    let hover = if selected { p.accent } else { p.border };
    div()
        .id(id)
        .px_3()
        .py(px(5.))
        .rounded(px(6.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

pub fn progress_bar(fraction: f64, p: &Palette, height: f32) -> Div {
    div()
        .h(px(height))
        .w_full()
        .rounded(px(height / 2.))
        .bg(p.surface2)
        .child(div().h_full().rounded(px(height / 2.)).bg(p.accent).w(relative(fraction.clamp(0.0, 1.0) as f32)))
}

/// A settings row: label on the left, control on the right.
pub fn row(label: impl Into<SharedString>, control: impl IntoElement, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_2()
        .child(div().text_size(px(14.)).text_color(p.text).child(label.into()))
        .child(div().flex().gap_1().items_center().child(control))
}

pub fn section_title(label: impl Into<SharedString>, p: &Palette) -> Div {
    div().pt_3().pb_1().text_size(px(12.)).text_color(p.muted).child(label.into())
}

pub fn muted(text: impl Into<SharedString>, p: &Palette) -> Div {
    div().text_size(px(12.)).text_color(p.muted).child(text.into())
}

/// A modal sheet over the window. Clicks on the dimmed area call `on_close`.
pub fn sheet(
    title: impl Into<SharedString>,
    width: f32,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    let on_close = std::rc::Rc::new(on_close);
    let close2 = on_close.clone();
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::black().opacity(0.35))
        .on_mouse_down(MouseButton::Left, move |_, w, cx| on_close(w, cx))
        .child(
            div()
                .id("sheet")
                .w(px(width))
                .max_h(relative(0.88))
                .flex()
                .flex_col()
                .rounded(px(16.))
                .bg(p.bg)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .text_color(p.text)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_5()
                        .pt_4()
                        .pb_2()
                        .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title.into()))
                        .child(icon_button("sheet-close", "x", p, 16.).on_click(move |_, w, cx| close2(w, cx))),
                )
                .child(div().id("sheet-body").flex_1().overflow_y_scroll().px_5().pb_5().child(body)),
        )
}

/// −  value  + stepper.
pub fn stepper(id: &str, value: impl Into<SharedString>, p: &Palette) -> (Stateful<Div>, Div, Stateful<Div>) {
    (
        button(SharedString::from(format!("{id}-minus")), "−", p, false),
        div().min_w(px(56.)).flex().justify_center().text_size(px(13.)).child(value.into()),
        button(SharedString::from(format!("{id}-plus")), "+", p, false),
    )
}

pub fn fmt_bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1} MB", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0} KB", n / 1e3)
    } else {
        format!("{n:.0} B")
    }
}

pub fn fmt_time(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn fmt_long(seconds: f64) -> String {
    let m = (seconds / 60.0).round() as u64;
    if m >= 60 {
        format!("{} h {} min", m / 60, m % 60)
    } else if m >= 1 {
        format!("{m} min")
    } else {
        format!("{} s", seconds.max(0.0).round() as u64)
    }
}
