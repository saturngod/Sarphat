//! Root view, library page, reader page and player bar.

use crate::app::*;
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::widgets::*;
use gpui::{
    div, font, img, list, prelude::*, px, AnyElement, Context, ElementId, ExternalPaths, Font, FontWeight,
    HighlightStyle, InteractiveText, MouseButton, Pixels, SharedString, StyledText, TextRun, Window,
};
use std::ops::Range;

impl Render for SarphatApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        if !self.focus.contains_focused(window, cx) && window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let page = match self.page {
            Page::Library => self.render_library(&p, cx).into_any_element(),
            Page::Reader => self.render_reader(&p, window, cx).into_any_element(),
        };
        div()
            .id("root")
            .key_context("Sarphat")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .font(ui_font())
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.play_pause(cx)))
            .on_action(cx.listener(|this, _: &NextSentence, _, _| this.reader.next()))
            .on_action(cx.listener(|this, _: &PrevSentence, _, _| this.reader.previous()))
            .on_action(cx.listener(|this, _: &NextParagraph, _, _| this.reader.next_paragraph(1)))
            .on_action(cx.listener(|this, _: &PrevParagraph, _, _| this.reader.next_paragraph(-1)))
            .on_action(cx.listener(|this, _: &NextChapter, _, cx| this.next_chapter(1, cx)))
            .on_action(cx.listener(|this, _: &PrevChapter, _, cx| this.next_chapter(-1, cx)))
            .on_action(cx.listener(|this, _: &SpeedUp, _, cx| {
                let r = this.player.rate();
                this.set_speed(r + 0.05, cx)
            }))
            .on_action(cx.listener(|this, _: &SpeedDown, _, cx| {
                let r = this.player.rate();
                this.set_speed(r - 0.05, cx)
            }))
            .on_action(cx.listener(|this, _: &SkipBack, _, _| this.reader.skip_seconds(-15.0)))
            .on_action(cx.listener(|this, _: &SkipForward, _, _| this.reader.skip_seconds(15.0)))
            .on_action(cx.listener(|this, _: &ImportBooks, _, cx| this.import_dialog(cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.open_settings(0);
                cx.notify()
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, _, cx| {
                this.sheet = Some(Sheet::Shortcuts);
                cx.notify()
            }))
            .on_action(cx.listener(|this, _: &ToggleContents, _, cx| {
                if this.page == Page::Reader {
                    this.sheet = if this.sheet == Some(Sheet::Contents) { None } else { Some(Sheet::Contents) };
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|this, _: &AddBookmark, _, cx| this.add_bookmark("", cx)))
            .on_action(cx.listener(|this, _: &CloseSheet, window, cx| {
                if this.open_select.take().is_some() {
                    cx.notify();
                    return;
                }
                if this.confirm_delete.take().is_some() {
                    cx.notify();
                    return;
                }
                if this.sheet == Some(Sheet::RecordVoice) {
                    this.cancel_recording();
                }
                if this.sheet.take().is_none() && this.page == Page::Reader {
                    this.close_book(cx);
                }
                window.focus(&this.focus);
                cx.notify()
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.import(paths.paths().to_vec(), cx)))
            .child(page)
            .when_some(self.sheet, |d, s| d.child(self.render_sheet(s, &p, window, cx)))
            .when(self.open_select.is_some(), |d| {
                d.child(
                    gpui::deferred(div().absolute().inset_0().occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.open_select = None;
                            cx.notify()
                        }),
                    ))
                    .with_priority(2),
                )
            })
            .when_some(self.toast.clone(), |d, (msg, _)| {
                d.child(
                    div().absolute().bottom(px(96.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .shadow_md()
                            .text_size(px(13.))
                            .child(msg),
                    ),
                )
            })
    }
}

impl SarphatApp {
    // ================================================================
    // Library
    // ================================================================

    fn render_library(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let books = self.books();
        let mut grid = div().flex().flex_wrap().gap_5().p_6();
        for b in &books {
            let id = b.id.clone();
            let id2 = b.id.clone();
            let cover = self.covers.get(&b.id).cloned().flatten();
            let progress = b.progress();
            let hover_bg = p.surface;
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("book-{}", b.id).into()))
                    .group("book")
                    .w(px(168.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_book(&id, false, cx)))
                    .child(
                        div()
                            .relative()
                            .w(px(152.))
                            .h(px(224.))
                            .rounded(px(6.))
                            .overflow_hidden()
                            .bg(p.surface2)
                            .border_1()
                            .border_color(p.border)
                            .child(match cover {
                                Some(image) => {
                                    img(image).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element()
                                }
                                None => div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .p_3()
                                    .text_size(px(15.))
                                    .text_color(p.muted)
                                    .child(b.title.clone())
                                    .into_any_element(),
                            })
                            .child(
                                div()
                                    .absolute()
                                    .top_1()
                                    .right_1()
                                    .invisible()
                                    .group_hover("book", |s| s.visible())
                                    .child(
                                        div()
                                            .id(ElementId::Name(format!("del-{}", b.id).into()))
                                            .p_1()
                                            .rounded(px(6.))
                                            .bg(p.bg.opacity(0.9))
                                            .hover(|s| s.opacity(0.8))
                                            .child(icon("trash-2", 15., p.danger))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.remove_book(&id2, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(progress_bar(progress, p, 3.))
                    .child(div().text_size(px(14.)).line_height(px(22.)).line_clamp(2).child(b.title.clone()))
                    .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(b.author.clone())),
            );
        }
        let empty = books.is_empty();
        let no_books_at_all = self.library.lock().map(|l| l.books.is_empty()).unwrap_or(true);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .py_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(icon("library", 20., p.accent))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(t("Library")))
                    .child(div().flex_1())
                    .child(
                        div()
                            .w(px(260.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .text_size(px(13.))
                            .child(icon("search", 14., p.muted))
                            .child(self.search.clone()),
                    )
                    .child(
                        button("import", t("Import EPUB"), p, true)
                            .on_click(cx.listener(|this, _, _, cx| this.import_dialog(cx))),
                    )
                    .child(icon_button("models", "audio-lines", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(1);
                        cx.notify()
                    })))
                    .child(icon_button("settings", "settings", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(0);
                        cx.notify()
                    }))),
            )
            .child(
                div()
                    .id("library-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .when(self.importing, |d| d.child(div().px_6().pt_3().child(muted(t("Importing…"), p))))
                    .when(empty, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap_3()
                                .pt(px(120.))
                                .child(icon("book-open", 40., p.muted))
                                .child(div().text_size(px(15.)).text_color(p.muted).child(if no_books_at_all {
                                    t("Drop EPUB files here, or click Import EPUB.")
                                } else {
                                    t("No books match your search.")
                                })),
                        )
                    })
                    .child(grid),
            )
            .when(self.player.is_active() || self.reader.is_generating(), |d| d.child(self.render_mini_player(p, cx)))
            .when_some(self.export_summary(), |d, s| d.child(self.render_export_pill(s, p, cx)))
    }

    fn render_mini_player(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.record().map(|r| r.title).unwrap_or_default();
        let playing = self.reader.is_playing();
        div()
            .id("mini")
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                if this.book_id.is_some() {
                    this.page = Page::Reader;
                    cx.notify()
                }
            }))
            .child(icon("headphones", 16., p.accent))
            .child(div().flex_1().truncate().text_size(px(13.)).child(title))
            .child(icon_button("mini-play", if playing { "pause" } else { "play" }, p, 16.).on_click(cx.listener(
                |this, _, _, cx| {
                    cx.stop_propagation();
                    this.play_pause(cx)
                },
            )))
    }

    pub fn render_export_pill(
        &self,
        (frac, text, paused): (f64, String, bool),
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(icon("arrow-down-to-line", 15., p.accent))
            .child(div().w(px(140.)).child(progress_bar(frac, p, 4.)))
            .child(div().flex_1().truncate().text_size(px(12.)).text_color(p.muted).child(text))
            .child(button("export-pause", if paused { t("Resume") } else { t("Pause") }, p, false).on_click(
                cx.listener(move |this, _, _, cx| {
                    if this.exporter.is_paused() {
                        this.exporter.resume()
                    } else {
                        this.exporter.pause()
                    }
                    cx.notify()
                }),
            ))
            .child(button("export-cancel", t("Cancel"), p, false).on_click(cx.listener(|this, _, _, cx| {
                this.exporter.cancel(None);
                cx.notify()
            })))
    }

    // ================================================================
    // Reader
    // ================================================================

    fn render_reader(&mut self, p: &Palette, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rec = self.record();
        let title = rec.as_ref().map(|r| r.title.clone()).unwrap_or_default();
        let chapter_title =
            self.book.as_ref().and_then(|b| b.chapters.get(self.chapter)).map(|c| c.title.clone()).unwrap_or_default();
        let n = self.book.as_ref().map(|b| b.chapters.len()).unwrap_or(0);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        icon_button("back", "arrow-left", p, 18.)
                            .on_click(cx.listener(|this, _, _, cx| this.close_book(cx))),
                    )
                    .child(icon_button("contents", "list", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = Some(Sheet::Contents);
                        cx.notify()
                    })))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                            .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(format!(
                                "{} · {}",
                                chapter_title,
                                tf("Chapter %1 of %2", &[&(self.chapter + 1).to_string(), &n.to_string()])
                            ))),
                    )
                    .child(
                        icon_button("bookmark", "bookmark-plus", p, 18.)
                            .on_click(cx.listener(|this, _, _, cx| this.add_bookmark("", cx))),
                    )
                    .child(
                        icon_button("highlight", "pencil", p, 18.)
                            .on_click(cx.listener(|this, _, _, cx| this.add_bookmark("yellow", cx))),
                    )
                    .child(icon_button("appearance", "type", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = Some(Sheet::Appearance);
                        cx.notify()
                    })))
                    .child(icon_button("export", "share", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.open_export();
                        cx.notify()
                    })))
                    .child(icon_button("settings2", "settings", p, 18.).on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(0);
                        cx.notify()
                    }))),
            )
            .child(
                list(self.list.clone(), cx.processor(|this, ix, window, cx| this.render_para(ix, window, cx)))
                    .flex_1()
                    .pt_4(),
            )
            .when_some(self.export_summary(), |d, s| d.child(self.render_export_pill(s, p, cx)))
            .child(self.render_player(p, cx))
    }

    fn reading_font(&self) -> SharedString {
        let f = self.settings.font.as_str();
        if theme::READING_FONTS.contains(&f) {
            SharedString::from(f.to_string())
        } else {
            "Noto Sans Myanmar".into()
        }
    }

    /// Greedy line filling over ICU break points with real shaped widths
    /// (GPUI's own wrapper can split a Burmese cluster; plan §0 B1).
    fn layout_lines(
        text: &str,
        breaks: &[usize],
        font: &Font,
        size: Pixels,
        width: Pixels,
        window: &mut Window,
    ) -> Vec<Range<usize>> {
        let measure = |r: Range<usize>, window: &mut Window| -> Pixels {
            let run = TextRun {
                len: r.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(SharedString::from(text[r].to_string()), size, &[run], None).width
        };
        let mut lines = Vec::new();
        let mut line_start = 0;
        let mut last_ok = 0;
        for &b in breaks.iter().filter(|&&b| b > 0) {
            let end = line_start + text[line_start..b].trim_end().len();
            if last_ok > line_start && measure(line_start..end, window) > width {
                lines.push(line_start..last_ok);
                line_start = last_ok;
            }
            last_ok = b;
        }
        if line_start < text.len() {
            lines.push(line_start..text.len());
        }
        lines
    }

    fn render_para(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let Some(para) = self.paras.get(ix) else { return div().into_any_element() };
        let heading = para.heading;
        let base = self.settings.font_size.clamp(12, 48) as f32;
        let size = px(if heading { base * 1.4 } else { base });
        let family = self.reading_font();
        let mut f = font(family.clone());
        if heading {
            f.weight = FontWeight::BOLD;
        }
        let margin = theme::margin(&self.settings.margins);
        let column = (window.viewport_size().width - px(2. * margin)).min(px(860.)).max(px(200.));
        let stale = para
            .lines
            .as_ref()
            .is_none_or(|(w, s, fam, _)| (*w - column).abs() > px(0.5) || *s != size || *fam != family);
        if stale {
            let lines = Self::layout_lines(&para.text, &para.breaks, &f, size, column, window);
            self.paras[ix].lines = Some((column, size, family.clone(), lines));
        }
        let para = &self.paras[ix];
        let lines = para.lines.as_ref().map(|(_, _, _, l)| l.clone()).unwrap_or_default();
        let current = self.current;
        let highlight = HighlightStyle { background_color: Some(p.highlight), ..Default::default() };
        let marked: Vec<(usize, gpui::Hsla)> = self
            .record()
            .map(|r| {
                r.bookmarks
                    .iter()
                    .filter(|b| b.chapter == self.chapter && !b.color.is_empty())
                    .map(|b| (b.segment, p.mark_yellow))
                    .collect()
            })
            .unwrap_or_default();
        let dim = self.settings.dim_rest && current.is_some();
        let line_height = size * self.settings.line_height.clamp(1.2, 3.0) as f32;
        let entity = cx.entity();
        let mut col = div()
            .w(column)
            .mx_auto()
            .pb(size * self.settings.paragraph_spacing.clamp(0.0, 3.0) as f32)
            .text_size(size)
            .font_family(family)
            .when(heading, |d| d.font_weight(FontWeight::BOLD).pt(px(12.)))
            .line_height(line_height)
            .whitespace_nowrap()
            .flex()
            .flex_col();
        for (ln, line) in lines.iter().enumerate() {
            let mut clicks = Vec::new();
            let mut globals = Vec::new();
            let mut highs = Vec::new();
            for (g, r) in &para.segs {
                let a = r.start.max(line.start);
                let b = r.end.min(line.end);
                if a < b {
                    let local = a - line.start..b - line.start;
                    if Some(*g) == current {
                        highs.push((local.clone(), highlight));
                    } else if let Some((_, c)) = marked.iter().find(|(s, _)| s == g) {
                        highs
                            .push((local.clone(), HighlightStyle { background_color: Some(*c), ..Default::default() }));
                    } else if dim {
                        highs.push((local.clone(), HighlightStyle { color: Some(p.muted), ..Default::default() }));
                    }
                    clicks.push(local);
                    globals.push(*g);
                }
            }
            let text = SharedString::from(para.text[line.clone()].to_string());
            let entity = entity.clone();
            let id = ElementId::NamedInteger("line".into(), (ix * 10_000 + ln) as u64);
            col = col.child(InteractiveText::new(id, StyledText::new(text).with_highlights(highs)).on_click(
                clicks,
                move |i, _w, cx| {
                    let seg = globals[i];
                    entity.update(cx, |this, cx| this.read_from(seg, cx));
                },
            ));
        }
        div().w_full().child(col).into_any_element()
    }

    fn render_player(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.reader.is_playing();
        let (elapsed, total) = self.elapsed_total();
        let rate = self.player.rate();
        let status = match &self.model_state {
            ModelState::Loading(m) => m.clone(),
            ModelState::Error(e) => tf("Model error: %1", &[e]),
            _ if self.reader.is_buffering() => t("Preparing audio…"),
            _ if !self.reader.error().is_empty() => self.reader.error(),
            _ => String::new(),
        };
        let voice = self.current_voice().map(|v| v.name).unwrap_or_else(|| t("No voice"));
        let model = sarphat_core::models::get(&self.settings.model_id).map(|s| s.display_name).unwrap_or("");
        let sleep = match (self.sleep_deadline, self.sleep_end_of_chapter) {
            (_, true) => t("End of chapter"),
            (Some(d), _) => fmt_time(d.saturating_duration_since(std::time::Instant::now()).as_secs_f64()),
            _ => String::new(),
        };
        let frac = if total > 0.0 { elapsed / total } else { 0.0 };
        let follow = self.follow;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_5()
            .pt_2()
            .pb_3()
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(progress_bar(frac, p, 3.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(p.muted)
                    .child(fmt_time(elapsed / rate.max(0.1)))
                    .child(
                        div()
                            .text_color(if matches!(self.model_state, ModelState::Error(_)) {
                                p.danger
                            } else {
                                p.muted
                            })
                            .child(status),
                    )
                    .child(format!("-{}", fmt_time((total - elapsed).max(0.0) / rate.max(0.1)))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("voice-button")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.surface2))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sheet = Some(Sheet::Voice);
                                cx.notify()
                            }))
                            .child(icon("speech", 16., p.accent))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(13.)).child(voice))
                                    .child(muted(model, p)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        icon_button("prev-ch", "skip-back", p, 16.)
                            .on_click(cx.listener(|this, _, _, cx| this.next_chapter(-1, cx))),
                    )
                    .child(
                        icon_button("back15", "rotate-ccw", p, 18.)
                            .on_click(cx.listener(|this, _, _, _| this.reader.skip_seconds(-15.0))),
                    )
                    .child(
                        div()
                            .id("play")
                            .size(px(44.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(p.accent)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(|this, _, _, cx| this.play_pause(cx)))
                            .child(icon(if playing { "pause" } else { "play" }, 20., p.accent_text)),
                    )
                    .child(
                        icon_button("fwd15", "rotate-cw", p, 18.)
                            .on_click(cx.listener(|this, _, _, _| this.reader.skip_seconds(15.0))),
                    )
                    .child(
                        icon_button("next-ch", "skip-forward", p, 16.)
                            .on_click(cx.listener(|this, _, _, cx| this.next_chapter(1, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        button("speed-down", "−", p, false)
                            .on_click(cx.listener(move |this, _, _, cx| this.set_speed(rate - 0.05, cx))),
                    )
                    .child(
                        div()
                            .id("speed")
                            .w(px(52.))
                            .flex()
                            .justify_center()
                            .text_size(px(13.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let steps = [0.75, 1.0, 1.25, 1.5, 2.0];
                                let next = steps.iter().copied().find(|s| *s > rate + 1e-3).unwrap_or(steps[0]);
                                this.set_speed(next, cx)
                            }))
                            .child(format!("{rate:.2}×")),
                    )
                    .child(
                        button("speed-up", "+", p, false)
                            .on_click(cx.listener(move |this, _, _, cx| this.set_speed(rate + 0.05, cx))),
                    )
                    .child(
                        icon_button("sleep", "moon", p, 16.)
                            .when(!sleep.is_empty(), |d| d.child(div().text_size(px(11.)).child(sleep)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                // off → 15 → 30 → 60 → end of chapter → off
                                let next = match (this.sleep_deadline.is_some(), this.sleep_end_of_chapter) {
                                    (_, true) => 0,
                                    (false, false) => 15,
                                    (true, _) => {
                                        let left = this
                                            .sleep_deadline
                                            .map(|d| d.saturating_duration_since(std::time::Instant::now()).as_secs())
                                            .unwrap_or(0);
                                        if left > 30 * 60 {
                                            -1
                                        } else if left > 15 * 60 {
                                            60
                                        } else {
                                            30
                                        }
                                    }
                                };
                                this.set_sleep(next);
                                this.show_toast(match next {
                                    0 => t("Sleep timer off."),
                                    -1 => t("Sleep at the end of this chapter."),
                                    m => tf("Sleep in %1 minutes.", &[&m.to_string()]),
                                });
                                cx.notify()
                            })),
                    )
                    .child(icon_button("follow", if follow { "pin" } else { "pin-off" }, p, 16.).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.follow = !this.follow;
                            this.settings.follow_along = this.follow;
                            this.save_settings();
                            if this.follow {
                                let c = this.current;
                                this.set_current(c);
                            }
                            cx.notify()
                        }),
                    )),
            )
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
    }
}

/// UI text: the platform UI font, with the bundled Myanmar fonts as
/// fallbacks for Burmese (like the Python app's font list).
fn ui_font() -> gpui::Font {
    let family = if cfg!(target_os = "macos") { ".SystemUIFont" } else { "Noto Sans Myanmar" };
    gpui::Font {
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec!["Noto Sans Myanmar".into(), "Padauk".into()])),
        ..font(family)
    }
}
