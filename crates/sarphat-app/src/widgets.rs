//! Building blocks shared by the views, styled after the Python app's QML
//! components (PillButton, IconButton, Toggle, Segmented, SettingsGroup,
//! SettingsRow, Card).

use crate::theme::Palette;
use gpui::{
    div, prelude::*, px, relative, svg, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Hsla, MouseButton,
    SharedString, Stateful, Svg, Window,
};

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

pub fn eid(prefix: &str, i: impl std::fmt::Display) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{i}")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    /// Filled accent.
    Primary,
    /// Bordered.
    Default,
    /// No border until hovered.
    Flat,
    /// Flat, red text.
    Danger,
}

/// Text button with an optional leading icon (QML `PillButton`).
pub fn pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon_name: Option<&str>,
    kind: Btn,
    small: bool,
    p: &Palette,
) -> Stateful<Div> {
    let fg = match kind {
        Btn::Primary => p.accent_text,
        Btn::Danger => p.danger,
        _ => p.text,
    };
    let (bg, hover) = match kind {
        Btn::Primary => (p.accent, p.accent.blend(gpui::white().opacity(0.1))),
        Btn::Default => (p.bg, p.surface),
        Btn::Flat | Btn::Danger => (gpui::transparent_black(), p.surface),
    };
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(if small { 30. } else { 36. }))
        .px(px(if small { 12. } else { 16. }))
        .rounded(px(8.))
        .bg(bg)
        .when(kind == Btn::Default, |d| d.border_1().border_color(p.border))
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .when_some(icon_name, |d, n| d.child(icon(n, if small { 14. } else { 15. }, fg)))
        .when(!label.is_empty(), |d| d.child(label))
}

/// Greyed-out, unclickable look for a pill.
pub fn disabled(d: Stateful<Div>, off: bool) -> Stateful<Div> {
    if off {
        d.opacity(0.45).cursor_default()
    } else {
        d
    }
}

/// Square icon button (QML `IconButton`).
pub fn icon_button(id: impl Into<ElementId>, name: &str, p: &Palette, size: f32) -> Stateful<Div> {
    let hover = p.surface2;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px((size + 16.).max(28.)))
        .rounded(px(6.))
        .cursor_pointer()
        .text_color(p.text)
        .hover(move |s| s.bg(hover))
        .child(icon(name, size, p.text))
}

/// Segmented control: a few mutually exclusive options in one pill.
/// `stretch` shares the width evenly.
pub fn segmented<F>(
    id: &str,
    options: Vec<SharedString>,
    current: Option<usize>,
    stretch: bool,
    p: &Palette,
    mut on: impl FnMut(usize) -> F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let mut row = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .h(px(32.))
        .rounded(px(8.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .when(stretch, |d| d.flex_1().min_w_0());
    let hover = p.surface2;
    for (i, label) in options.into_iter().enumerate() {
        let sel = current == Some(i);
        row = row.child(
            div()
                .id(eid(id, i))
                .h_full()
                .when(stretch, |d| d.flex_1().min_w_0().px(px(6.)))
                .when(!stretch, |d| d.min_w(px(56.)).px(px(12.)))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(sel, |d| {
                    d.bg(p.bg).border_1().border_color(p.border).text_color(p.text).font_weight(FontWeight::SEMIBOLD)
                })
                .when(!sel, |d| d.text_color(p.muted).hover(move |s| s.bg(hover)))
                .on_click(on(i))
                .child(label),
        );
    }
    row
}

/// On/off switch in the accent colour (QML `Toggle`).
pub fn toggle(id: impl Into<ElementId>, on: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .rounded(px(10.))
        .border_1()
        .border_color(if on { p.accent } else { p.border })
        .bg(if on { p.accent } else { p.surface2 })
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(1.))
                .left(px(if on { 17. } else { 1. }))
                .size(px(16.))
                .rounded_full()
                .bg(gpui::white())
                .border_1()
                .border_color(gpui::black().opacity(0.08))
                .shadow_sm(),
        )
}

pub fn progress_bar(fraction: f64, p: &Palette, height: f32) -> Div {
    div()
        .h(px(height))
        .w_full()
        .rounded(px(height / 2.))
        .bg(p.surface2)
        .child(div().h_full().rounded(px(height / 2.)).bg(p.accent).w(relative(fraction.clamp(0.0, 1.0) as f32)))
}

/// Small uppercase caption above a group (QML SettingsGroup caption).
pub fn caption(text: impl Into<SharedString>, p: &Palette) -> Div {
    let s: SharedString = text.into();
    div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(s.to_uppercase())
}

/// A rounded, bordered group of setting rows with an optional caption.
pub fn group(caption_text: Option<String>, rows: Vec<AnyElement>, p: &Palette) -> Div {
    let mut boxed = div().flex().flex_col().rounded(px(12.)).bg(p.bg).border_1().border_color(p.border);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            boxed = boxed.child(div().h(px(1.)).ml(px(16.)).bg(p.border));
        }
        boxed = boxed.child(r);
    }
    div().flex().flex_col().gap(px(8.)).when_some(caption_text, |d, c| d.child(caption(c, p))).child(boxed)
}

/// One row in a settings group: title and hint on the left, control on the right.
pub fn setting_row(
    title: impl Into<SharedString>,
    hint: Option<String>,
    control: impl IntoElement,
    p: &Palette,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_4()
        .min_h(px(56.))
        .px(px(16.))
        .py(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title.into()))
                .when_some(hint, |d, h| d.child(div().text_size(px(12.)).text_color(p.muted).child(h))),
        )
        .child(div().flex_none().flex().items_center().child(control))
        .into_any_element()
}

/// "Label  value" chip (model specs).
pub fn spec_chip(label: impl Into<SharedString>, value: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .px(px(8.))
        .rounded(px(6.))
        .bg(p.surface)
        .text_size(px(12.))
        .child(div().text_color(p.muted).child(label.into()))
        .child(value.into())
}

/// Small tinted label ("Default").
pub fn badge(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(10.))
        .bg(p.accent.opacity(0.12))
        .text_color(p.accent)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub fn divider(p: &Palette) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(p.border)
}

/// Make a top bar act as the window's title bar: drag to move (Windows uses
/// the control area; macOS drags natively in the top strip) and double-click
/// to zoom or minimise, as the system setting says.
pub fn titlebar(d: Div) -> Div {
    d.window_control_area(gpui::WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |e, window, _| {
        if e.click_count == 2 {
            window.titlebar_double_click();
        }
    })
}

pub fn muted(text: impl Into<SharedString>, p: &Palette) -> Div {
    div().text_size(px(12.)).text_color(p.muted).child(text.into())
}

/// Dimmed backdrop; clicks on it call `on_close`.
pub type CloseFn = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

fn backdrop(on_close: CloseFn, dim: bool) -> Div {
    div()
        .absolute()
        .inset_0()
        .when(dim, |d| d.bg(gpui::black().opacity(0.35)))
        // Occlude so the click that closes a popover doesn't also land on the
        // button under it (which would toggle it straight back open).
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            cx.stop_propagation();
            on_close(w, cx)
        })
}

/// A bare modal box over the window: the caller lays out everything inside.
pub fn modal(
    width: f32,
    height: Option<f32>,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    backdrop(std::rc::Rc::new(on_close), true).flex().items_center().justify_center().child(
        div()
            .id("modal")
            .w(px(width))
            .max_w(relative(0.94))
            .when_some(height, |d, h| d.h(px(h)))
            .max_h(relative(0.92))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(16.))
            .bg(p.bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .text_color(p.text)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body),
    )
}

/// A titled modal sheet with a close button and a scrolling body.
pub fn sheet(
    title: impl Into<SharedString>,
    width: f32,
    height: Option<f32>,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let on_close = std::rc::Rc::new(on_close);
    let close2 = on_close.clone();
    let inner = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .pl(px(24.))
                .pr(px(14.))
                .pt(px(16.))
                .pb(px(8.))
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(icon_button("sheet-close", "x", p, 16.).on_click(move |_, w, cx| close2(w, cx))),
        )
        .child(div().id("sheet-body").flex_1().min_h_0().overflow_y_scroll().px(px(24.)).pb(px(24.)).child(body));
    modal(width, height, p, inner.into_any_element(), move |w, cx| on_close(w, cx))
}

#[derive(Clone, Copy)]
pub enum Anchor {
    TopRight(f32, f32),
    BottomRight(f32, f32),
    /// Window position (context menus).
    At(gpui::Point<gpui::Pixels>),
}

/// A popover card (QML `Popup` with a `Card` background); clicks outside close it.
pub fn popover(
    anchor: Anchor,
    width: f32,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    floating(anchor, width, 20., p, body, on_close)
}

/// A drop-down menu: a list of `menu_item`s in a small card.
pub fn menu_popover(
    anchor: Anchor,
    width: f32,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    floating(anchor, width, 4., p, body, on_close)
}

fn floating(
    anchor: Anchor,
    width: f32,
    pad: f32,
    p: &Palette,
    body: AnyElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let card = div()
        .id("popover")
        .absolute()
        .w(px(width))
        .max_h(relative(0.8))
        .overflow_y_scroll()
        .p(px(pad))
        .rounded(px(if pad < 10. { 8. } else { 12. }))
        .bg(if pad < 10. { p.bg } else { p.surface })
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .text_color(p.text)
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(body);
    let card = match anchor {
        Anchor::TopRight(top, right) => card.top(px(top)).right(px(right)),
        Anchor::BottomRight(bottom, right) => card.bottom(px(bottom)).right(px(right)),
        Anchor::At(pos) => card.top(pos.y).left(pos.x),
    };
    backdrop(std::rc::Rc::new(on_close), false).on_mouse_down(MouseButton::Right, |_, _, _| {}).child(card)
}

/// One row of a menu.
pub fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    danger: bool,
    p: &Palette,
) -> Stateful<Div> {
    let hover = p.surface2;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(30.))
        .px(px(10.))
        .rounded(px(6.))
        .text_size(px(13.))
        .text_color(if danger { p.danger } else { p.text })
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(div().flex_1().truncate().child(label.into()))
        .when(checked, |d| d.child(icon("check", 14., p.accent)))
}

pub fn menu_separator(p: &Palette) -> Div {
    div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(p.border)
}

/// Book cover image, or the title on a plain card when the EPUB has none.
pub fn cover(image: Option<std::sync::Arc<gpui::Image>>, title: &str, w: f32, h: f32, p: &Palette) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(6.))
        .overflow_hidden()
        .bg(p.surface2)
        .border_1()
        .border_color(p.border)
        .child(match image {
            Some(i) => gpui::img(i).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(w / 15.))
                .text_size(px((w / 9.).max(9.)))
                .text_color(p.muted)
                .text_center()
                .overflow_hidden()
                .child(title.to_string())
                .into_any_element(),
        })
}

pub fn fmt_bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.0} MB", n / 1e6)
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
