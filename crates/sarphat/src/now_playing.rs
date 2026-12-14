//! Full-window "Now playing" view: the chapter's sentences scroll past like
//! song lyrics, with the one being read large in the middle, beside the cover
//! and the playback controls. A tab swaps the sentences for the chapter list.

use crate::app::*;
use crate::i18n::{t, tf};
use crate::theme::Palette;
use crate::widgets::*;
use gpui::{
    div, list, prelude::*, px, AnyElement, Context, FontWeight, ListAlignment, ListOffset, ListState, MouseButton,
    SharedString, Window,
};

/// One line of the lyrics column.
#[derive(Clone)]
pub struct NpLine {
    pub text: SharedString,
    /// First sentence of a paragraph (gets extra space above it).
    pub para_start: bool,
    pub heading: bool,
    /// Line-break opportunities in `text` (byte offsets).
    pub breaks: Vec<usize>,
    /// Cached wrap: (width, font size, line byte ranges).
    pub wrapped: Option<(f32, f32, Vec<std::ops::Range<usize>>)>,
}

const MAX_W: f32 = 1120.;
const PAD: f32 = 40.;
const GAP: f32 = 56.;

/// How many sentences sit above the current one when it is scrolled into place.
const LEAD: usize = 2;

impl SarphatApp {
    pub fn open_now_playing(&mut self, cx: &mut Context<Self>) {
        if self.book_id.is_none() {
            return;
        }
        self.now_playing = true;
        self.menu = None;
        self.sheet = None;
        self.sync_np_lines();
        self.scroll_np_to_current();
        cx.notify();
    }

    pub fn close_now_playing(&mut self, cx: &mut Context<Self>) {
        self.now_playing = false;
        self.menu = None;
        if self.sheet == Some(Sheet::Voice) {
            self.sheet = None;
        }
        cx.notify();
    }

    /// Rebuild the lyric lines when the chapter (or its sentences) changed.
    fn sync_np_lines(&mut self) {
        let key = (self.book_id.clone().unwrap_or_default(), self.chapter, self.seg_para.len());
        if self.np_key == key {
            return;
        }
        let segs = self.reader.segments();
        let mut last = usize::MAX;
        self.np_lines = segs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let para = self.seg_para.get(i).copied().unwrap_or(0);
                let start = para != last;
                last = para;
                // The sentence's own break points, from its paragraph's.
                let (text, breaks) = self
                    .paras
                    .get(para)
                    .and_then(|p| p.segs.iter().find(|(g, _)| *g == i).map(|(_, r)| (p, r.clone())))
                    .map(|(p, r)| {
                        let t = p.text[r.clone()].to_string();
                        let mut b: Vec<usize> =
                            p.breaks.iter().filter(|&&b| b > r.start && b < r.end).map(|b| b - r.start).collect();
                        // The end counts too, so the last stretch is measured.
                        b.push(t.trim_end().len());
                        (t, b)
                    })
                    .unwrap_or_else(|| (s.text().to_string(), Vec::new()));
                NpLine {
                    text: text.trim_end().to_string().into(),
                    breaks,
                    wrapped: None,
                    para_start: start && i > 0,
                    heading: self.paras.get(para).is_some_and(|p| p.heading),
                }
            })
            .collect();
        self.np_list = ListState::new(self.np_lines.len(), ListAlignment::Top, px(1600.));
        self.np_key = key;
        self.scroll_np_to_current();
    }

    pub fn scroll_np_to_current(&mut self) {
        let target = self.current.unwrap_or(self.pending_segment);
        self.np_list.scroll_to(ListOffset { item_ix: target.saturating_sub(LEAD), offset_in_item: px(0.) });
    }

    fn render_np_line(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let current = self.current.unwrap_or(self.pending_segment);
        let is_current = ix == current;
        let size = if is_current { 30. } else { 22. };
        let width = self.np_width;
        let Some(line) = self.np_lines.get_mut(ix) else { return div().into_any_element() };
        if line.wrapped.as_ref().is_none_or(|(w, s, _)| (w - width).abs() > 0.5 || *s != size) {
            let mut f = gpui::font("Noto Sans Myanmar");
            if is_current || line.heading {
                f.weight = FontWeight::SEMIBOLD;
            }
            let ranges = Self::layout_lines(&line.text, &line.breaks, &f, px(size), px(width), window);
            line.wrapped = Some((width, size, ranges));
        }
        let line = line.clone();
        let ranges = line.wrapped.as_ref().map(|(_, _, r)| r.clone()).unwrap_or_default();
        let distance = ix.abs_diff(current);
        // Past lines fade more than the ones still to come.
        let alpha = if is_current {
            1.0
        } else if ix < current {
            0.32
        } else {
            (0.62 - distance as f32 * 0.06).max(0.38)
        };
        let mut text = div().flex().flex_col().whitespace_nowrap();
        for r in ranges {
            text = text.child(SharedString::from(line.text[r].to_string()));
        }
        div()
            .id(eid("np-line", ix))
            .w_full()
            .when(line.para_start, |d| d.pt(px(22.)))
            .child(
                div()
                    .id(eid("np-text", ix))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .text_size(px(size))
                    .line_height(px(size * 1.6))
                    .font_family("Noto Sans Myanmar")
                    .when(is_current || line.heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if is_current { p.text } else { p.text.opacity(alpha) })
                    .when(line.heading && !is_current, |d| d.text_color(p.accent.opacity(alpha.max(0.6))))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.surface2.opacity(0.7)).text_color(p.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.read_from(ix, cx);
                        cx.notify()
                    }))
                    .child(text),
            )
            .into_any_element()
    }

    pub fn render_now_playing(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.sync_np_lines();
        let rec = self.record();
        let title = rec.as_ref().map(|r| r.title.clone()).unwrap_or_default();
        let author = rec.as_ref().map(|r| r.author.clone()).unwrap_or_default();
        let chapters = rec.as_ref().map(|r| r.chapter_titles.clone()).unwrap_or_default();
        let chapter_title = chapters.get(self.chapter).cloned().unwrap_or_default();
        let cover_img = self.book_id.as_ref().and_then(|id| self.covers.get(id).cloned().flatten());
        let (elapsed, total) = self.elapsed_total();
        let rate = self.player.rate().max(0.1);
        let left_min = ((total - elapsed).max(0.0) / rate / 60.0).ceil() as i64;

        let vh = f32::from(window.viewport_size().height);
        let cover_h = (vh * 0.46).clamp(220., 420.);
        let cover_w = cover_h * 0.7;
        let vw = f32::from(window.viewport_size().width);
        // One centred content width shared by the body and the controls.
        let content_w = vw.min(MAX_W) - 2. * PAD;
        let book_w = cover_w.max(240.);
        let right_w = (content_w - book_w - GAP).max(240.);
        self.np_width = right_w - 28.;

        // ---- header ----
        let header = titlebar(div())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(60.))
            .pl(px(16. + self.lights_inset()))
            .pr(px(16.))
            .child(
                div().flex_1().flex_basis(px(0.)).child(
                    icon_button("np-close", "chevron-down", p, 18.)
                        .on_click(cx.listener(|this, _, _, cx| this.close_now_playing(cx))),
                ),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child(t("Now playing").to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .max_w(px(420.))
                            .truncate()
                            .child(title.clone()),
                    ),
            )
            .children(self.window_buttons(p, cx));

        // ---- left: cover and book ----
        let book = div()
            .flex_none()
            .w(px(book_w))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(div().rounded(px(10.)).shadow_lg().child(cover(cover_img, &title, cover_w, cover_h, p)))
            .child(
                div()
                    .pt(px(16.))
                    .w_full()
                    .text_center()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(title.clone()),
            )
            .child(div().w_full().text_center().text_size(px(14.)).text_color(p.muted).truncate().child(author))
            .child(
                div()
                    .mt(px(10.))
                    .px(px(12.))
                    .py(px(5.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.12))
                    .text_color(p.accent)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .max_w_full()
                    .truncate()
                    .child(tf(
                        "Chapter %1 of %2",
                        &[&(self.chapter + 1).to_string(), &chapters.len().max(1).to_string()],
                    )),
            )
            .when(total > 0.0, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(tf("%1 min left in chapter", &[&left_min.max(1).to_string()])),
                )
            });

        // ---- right: lyrics or chapters ----
        let content: AnyElement = if self.np_tab == 0 {
            if self.np_lines.is_empty() {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .text_size(px(22.))
                    .text_color(p.muted)
                    .child(t("Press play to start listening."))
                    .into_any_element()
            } else {
                div()
                    .size_full()
                    .relative()
                    .child(
                        list(
                            self.np_list.clone(),
                            cx.processor(|this, ix, window, cx| this.render_np_line(ix, window, cx)),
                        )
                        .size_full()
                        .pt(px(48.))
                        .pb(px(160.)),
                    )
                    .into_any_element()
            }
        } else {
            let mut rows = div().flex().flex_col().gap(px(2.)).p(px(6.));
            for (i, ch) in chapters.iter().enumerate() {
                let cur = i == self.chapter;
                let hover = p.surface2;
                rows = rows.child(
                    div()
                        .id(eid("np-ch", i))
                        .h(px(42.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(cur, |d| d.bg(p.accent.opacity(0.12)))
                        .when(!cur, |d| d.hover(move |s| s.bg(hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_chapter(i, 0, true, cx);
                            this.np_tab = 0;
                            this.sync_np_lines();
                            this.scroll_np_to_current();
                            cx.notify()
                        }))
                        .child(
                            div()
                                .w(px(28.))
                                .text_right()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(format!("{}.", i + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(15.))
                                .font_family("Noto Sans Myanmar")
                                .when(cur, |d| d.text_color(p.accent).font_weight(FontWeight::SEMIBOLD))
                                .child(ch.clone()),
                        )
                        .when(cur, |d| d.child(icon("audio-lines", 16., p.accent))),
                );
            }
            div()
                .id("np-chapters")
                .size_full()
                .overflow_y_scroll()
                .rounded(px(14.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .child(rows)
                .into_any_element()
        };
        let tabs = div().flex_none().w(px(200.)).child(
            segmented("np-tab", vec![t("Text").into(), t("Chapters").into()], Some(self.np_tab), true, p, |i| {
                cx.listener(move |this, _, _, cx| {
                    this.np_tab = i;
                    if i == 0 {
                        this.scroll_np_to_current();
                    }
                    cx.notify()
                })
            })
            .w_full(),
        );
        let right = div()
            .flex_none()
            .w(px(right_w))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .font_family("Noto Sans Myanmar")
                            .truncate()
                            .child(chapter_title),
                    )
                    .child(tabs),
            )
            .child(div().flex_1().min_h_0().child(content));

        let body = div()
            .flex_1()
            .min_h_0()
            .w(px(content_w))
            .mx_auto()
            .pt(px(4.))
            .flex()
            .gap(px(GAP))
            .child(div().h_full().flex().items_center().child(book))
            .child(right);

        // ---- controls: as wide as the body above; the scrubber and the
        // button row share its edges, and the transport sits at its centre ----
        let controls = div()
            .flex_none()
            .w(px(content_w))
            .mx_auto()
            .pt(px(10.))
            .pb(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.scrubber(p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .flex_basis(px(0.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(self.speed_button(p, cx))
                            .child(self.sleep_button(p, cx)),
                    )
                    .child(self.transport(p, true, cx))
                    .child(
                        div()
                            .flex_1()
                            .flex_basis(px(0.))
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .child(self.voice_button(p, cx).max_w(px(150.))),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
            .child(header)
            .child(body)
            .child(controls)
            .into_any_element()
    }
}
