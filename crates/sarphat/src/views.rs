//! Root view, library page, reader page and player bar.

use crate::app::*;
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::widgets::*;
use gpui::{
    div, font, list, prelude::*, px, relative, AnyElement, Context, ElementId, ExternalPaths, Font, FontWeight,
    HighlightStyle, InteractiveText, MouseButton, Pixels, SharedString, StyledText, TextRun, Window,
};
use std::ops::Range;

impl Render for SarphatApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        self.fullscreen = window.is_fullscreen();
        self.client_decorations =
            cfg!(target_os = "linux") && matches!(window.window_decorations(), gpui::Decorations::Client { .. });
        self.maximized = window.is_maximized();
        if !self.focus.contains_focused(window, cx) && window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let page = if self.now_playing && self.book_id.is_some() {
            self.render_now_playing(&p, window, cx)
        } else {
            match self.page {
                Page::Library => self.render_library(&p, cx).into_any_element(),
                Page::Reader => self.render_reader(&p, window, cx).into_any_element(),
            }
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
            .on_action(cx.listener(|this, _: &AddBookmark, _, cx| this.add_bookmark(cx)))
            .on_action(cx.listener(|this, _: &CloseSheet, window, cx| {
                if this.open_select.take().is_some() {
                    cx.notify();
                    return;
                }
                if this.confirm_delete.take().is_some()
                    || this.confirm_remove.take().is_some()
                    || this.menu.take().is_some()
                {
                    cx.notify();
                    return;
                }
                if this.sheet == Some(Sheet::RecordVoice) {
                    this.cancel_recording();
                }
                if this.sheet.is_none() && this.now_playing {
                    this.close_now_playing(cx);
                    return;
                }
                if this.sheet.take().is_none() && this.page == Page::Reader {
                    this.back_to_library(cx);
                }
                window.focus(&this.focus);
                cx.notify()
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.import(paths.paths().to_vec(), cx)))
            .child(page)
            .when_some(self.sheet, |d, s| d.child(self.render_sheet(s, &p, window, cx)))
            .when_some(self.menu.clone(), |d, m| d.child(self.render_menu(m, &p, cx)))
            .when_some(self.confirm_remove.clone(), |d, id| d.child(self.render_confirm_remove(id, &p, cx)))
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

    /// Minimise / maximise / close, for when the system draws no title bar
    /// (Linux with client-side decorations). Sits at the right end of a top bar.
    pub(crate) fn window_buttons(&self, p: &Palette, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.client_decorations {
            return None;
        }
        let danger = gpui::rgb(0xE5_48_4D);
        let button = |id: &'static str, name: &str| {
            icon_button(id, name, p, 14.)
                // Keep a click on a button from starting a window drag.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .ml(px(8.))
                .child(button("win-min", "minus").on_click(|_, window, _| window.minimize_window()))
                .child(
                    button("win-max", if self.maximized { "copy" } else { "square" })
                        .on_click(|_, window, _| window.zoom_window()),
                )
                .child(
                    button("win-close", "x")
                        .hover(move |s| s.bg(danger))
                        .on_click(cx.listener(|this, _, window, _| this.close_window(window))),
                ),
        )
    }

    fn render_library(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let books = self.books();
        let filtered = !self.query.is_empty() || self.lib_filter != "all";
        let show_continue = !filtered && self.lib_grid;
        let cont = if show_continue { self.continue_books() } else { Vec::new() };

        // ---- toolbar ----
        const SORTS: [&str; 4] = ["recent", "title", "author", "added"];
        let sort = self.select(
            "lib-sort",
            vec![t("Recent"), t("Title"), t("Author"), t("Added")],
            SORTS.iter().position(|s| *s == self.lib_sort),
            130.,
            36.,
            true,
            p,
            cx,
            |this, i, cx| {
                this.lib_sort = SORTS[i];
                cx.notify()
            },
        );
        let grid_view = self.lib_grid;
        let toolbar = titlebar(div())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(60.))
            .pl(px(24. + self.lights_inset()))
            .pr(px(16.))
            .child(h_title(t("Library"), 22.))
            .child(div().flex_1())
            .when_some(self.export_summary(), |d, s| d.child(self.export_chip(s, p, cx)))
            .child(
                div()
                    .w(px(240.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .bg(p.bg)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(13.))
                    .child(icon("search", 14., p.muted))
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .child(sort)
            .child(icon_button("lib-view", if grid_view { "list" } else { "layout-grid" }, p, 16.).on_click(
                cx.listener(|this, _, _, cx| {
                    this.lib_grid = !this.lib_grid;
                    cx.notify()
                }),
            ))
            .child(icon_button("lib-settings", "settings", p, 16.).on_click(cx.listener(|this, _, _, cx| {
                this.open_settings(0);
                cx.notify()
            })))
            .child(
                pill("lib-add", t("Add books"), Some("plus"), Btn::Primary, false, p)
                    .on_click(cx.listener(|this, _, _, cx| this.import_dialog(cx))),
            )
            .children(self.window_buttons(p, cx));

        // ---- filters ----
        let mut filters = div().flex().flex_none().gap(px(6.)).px(px(24.)).pt(px(4.)).pb(px(16.));
        for (key, label) in
            [("all", t("All")), ("reading", t("Reading")), ("finished", t("Finished")), ("exported", t("Exported"))]
        {
            let on = self.lib_filter == key;
            let hover = p.surface;
            filters = filters.child(
                div()
                    .id(eid("filter", key))
                    .h(px(30.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.surface2).font_weight(FontWeight::SEMIBOLD))
                    .when(!on, |d| d.text_color(p.muted).hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.lib_filter = key;
                        cx.notify()
                    }))
                    .child(label),
            );
        }

        // ---- content ----
        let mut body = div().flex().flex_col().gap(px(16.)).pb(px(32.));
        if self.importing {
            body = body.child(muted(t("Importing…"), p).px(px(24.)));
        }
        if !cont.is_empty() {
            let mut row = div().flex().flex_wrap().gap(px(16.));
            for b in &cont {
                let (id, id2) = (b.id.clone(), b.id.clone());
                let chapter = b.chapter_titles.get(b.last_chapter).cloned().unwrap_or_default();
                row = row.child(
                    div()
                        .w(px(400.))
                        .h(px(150.))
                        .flex()
                        .gap(px(14.))
                        .p(px(12.))
                        .pr(px(16.))
                        .rounded(px(10.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .child(cover(self.covers.get(&b.id).cloned().flatten(), &b.title, 84., 126., p))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_clamp(2)
                                        .child(b.title.clone()),
                                )
                                .child(muted(chapter, p).text_size(px(13.)).truncate())
                                .child(muted(format!("{}%", (b.progress() * 100.).round()), p).text_size(px(13.)))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(
                                            pill(
                                                eid("resume", &b.id),
                                                t("Resume listening"),
                                                Some("play"),
                                                Btn::Primary,
                                                false,
                                                p,
                                            )
                                            .flex_1()
                                            .min_w_0()
                                            .on_click(cx.listener(move |this, _, _, cx| this.open_book(&id, true, cx))),
                                        )
                                        .child(
                                            pill(eid("open", &b.id), t("Open"), None, Btn::Default, false, p).on_click(
                                                cx.listener(move |this, _, _, cx| this.open_book(&id2, false, cx)),
                                            ),
                                        ),
                                ),
                        ),
                );
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .px(px(24.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child(t("Continue")),
                    )
                    .child(row),
            );
        }
        if !books.is_empty() && self.lib_grid {
            let mut grid = div().flex().flex_wrap().gap(px(22.)).px(px(24.));
            for b in &books {
                let id = b.id.clone();
                let mid = b.id.clone();
                let progress = b.progress();
                let exported = !b.exported.is_empty();
                grid = grid.child(
                    div()
                        .id(eid("book", &b.id))
                        .group("book")
                        .w(px(150.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.open_book(&id, false, cx)))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.menu = Some(Menu::Book(mid.clone(), ev.position));
                                cx.notify()
                            }),
                        )
                        .child(
                            cover(self.covers.get(&b.id).cloned().flatten(), &b.title, 150., 210., p)
                                .group_hover("book", |s| s.border_color(p.accent))
                                .when(progress > 0.0, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .right(px(6.))
                                            .bottom(px(6.))
                                            .px(px(6.))
                                            .h(px(20.))
                                            .flex()
                                            .items_center()
                                            .rounded(px(10.))
                                            .bg(gpui::black().opacity(0.62))
                                            .text_color(gpui::white())
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(if b.finished {
                                                "✓".to_string()
                                            } else {
                                                format!("{}%", (progress * 100.).round())
                                            }),
                                    )
                                })
                                .when(exported, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .left(px(6.))
                                            .top(px(6.))
                                            .size(px(24.))
                                            .rounded_full()
                                            .bg(p.accent)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(icon("headphones", 13., p.accent_text)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .line_clamp(2)
                                .child(b.title.clone()),
                        )
                        .child(muted(b.author.clone(), p).truncate()),
                );
            }
            body = body.child(grid);
        }
        if !books.is_empty() && !self.lib_grid {
            let head = |s: String| div().text_size(px(13.)).text_color(p.muted).child(s);
            let mut list = div().flex().flex_col().px(px(24.)).child(
                div()
                    .flex()
                    .gap_2()
                    .h(px(32.))
                    .items_center()
                    .px(px(6.))
                    .child(head(t("Title")).flex_1())
                    .child(head(t("Author")).w(px(220.)))
                    .child(head(t("Progress")).w(px(80.)))
                    .child(head(t("Last opened")).w(px(140.))),
            );
            for b in &books {
                let id = b.id.clone();
                let mid = b.id.clone();
                let hover = p.surface;
                let opened = if b.last_opened > 0.0 { fmt_date(b.last_opened) } else { "—".into() };
                list = list.child(
                    div()
                        .id(eid("row", &b.id))
                        .flex()
                        .gap_2()
                        .items_center()
                        .h(px(40.))
                        .px(px(6.))
                        .rounded(px(6.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_book(&id, false, cx)))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.menu = Some(Menu::Book(mid.clone(), ev.position));
                                cx.notify()
                            }),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(b.title.clone()))
                        .child(div().w(px(220.)).truncate().child(b.author.clone()))
                        .child(div().w(px(80.)).child(format!("{}%", (b.progress() * 100.).round())))
                        .child(div().w(px(140.)).child(opened)),
                );
            }
            body = body.child(list);
        }
        if books.is_empty() {
            let (title, sub) = if !self.query.is_empty() {
                (tf("No books match “%1”", &[&self.query]), t("Try a different title or author."))
            } else {
                match self.lib_filter {
                    "reading" => (t("No books in progress"), t("Books you have started listening to appear here.")),
                    "finished" => (t("No finished books"), t("Books you finish, or mark as finished, appear here.")),
                    "exported" => (t("No exported books"), t("Books you export to MP3 appear here.")),
                    _ => (
                        t("Drop an EPUB here"),
                        t("Books you add are copied into your library and read aloud in Burmese."),
                    ),
                }
            };
            let action = if filtered {
                pill(
                    "empty-reset",
                    if self.query.is_empty() { t("Show all books") } else { t("Clear search") },
                    None,
                    Btn::Default,
                    false,
                    p,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lib_filter = "all";
                    this.query.clear();
                    this.search.update(cx, |i, cx| i.set_text("", cx));
                    cx.notify()
                }))
            } else {
                pill("empty-add", t("Add books"), Some("plus"), Btn::Primary, false, p)
                    .on_click(cx.listener(|this, _, _, cx| this.import_dialog(cx)))
            };
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .pt(px(80.))
                    .child(icon("book-open", 72., p.muted))
                    .child(div().text_size(px(20.)).child(title))
                    .child(div().text_size(px(13.)).text_color(p.muted).child(sub))
                    .child(action),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(filters)
            .child(div().id("library-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
            .when(self.book_id.is_some() && self.audio_active(), |d| {
                d.child(self.render_player(p, cx))
            })
    }

    /// Export status in a toolbar: progress and count; click for Pause · Cancel · Show folder.
    pub fn export_chip(
        &self,
        (frac, text, paused): (f64, String, bool),
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hover = p.surface2;
        div()
            .id("export-chip")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .pl(px(10.))
            .pr(px(14.))
            .max_w(px(360.))
            .rounded(px(17.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = if this.menu == Some(Menu::Export) { None } else { Some(Menu::Export) };
                cx.notify()
            }))
            .child(icon(if paused { "pause" } else { "arrow-down-to-line" }, 14., p.accent))
            .child(div().w(px(36.)).flex_none().child(progress_bar(frac, p, 4.)))
            .child(div().min_w_0().truncate().text_size(px(12.)).child(format!("{}% · {text}", (frac * 100.).round())))
    }

    // ================================================================
    // Reader
    // ================================================================

    fn render_reader(&mut self, p: &Palette, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rec = self.record();
        let title = rec.as_ref().map(|r| r.title.clone()).unwrap_or_default();
        let chapter_title =
            self.book.as_ref().and_then(|b| b.chapters.get(self.chapter)).map(|c| c.title.clone()).unwrap_or_default();
        // Both sides share the width, so the title sits at the true centre.
        let side = |d: gpui::Div| d.flex_1().flex_basis(px(0.)).min_w_0().flex().items_center().gap(px(4.));
        let top = titlebar(div())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(62.))
            .pl(px(10. + self.lights_inset()))
            .pr(px(10.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.border)
            .child(
                side(div())
                    .child(
                        icon_button("back", "arrow-left", p, 16.)
                            .on_click(cx.listener(|this, _, _, cx| this.back_to_library(cx))),
                    )
                    .child(icon_button("contents", "list", p, 16.).on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = if this.sheet == Some(Sheet::Contents) { None } else { Some(Sheet::Contents) };
                        cx.notify()
                    }))),
            )
            .child(div().flex_none().w(relative(0.42)))
            // Centred on the whole bar, not between the sides (the left side
            // also makes room for the window buttons).
            .child(
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .w(relative(0.42))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(muted(chapter_title, p).max_w_full().truncate()),
                ),
            )
            .child(
                side(div())
                    .justify_end()
                    .when_some(self.export_summary(), |d, s| d.child(self.export_chip(s, p, cx)))
                    .child(icon_button("appearance", "type", p, 16.).on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = if this.sheet == Some(Sheet::Appearance) { None } else { Some(Sheet::Appearance) };
                        cx.notify()
                    })))
                    .child(icon_button("voice-top", "speech", p, 16.).on_click(cx.listener(|this, _, _, cx| {
                        this.voice_from_top = true;
                        this.sheet = if this.sheet == Some(Sheet::Voice) { None } else { Some(Sheet::Voice) };
                        cx.notify()
                    })))
                    .child(icon_button("export", "share", p, 16.).on_click(cx.listener(|this, _, _, cx| {
                        this.open_export();
                        cx.notify()
                    })))
                    .child(
                        icon_button("bookmark", "bookmark-plus", p, 16.)
                            .on_click(cx.listener(|this, _, _, cx| this.add_bookmark(cx))),
                    ),
            )
            .children(self.window_buttons(p, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(top)
            .child(
                list(self.list.clone(), cx.processor(|this, ix, window, cx| this.render_para(ix, window, cx)))
                    .flex_1()
                    .pt_4(),
            )
            .child(self.render_book_progress(rec.as_ref(), p))
            .child(self.render_player(p, cx))
    }

    /// Book progress with chapter ticks, and the chapter's time left.
    fn render_book_progress(&self, rec: Option<&sarphat_core::BookRecord>, p: &Palette) -> impl IntoElement {
        let chars: Vec<f64> = rec.map(|r| r.chapter_chars.iter().map(|c| *c as f64).collect()).unwrap_or_default();
        let total: f64 = chars.iter().sum::<f64>().max(1.0);
        let (e, t_) = self.elapsed_total();
        let in_chapter = if t_ > 0.0 { e / t_ } else { 0.0 };
        let before: f64 = chars.iter().take(self.chapter).sum();
        let here = chars.get(self.chapter).copied().unwrap_or(0.0);
        let frac = ((before + here * in_chapter) / total).clamp(0.0, 1.0);
        let n = rec.map(|r| r.chapter_titles.len()).unwrap_or(0);
        let left = (t_ - e).max(0.0) / self.player.rate().max(0.1);
        let mut track = div()
            .relative()
            .h(px(3.))
            .rounded(px(1.5))
            .bg(p.surface2)
            .child(div().h_full().rounded(px(1.5)).bg(p.accent).w(relative(frac as f32)));
        let mut acc = 0.0;
        for c in chars.iter().take(chars.len().saturating_sub(1)) {
            acc += c;
            track = track.child(
                div().absolute().top(px(-2.)).left(relative((acc / total) as f32)).w(px(2.)).h(px(7.)).bg(p.border),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .h(px(36.))
            .px(px(24.))
            .pt(px(6.))
            .child(div().w_full().child(track))
            .child(
                muted(
                    tf(
                        "Chapter %1 of %2 · %3 left in chapter",
                        &[&(self.chapter + 1).to_string(), &n.to_string(), &fmt_long(left)],
                    ),
                    p,
                )
                .text_size(px(11.)),
            )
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
    pub(crate) fn layout_lines(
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
        // Last break at a space: Burmese separates phrases with spaces, so
        // breaking there reads better than mid-phrase, if the line stays full.
        let mut last_space = 0;
        let trimmed = |a: usize, b: usize| a + text[a..b].trim_end().len();
        for &b in breaks.iter().filter(|&&b| b > 0) {
            let end = trimmed(line_start, b);
            if last_ok > line_start && measure(line_start..end, window) > width {
                let cut = if last_space > line_start
                    && last_space < last_ok
                    && measure(line_start..trimmed(line_start, last_space), window) >= width * 0.8
                {
                    last_space
                } else {
                    last_ok
                };
                lines.push(line_start..cut);
                line_start = cut;
                // Re-check the carried-over text against the new line.
                if cut < last_ok && measure(line_start..end, window) > width {
                    lines.push(line_start..last_ok);
                    line_start = last_ok;
                }
            }
            last_ok = b;
            if text[..b].ends_with(char::is_whitespace) {
                last_space = b;
            }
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

    /// The player bar (QML `MiniPlayer`): book and sentence on the left,
    /// transport and scrubber in the centre, speed, voice, sleep and follow on the right.
    fn render_player(&mut self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (_, total) = self.elapsed_total();
        let error = match &self.model_state {
            ModelState::Error(e) => Some(tf("Model error: %1", &[e])),
            _ if !self.reader.error().is_empty() => Some(self.reader.error()),
            _ => None,
        };
        let status = match &self.model_state {
            ModelState::Loading(m) => Some(m.clone()),
            _ if self.reader.is_buffering() => Some(t("Preparing audio…")),
            _ => None,
        };
        let line = error
            .clone()
            .or(status)
            .or_else(|| self.current_sentence())
            .unwrap_or_else(|| t("Press play or click a sentence to listen"));
        let rec = self.record();
        let book_title = rec.as_ref().map(|r| r.title.clone()).unwrap_or_default();
        let chapter_title = rec.as_ref().and_then(|r| r.chapter_titles.get(self.chapter).cloned()).unwrap_or_default();
        let cover_img = self.book_id.as_ref().and_then(|id| self.covers.get(id).cloned().flatten());
        let follow = self.follow;
        let audio = total > 0.0;
        let in_reader = self.page == Page::Reader;
        let side = |d: gpui::Div| d.flex_1().flex_basis(px(0.)).min_w_0().flex().items_center();
        let checked = p.surface2;

        let left = side(div())
            .id("player-book")
            .gap(px(10.))
            .when(!in_reader, |d| {
                d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    if this.book_id.is_some() {
                        this.page = Page::Reader;
                        cx.notify()
                    }
                }))
            })
            .child(cover(cover_img, &book_title, 40., 56., p))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).truncate().child(chapter_title))
                    .child(
                        div()
                            .text_size(px(12.))
                            .truncate()
                            .text_color(if error.is_some() { p.danger } else { p.muted })
                            .child(line),
                    )
                    .when(error.is_some(), |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .pt(px(2.))
                                .child(pill("retry", t("Retry"), None, Btn::Default, true, p).h(px(24.)).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        let n = this.current.unwrap_or(this.pending_segment);
                                        this.read_from(n, cx)
                                    }),
                                ))
                                .when(self.settings.model_id != "nara-mini-v1", |d| {
                                    d.child(
                                        pill("to-nara", t("Switch to Nara"), None, Btn::Default, true, p)
                                            .h(px(24.))
                                            .on_click(cx.listener(|this, _, _, cx| this.set_model("nara-mini-v1", cx))),
                                    )
                                }),
                        )
                    }),
            );

        let center = div()
            .flex_none()
            .w(relative(0.36))
            .min_w(px(260.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(self.transport(p, false, cx))
            .when(audio, |d| d.child(self.scrubber(p)));

        let right = side(div())
            .justify_end()
            .gap(px(4.))
            .child(self.player_actions(p, cx))
            .child(icon_button("follow", "scroll-text", p, 16.).when(follow, |d| d.bg(checked)).on_click(cx.listener(
                |this, _, _, cx| {
                    this.follow = !this.follow;
                    this.settings.follow_along = this.follow;
                    this.save_settings();
                    if this.follow {
                        let c = this.current;
                        this.set_current(c);
                    }
                    this.show_toast(if this.follow { t("Follow along: on") } else { t("Follow along: off") });
                    cx.notify()
                },
            )))
            .child(
                icon_button("now-playing", "maximize-2", p, 16.)
                    .on_click(cx.listener(|this, _, _, cx| this.open_now_playing(cx))),
            );

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .h(px(if audio { 92. } else { 72. }))
            .px(px(16.))
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(left)
            .child(center)
            .child(right)
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
    }

    /// Previous / −15 s / play / +15 s / next; `big` for the Now playing view.
    pub fn transport(&self, p: &Palette, big: bool, cx: &mut Context<Self>) -> gpui::Div {
        let playing = self.reader.is_playing();
        let busy = self.reader.is_buffering() || matches!(self.model_state, ModelState::Loading(_));
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(if big { 18. } else { 6. }))
            .child(
                icon_button("prev-sent", "skip-back", p, 16.)
                    .on_click(cx.listener(|this, _, _, _| this.reader.previous())),
            )
            .child(
                icon_button("back15", "rotate-ccw", p, 16.)
                    .on_click(cx.listener(|this, _, _, _| this.reader.skip_seconds(-15.0))),
            )
            .child(
                div()
                    .id("play")
                    .size(px(if big { 64. } else { 46. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(p.accent)
                    .when(busy, |d| d.opacity(0.6))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .on_click(cx.listener(|this, _, _, cx| this.play_pause(cx)))
                    .child(icon(if playing { "pause" } else { "play" }, 18., p.accent_text)),
            )
            .child(
                icon_button("fwd15", "rotate-cw", p, 16.)
                    .on_click(cx.listener(|this, _, _, _| this.reader.skip_seconds(15.0))),
            )
            .child(
                icon_button("next-sent", "skip-forward", p, 16.)
                    .on_click(cx.listener(|this, _, _, _| this.reader.next())),
            )
    }

    /// Elapsed time, chapter progress (with the generated part) and time left.
    pub fn scrubber(&self, p: &Palette) -> gpui::Div {
        let (elapsed, total) = self.elapsed_total();
        let rate = self.player.rate();
        let frac = if total > 0.0 { elapsed / total } else { 0.0 };
        let ready_frac = {
            let states = self.reader.segment_states();
            let n = states.len().max(1);
            states.iter().filter(|s| **s == sarphat_tts::reader::SegmentState::Ready).count() as f64 / n as f64
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .text_size(px(11.))
            .text_color(p.muted)
            .child(fmt_time(elapsed / rate.max(0.1)))
            .child(
                div()
                    .flex_1()
                    .relative()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(p.surface2)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .rounded(px(2.))
                            .bg(p.accent.opacity(0.28))
                            .w(relative(ready_frac as f32)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .rounded(px(2.))
                            .bg(p.accent)
                            .w(relative(frac.clamp(0.0, 1.0) as f32)),
                    ),
            )
            .child(format!("-{}", fmt_time((total - elapsed).max(0.0) / rate.max(0.1))))
    }

    /// Speed, voice and sleep-timer buttons.
    pub fn player_actions(&self, p: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.speed_button(p, cx))
            .child(self.voice_button(p, cx))
            .child(self.sleep_button(p, cx))
    }

    pub fn speed_button(&self, p: &Palette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let rate = self.player.rate();
        let checked = p.surface2;
        let speed_label = format!("{}×", format!("{rate:.2}").trim_end_matches('0').trim_end_matches('.'));
        div()
            .id("speed")
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .text_size(px(13.))
            .cursor_pointer()
            .when(self.menu == Some(Menu::Speed), |d| d.bg(checked))
            .hover(move |s| s.bg(checked))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = if this.menu == Some(Menu::Speed) { None } else { Some(Menu::Speed) };
                cx.notify()
            }))
            .child(speed_label)
    }

    pub fn voice_button(&self, p: &Palette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let voice = self.current_voice().map(|v| v.name).unwrap_or_else(|| t("No voice"));
        let checked = p.surface2;
        div()
            .id("voice-button")
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .rounded(px(6.))
            .text_size(px(13.))
            .cursor_pointer()
            .when(self.sheet == Some(Sheet::Voice), |d| d.bg(checked))
            .hover(move |s| s.bg(checked))
            .on_click(cx.listener(|this, _, _, cx| {
                this.voice_from_top = false;
                this.sheet = if this.sheet == Some(Sheet::Voice) { None } else { Some(Sheet::Voice) };
                cx.notify()
            }))
            .child(icon("speech", 16., p.text))
            .child(div().truncate().child(voice))
    }

    pub fn sleep_button(&self, p: &Palette, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let sleep_on = self.sleep_deadline.is_some() || self.sleep_end_of_chapter;
        let sleep_text = match (self.sleep_deadline, self.sleep_end_of_chapter) {
            (_, true) => t("End of chapter"),
            (Some(d), _) => fmt_time(d.saturating_duration_since(std::time::Instant::now()).as_secs_f64()),
            _ => String::new(),
        };
        let checked = p.surface2;
        div()
            .id("sleep")
            .h(px(34.))
            .min_w(px(34.))
            .px(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .rounded(px(6.))
            .text_size(px(12.))
            .cursor_pointer()
            .when(sleep_on, |d| d.bg(checked))
            .hover(move |s| s.bg(checked))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = if this.menu == Some(Menu::Sleep) { None } else { Some(Menu::Sleep) };
                cx.notify()
            }))
            .child(icon("moon", 16., p.text))
            .when(!sleep_text.is_empty(), |d| d.child(sleep_text))
    }

    /// The open drop-down menu (speed, sleep timer, export, book).
    pub fn render_menu(&mut self, m: Menu, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let close = move |_: &mut Window, cx: &mut gpui::App| {
            entity.update(cx, |this, cx| {
                this.menu = None;
                cx.notify()
            })
        };
        let bar =
            if self.player.is_active() || self.reader.is_generating() || self.page == Page::Reader { 100. } else { 8. };
        let mut items = div().flex().flex_col();
        let (anchor, width) = match &m {
            Menu::Speed => {
                let rate = self.player.rate();
                let slider =
                    self.slider("speed-menu", rate, 0.5, 3.0, 0.05, p, cx, |this, v, cx| this.set_speed(v, cx));
                items = items.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(8.))
                        .child(slider)
                        .child(muted(format!("{rate:.2}×"), p).w(px(40.)).flex().justify_end()),
                );
                items = items.child(menu_separator(p));
                for v in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
                    items = items.child(
                        menu_item(
                            eid("speed", (v * 100.) as i32),
                            format!("{v:.2}×"),
                            (rate - v).abs() < 0.01,
                            false,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.set_speed(v, cx)
                        })),
                    );
                }
                (Anchor::BottomRight(bar, 16.), 240.)
            }
            Menu::Sleep => {
                let cur_end = self.sleep_end_of_chapter;
                let off = self.sleep_deadline.is_none() && !cur_end;
                for (mins, label) in [
                    (0i64, t("Off")),
                    (15, t("15 minutes")),
                    (30, t("30 minutes")),
                    (45, t("45 minutes")),
                    (60, t("60 minutes")),
                    (-1, t("End of chapter")),
                ] {
                    let on = match mins {
                        0 => off,
                        -1 => cur_end,
                        _ => false,
                    };
                    items = items.child(menu_item(eid("sleep", mins), label, on, false, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.menu = None;
                            this.set_sleep(mins);
                            cx.notify()
                        },
                    )));
                }
                (Anchor::BottomRight(bar, 60.), 200.)
            }
            Menu::Export => {
                let paused = self.exporter.is_paused();
                items = items
                    .child(
                        menu_item("ex-pause", if paused { t("Resume") } else { t("Pause") }, false, false, p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.menu = None;
                                if this.exporter.is_paused() {
                                    this.exporter.resume()
                                } else {
                                    this.exporter.pause()
                                }
                                cx.notify()
                            }),
                        ),
                    )
                    .child(menu_item("ex-cancel", t("Cancel"), false, true, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu = None;
                            this.exporter.cancel(None);
                            cx.notify()
                        },
                    )))
                    .child(menu_separator(p))
                    .child(menu_item("ex-show", t("Show folder"), false, false, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu = None;
                            let f = this.export_form.folder.clone();
                            this.reveal(&f, cx)
                        },
                    )));
                (Anchor::TopRight(60., 16.), 200.)
            }
            Menu::Book(id, pos) => {
                let finished = self.library.lock().ok().and_then(|l| l.record(id).map(|r| r.finished)).unwrap_or(false);
                let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id.clone());
                items = items
                    .child(menu_item("bm-open", t("Open"), false, false, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.menu = None;
                            this.open_book(&a, false, cx)
                        },
                    )))
                    .child(menu_item("bm-export", t("Export…"), false, false, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.menu = None;
                            this.open_export_for(&b);
                            cx.notify()
                        },
                    )))
                    .child(menu_item("bm-folder", t("Show MP3 folder"), false, false, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu = None;
                            let f = this.export_form.folder.clone();
                            this.reveal(&f, cx)
                        },
                    )))
                    .child(
                        menu_item(
                            "bm-finish",
                            if finished { t("Mark as unread") } else { t("Mark as finished") },
                            false,
                            false,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.set_finished(&c, !finished, cx)
                        })),
                    )
                    .child(menu_separator(p))
                    .child(menu_item("bm-remove", t("Remove from library"), false, true, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.menu = None;
                            this.confirm_remove = Some(d.clone());
                            cx.notify()
                        },
                    )));
                (Anchor::At(*pos), 220.)
            }
        };
        menu_popover(anchor, width, p, items.into_any_element(), close).into_any_element()
    }

    pub fn render_confirm_remove(&mut self, id: String, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .child(h_title(t("Remove this book?"), 17.))
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(p.muted)
                    .child(t("The book's copy in your library is deleted. Exported MP3 files are kept.")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(pill("rm-cancel", t("Cancel"), None, Btn::Flat, false, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirm_remove = None;
                            cx.notify()
                        },
                    )))
                    .child(
                        pill("rm-ok", t("Remove"), Some("trash-2"), Btn::Primary, false, p)
                            .bg(p.danger)
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.confirm_remove = None;
                                this.remove_book(&id, cx)
                            })),
                    ),
            );
        modal(380., None, p, body.into_any_element(), move |_, cx| {
            entity.update(cx, |this, cx| {
                this.confirm_remove = None;
                cx.notify()
            })
        })
        .into_any_element()
    }
}

fn h_title(s: impl Into<SharedString>, size: f32) -> gpui::Div {
    div().text_size(px(size)).font_weight(FontWeight::SEMIBOLD).child(s.into())
}

/// Seconds since the epoch → local short date.
fn fmt_date(ts: f64) -> String {
    let days = (ts / 86400.0).floor() as i64;
    // Civil-from-days (Howard Hinnant), UTC.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y}-{m:02}-{d:02}")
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
