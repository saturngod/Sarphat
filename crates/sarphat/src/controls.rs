//! Controls that keep state in the app: drop-down (QML `Select`) and slider
//! (QML `AppSlider`).

use crate::app::SarphatApp;
use crate::theme::Palette;
use crate::widgets::{eid, icon};
use gpui::{
    anchored, canvas, deferred, div, prelude::*, px, relative, AnyElement, Context, CursorStyle, DispatchPhase,
    FontWeight, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString,
};
use std::rc::Rc;

impl SarphatApp {
    /// Bordered field with a chevron; the menu opens below it.
    #[allow(clippy::too_many_arguments)]
    pub fn select(
        &self,
        id: &'static str,
        options: Vec<String>,
        selected: Option<usize>,
        width: f32,
        height: f32,
        enabled: bool,
        p: &Palette,
        cx: &mut Context<Self>,
        on_pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let open = enabled && self.open_select == Some(id);
        let label = selected.and_then(|i| options.get(i)).cloned().unwrap_or_default();
        let hover = p.surface;
        let field = div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .w(px(width))
            .h(px(height))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(8.))
            .bg(p.bg)
            .border_1()
            .border_color(if open { p.accent } else { p.border })
            .text_size(px(13.))
            .when(enabled, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
            .when(!enabled, |d| d.opacity(0.5))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon("chevron-down", 14., p.muted))
            .when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.open_select = if this.open_select == Some(id) { None } else { Some(id) };
                    cx.notify()
                }))
            });
        let mut wrap = div().relative().flex_none().child(field);
        if open {
            let on_pick = Rc::new(on_pick);
            let hover = p.surface2;
            let mut menu = div()
                .id(SharedString::from(format!("{id}-menu")))
                .w(px(width))
                .max_h(px(320.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p(px(4.))
                .rounded(px(8.))
                .bg(p.bg)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .text_color(p.text)
                .occlude();
            for (i, o) in options.into_iter().enumerate() {
                let f = on_pick.clone();
                let sel = selected == Some(i);
                menu = menu.child(
                    div()
                        .id(eid(id, i))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .h(px(30.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .when(sel, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_select = None;
                            f(this, i, cx);
                            cx.notify()
                        }))
                        .child(div().flex_1().min_w_0().truncate().child(o))
                        .when(sel, |d| d.child(icon("check", 14., p.accent))),
                );
            }
            wrap = wrap.child(
                div()
                    .absolute()
                    .top(px(height + 4.))
                    .left_0()
                    .child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu)).with_priority(3)),
            );
        }
        wrap.into_any_element()
    }

    /// Thin track, accent fill, round handle. Click or drag to change.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(
        &self,
        id: &'static str,
        value: f64,
        from: f64,
        to: f64,
        step: f64,
        p: &Palette,
        cx: &mut Context<Self>,
        on_change: impl Fn(&mut Self, f64, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let frac = ((value - from) / (to - from)).clamp(0.0, 1.0) as f32;
        let active = self.dragging == Some(id);
        let entity = cx.entity();
        let on_change = Rc::new(on_change);
        div()
            .relative()
            .flex_1()
            .min_w(px(60.))
            .h(px(24.))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(10.))
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(p.surface2)
                    .child(div().h_full().rounded(px(2.)).bg(p.accent).w(relative(frac))),
            )
            .child(
                div().absolute().top(px(4.)).left_0().right(px(16.)).h(px(16.)).child(
                    div()
                        .absolute()
                        .top_0()
                        .left(relative(frac))
                        .size(px(16.))
                        .rounded_full()
                        .bg(gpui::white())
                        .border_1()
                        .border_color(if active { p.accent } else { p.border })
                        .shadow_sm(),
                ),
            )
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, _| {
                        window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                        let pick = move |x: gpui::Pixels| -> f64 {
                            let w = (bounds.size.width - px(16.)).max(px(1.));
                            let f = ((x - bounds.left() - px(8.)) / w).clamp(0.0, 1.0) as f64;
                            let v = from + f * (to - from);
                            ((v / step).round() * step).clamp(from, to)
                        };
                        let (e, f) = (entity.clone(), on_change.clone());
                        let hb = hitbox.clone();
                        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && hb.is_hovered(window)
                            {
                                let v = pick(ev.position.x);
                                e.update(cx, |this, cx| {
                                    this.dragging = Some(id);
                                    f(this, v, cx);
                                    cx.notify()
                                });
                            }
                        });
                        let (e, f) = (entity.clone(), on_change.clone());
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble
                                && ev.pressed_button == Some(MouseButton::Left)
                                && e.read(cx).dragging == Some(id)
                            {
                                let v = pick(ev.position.x);
                                e.update(cx, |this, cx| {
                                    f(this, v, cx);
                                    cx.notify()
                                });
                            }
                        });
                        let e = entity.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && e.read(cx).dragging == Some(id) {
                                e.update(cx, |this, cx| {
                                    this.dragging = None;
                                    cx.notify()
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}
