//! Modal sheets: contents, voice, appearance, export, models, settings,
//! shortcuts and onboarding.

use crate::app::*;
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::widgets::*;
use gpui::{div, prelude::*, px, AnyElement, Context, ElementId, FontWeight, SharedString, Window};
use sarphat_core::models::{download, GroupMode, MODELS};
use sarphat_tts::engine::backend_available;
use sarphat_tts::VoiceKind;

fn id(prefix: &str, i: impl std::fmt::Display) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{i}")))
}

impl SarphatApp {
    pub fn render_sheet(&mut self, s: Sheet, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (title, width, body) = match s {
            Sheet::Contents => (t("Contents"), 460., self.sheet_contents(p, cx)),
            Sheet::Voice => (t("Voice"), 520., self.sheet_voice(p, cx)),
            Sheet::Appearance => (t("Appearance"), 460., self.sheet_appearance(p, cx)),
            Sheet::Export => (t("Export audiobook"), 520., self.sheet_export(p, cx)),
            Sheet::Models => (t("Voices & Models"), 620., self.sheet_models(p, cx)),
            Sheet::Settings => (t("Settings"), 520., self.sheet_settings(p, cx)),
            Sheet::Shortcuts => (t("Keyboard shortcuts"), 460., self.sheet_shortcuts(p)),
            Sheet::Onboarding => (t("Welcome to Sarphat"), 560., self.sheet_onboarding(p, cx)),
        };
        let _ = window;
        let entity = cx.entity();
        sheet(title, width, p, body, move |w, cx| {
            entity.update(cx, |this, cx| {
                if this.sheet == Some(Sheet::Onboarding) {
                    this.settings.onboarded = true;
                    this.save_settings();
                }
                this.sheet = None;
                w.focus(&this.focus);
                cx.notify()
            })
        })
        .into_any_element()
    }

    // ---- contents ---------------------------------------------------------

    fn sheet_contents(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let tabs = div()
            .flex()
            .gap_1()
            .pb_2()
            .child(seg_item("tab-ch", t("Chapters"), !self.bookmarks_tab, p).on_click(cx.listener(|this, _, _, cx| {
                this.bookmarks_tab = false;
                cx.notify()
            })))
            .child(seg_item("tab-bm", t("Bookmarks"), self.bookmarks_tab, p).on_click(cx.listener(
                |this, _, _, cx| {
                    this.bookmarks_tab = true;
                    cx.notify()
                },
            )));
        let mut list = div().flex().flex_col();
        if !self.bookmarks_tab {
            let rec = self.record();
            let titles = rec.as_ref().map(|r| r.chapter_titles.clone()).unwrap_or_default();
            let exported = rec.map(|r| r.exported).unwrap_or_default();
            for (i, title) in titles.iter().enumerate() {
                let cur = i == self.chapter;
                let done = exported.contains_key(&i.to_string());
                list = list.child(
                    div()
                        .id(id("ch", i))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py(px(7.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(cur, |d| d.bg(p.surface2).text_color(p.accent))
                        .hover(|s| s.bg(p.surface))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sheet = None;
                            let playing = this.reader.is_playing() || this.reader.is_generating();
                            this.save_position();
                            this.open_chapter(i, 0, playing, cx)
                        }))
                        .child(div().w(px(28.)).text_size(px(12.)).text_color(p.muted).child(format!("{}", i + 1)))
                        .child(div().flex_1().text_size(px(14.)).child(title.clone()))
                        .when(done, |d| d.child(icon("check", 14., p.success))),
                );
            }
        } else {
            let marks = self.record().map(|r| r.bookmarks).unwrap_or_default();
            if marks.is_empty() {
                list = list.child(muted(t("No bookmarks yet. Use the bookmark button while reading."), p));
            }
            for (i, m) in marks.iter().enumerate() {
                let (ch, seg) = (m.chapter, m.segment);
                list = list.child(
                    div()
                        .id(id("bm", i))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py(px(7.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(p.surface))
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(ch, seg, cx)))
                        .child(icon(if m.color.is_empty() { "bookmark-plus" } else { "pencil" }, 14., p.accent))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(13.)).line_clamp(2).child(m.text.clone()))
                                .child(muted(tf("Chapter %1", &[&(ch + 1).to_string()]), p)),
                        )
                        .child(icon_button(id("bm-del", i), "trash-2", p, 13.).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_bookmark(i, cx)
                            },
                        ))),
                );
            }
        }
        div().child(tabs).child(list).into_any_element()
    }

    // ---- voice ------------------------------------------------------------

    fn sheet_voice(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap_1();
        body = body.child(section_title(t("Model"), p));
        let mut models_row = div().flex().gap_1().flex_wrap();
        for spec in MODELS.iter() {
            let installed = !download::installed_backends(spec).is_empty();
            let sel = spec.id == self.settings.model_id;
            let label = if installed {
                spec.display_name.to_string()
            } else {
                format!("{} ({})", spec.display_name, t("not downloaded"))
            };
            let mid = spec.id;
            models_row = models_row.child(
                seg_item(id("model", mid), label, sel, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_model(mid, cx))),
            );
        }
        body = body.child(models_row);
        body = body.child(section_title(t("Voice"), p));
        match &self.model_state {
            ModelState::Loading(m) => body = body.child(muted(m.clone(), p)),
            ModelState::Error(e) => body = body.child(div().text_size(px(13.)).text_color(p.danger).child(e.clone())),
            ModelState::Idle => {
                body = body.child(muted(t("This model isn't downloaded yet."), p)).child(
                    button("open-models", t("Voices & Models…"), p, true).on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = Some(Sheet::Models);
                        cx.notify()
                    })),
                )
            }
            ModelState::Ready => {}
        }
        let cur = self.current_voice().map(|v| v.id);
        for v in self.voices.clone() {
            let sel = cur.as_deref() == Some(v.id.as_str());
            let vid = v.id.clone();
            let vid2 = v.id.clone();
            let vid3 = v.id.clone();
            let user = v.kind == VoiceKind::Reference && v.id.starts_with("user:");
            body = body.child(
                div()
                    .id(id("voice", &v.id))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(sel, |d| d.bg(p.surface2))
                    .hover(|s| s.bg(p.surface))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_voice(&vid, cx)))
                    .child(icon(if sel { "check" } else { "speech" }, 15., if sel { p.accent } else { p.muted }))
                    .child(div().flex_1().text_size(px(14.)).child(v.name.clone()))
                    .child(icon_button(id("preview", &v.id), "play", p, 14.).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.preview_voice(&vid2, cx)
                        },
                    )))
                    .when(user, |d| {
                        d.child(icon_button(id("rmvoice", &v.id), "trash-2", p, 14.).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_voice(&vid3, cx)
                            },
                        )))
                    }),
            );
        }
        if self.settings.model_id == "nara-mini-v1" {
            let mode = self.record().map(|r| r.english_words).unwrap_or_else(|| "spell".into());
            body = body.child(section_title(t("English words in this book"), p)).child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        seg_item("en-spell", t("Spell acronyms"), mode == "spell", p)
                            .on_click(cx.listener(|this, _, _, cx| this.set_english_words("spell", cx))),
                    )
                    .child(
                        seg_item("en-skip", t("Skip"), mode == "skip", p)
                            .on_click(cx.listener(|this, _, _, cx| this.set_english_words("skip", cx))),
                    ),
            );
        }
        if self.settings.model_id == "howard-0.6b" {
            let recording = self.recorder.as_ref().map(|r| (r.seconds(), r.level()));
            body = body
                .child(section_title(t("Add your own voice (5–15 s of clear speech)"), p))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(13.))
                        .child(self.voice_name.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .pt_2()
                        .child(
                            button("clip-file", t("Choose a file…"), p, false)
                                .on_click(cx.listener(|this, _, _, cx| this.add_voice_file(cx))),
                        )
                        .child(
                            button(
                                "clip-rec",
                                if recording.is_some() { t("Stop and save") } else { t("Record") },
                                p,
                                recording.is_some(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_recording(cx))),
                        ),
                );
            if let Some((secs, level)) = recording {
                body = body
                    .child(
                        div()
                            .pt_2()
                            .text_size(px(15.))
                            .line_height(px(28.))
                            .child(sarphat_tts::audio::voice_clip::READING_PASSAGES[0]),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(muted(format!("{secs:.0} s"), p))
                            .child(div().w(px(200.)).child(progress_bar(level as f64, p, 6.))),
                    );
            }
        }
        body.into_any_element()
    }

    // ---- appearance -------------------------------------------------------

    fn sheet_appearance(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut themes = div().flex().gap_2().flex_wrap();
        for name in std::iter::once("auto").chain(theme::THEMES) {
            let pal = theme::palette(name, self.os_dark);
            let sel = self.settings.theme == name;
            themes = themes.child(
                div()
                    .id(id("theme", name))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.theme = name.into())))
                    .child(
                        div()
                            .size(px(44.))
                            .rounded(px(8.))
                            .bg(pal.bg)
                            .border_2()
                            .border_color(if sel { p.accent } else { p.border })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(pal.text)
                            .child("က"),
                    )
                    .child(muted(t(&capitalize(name)), p)),
            );
        }
        let mut fonts = div().flex().gap_1();
        for f in theme::READING_FONTS {
            let sel = self.settings.font == f;
            fonts = fonts.child(
                seg_item(id("font", f), f, sel, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.font = f.into()))),
            );
        }
        let (a, v, b) = stepper("size", format!("{}", self.settings.font_size), p);
        let size = div()
            .flex()
            .items_center()
            .child(a.on_click(
                cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.font_size = (s.font_size - 1).max(12))),
            ))
            .child(v)
            .child(b.on_click(
                cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.font_size = (s.font_size + 1).min(48))),
            ));
        let (a, v, b) = stepper("lh", format!("{:.1}", self.settings.line_height), p);
        let lh = div()
            .flex()
            .items_center()
            .child(a.on_click(
                cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.line_height = (s.line_height - 0.1).max(1.2))),
            ))
            .child(v)
            .child(b.on_click(
                cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.line_height = (s.line_height + 0.1).min(3.0))),
            ));
        let (a, v, b) = stepper("ps", format!("{:.1}", self.settings.paragraph_spacing), p);
        let ps = div()
            .flex()
            .items_center()
            .child(a.on_click(cx.listener(|this, _, _, cx| {
                this.set_setting(cx, |s| s.paragraph_spacing = (s.paragraph_spacing - 0.2).max(0.0))
            })))
            .child(v)
            .child(b.on_click(cx.listener(|this, _, _, cx| {
                this.set_setting(cx, |s| s.paragraph_spacing = (s.paragraph_spacing + 0.2).min(3.0))
            })));
        let mut margins = div().flex().gap_1();
        for (m, label) in [("narrow", "Narrow"), ("normal", "Normal"), ("wide", "Wide")] {
            margins = margins.child(
                seg_item(id("margin", m), t(label), self.settings.margins == m, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.margins = m.into()))),
            );
        }
        let dim = self.settings.dim_rest;
        div()
            .flex()
            .flex_col()
            .child(section_title(t("Theme"), p))
            .child(themes)
            .child(section_title(t("Font"), p))
            .child(fonts)
            .child(row(t("Text size"), size, p))
            .child(row(t("Line height"), lh, p))
            .child(row(t("Paragraph spacing"), ps, p))
            .child(row(t("Margins"), margins, p))
            .child(row(
                t("Dim text that isn't being read"),
                seg_item("dim", if dim { t("On") } else { t("Off") }, dim, p)
                    .on_click(cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.dim_rest = !s.dim_rest))),
                p,
            ))
            .into_any_element()
    }

    // ---- export -----------------------------------------------------------

    fn sheet_export(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let titles = self.record().map(|r| r.chapter_titles).unwrap_or_default();
        let n = titles.len();
        let f = &self.export_form;
        let name = |i: usize| titles.get(i).cloned().unwrap_or_default();
        let (fa, fv, fb) = stepper("from", format!("{}", f.from + 1), p);
        let (ta, tv, tb) = stepper("to", format!("{}", f.to + 1), p);
        let range = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        seg_item("this-ch", t("This chapter"), f.from == self.chapter && f.to == self.chapter, p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.export_form.from = this.chapter;
                                this.export_form.to = this.chapter;
                                cx.notify()
                            })),
                    )
                    .child(seg_item("whole", t("Whole book"), f.from == 0 && f.to + 1 == n, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.export_form.from = 0;
                            this.export_form.to = n.saturating_sub(1);
                            cx.notify()
                        },
                    ))),
            )
            .child(row(
                tf("From: %1", &[&name(f.from)]),
                div()
                    .flex()
                    .items_center()
                    .child(fa.on_click(cx.listener(|this, _, _, cx| {
                        this.export_form.from = this.export_form.from.saturating_sub(1);
                        cx.notify()
                    })))
                    .child(fv)
                    .child(fb.on_click(cx.listener(move |this, _, _, cx| {
                        this.export_form.from = (this.export_form.from + 1).min(n.saturating_sub(1));
                        this.export_form.to = this.export_form.to.max(this.export_form.from);
                        cx.notify()
                    }))),
                p,
            ))
            .child(row(
                tf("To: %1", &[&name(f.to)]),
                div()
                    .flex()
                    .items_center()
                    .child(ta.on_click(cx.listener(|this, _, _, cx| {
                        this.export_form.to = this.export_form.to.saturating_sub(1).max(this.export_form.from);
                        cx.notify()
                    })))
                    .child(tv)
                    .child(tb.on_click(cx.listener(move |this, _, _, cx| {
                        this.export_form.to = (this.export_form.to + 1).min(n.saturating_sub(1));
                        cx.notify()
                    }))),
                p,
            ));
        let mut output = div().flex().gap_1();
        for (v, label) in
            [("per_chapter", "One file per chapter"), ("single", "One file with chapters"), ("both", "Both")]
        {
            output = output.child(
                seg_item(id("out", v), t(label), self.settings.export_output == v, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.export_output = v.into()))),
            );
        }
        let mut bitrate = div().flex().gap_1();
        for b in [64i64, 96, 128] {
            bitrate = bitrate.child(
                seg_item(id("kbps", b), format!("{b} kbps"), self.settings.bitrate == b, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.bitrate = b))),
            );
        }
        let folder = self.export_form.folder.clone();
        let folder2 = folder.clone();
        let estimate = self.book_id.as_ref().and_then(|bid| {
            let lib = self.library.lock().ok()?;
            let (a, b) =
                (self.export_form.from.min(self.export_form.to), self.export_form.from.max(self.export_form.to));
            let chapters: Vec<usize> = (a..=b).collect();
            let rtf = self
                .settings
                .measured_rtf
                .iter()
                .find(|(k, _)| k.starts_with(&self.settings.model_id))
                .map(|(_, v)| *v);
            Some(sarphat_tts::exporter::estimate(
                &lib,
                bid,
                &chapters,
                &self.settings.model_id,
                rtf,
                self.settings.bitrate as u32,
            ))
        });
        div()
            .flex()
            .flex_col()
            .child(section_title(t("Chapters"), p))
            .child(range)
            .child(section_title(t("Files"), p))
            .child(output)
            .child(section_title(t("Quality"), p))
            .child(bitrate)
            .child(section_title(t("Folder"), p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().truncate().text_size(px(13.)).child(folder.to_string_lossy().into_owned()))
                    .child(
                        button("folder", t("Choose…"), p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_export_folder(cx))),
                    )
                    .child(
                        button("reveal", t("Show"), p, false)
                            .on_click(cx.listener(move |this, _, _, cx| this.reveal(&folder2, cx))),
                    ),
            )
            .when_some(estimate.flatten_est(), |d, (audio, gen, bytes)| {
                d.child(div().pt_3().child(muted(
                    tf(
                        "About %1 of audio (%3); takes about %2 to make.",
                        &[&fmt_long(audio), &fmt_long(gen), &fmt_bytes(bytes)],
                    ),
                    p,
                )))
            })
            .when_some(self.export_summary(), |d, s| d.child(div().pt_3().child(self.render_export_pill(s, p, cx))))
            .child(div().pt_4().flex().justify_end().child(button("start-export", t("Export"), p, true).on_click(
                cx.listener(|this, _, _, cx| {
                    this.start_export(cx);
                    this.sheet = None;
                    cx.notify()
                }),
            )))
            .into_any_element()
    }

    // ---- models -----------------------------------------------------------

    fn sheet_models(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap_3();
        for spec in MODELS.iter() {
            let backend = self.backend_for(spec);
            let bf = spec.backend(backend);
            let installed = download::is_installed(spec, backend, None);
            let (available, why) = backend_available(backend);
            let dl = self.downloads.get(spec.id);
            let active = spec.id == self.settings.model_id;
            let size = bf.map(|b| fmt_bytes(b.size(Some(&download::default_groups(b))))).unwrap_or_default();
            let disk = download::disk_usage(Some(spec.id));
            let measured = self.settings.measured_rtf.get(&format!("{}/{backend}", spec.id)).copied();
            let mid = spec.id;
            let mut card = div()
                .flex()
                .flex_col()
                .gap_1()
                .p_4()
                .rounded(px(10.))
                .border_1()
                .border_color(if active { p.accent } else { p.border })
                .bg(p.surface)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(spec.display_name))
                        .when(active, |d| {
                            d.child(
                                div()
                                    .text_size(px(11.))
                                    .px_2()
                                    .rounded(px(4.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .child(t("In use")),
                            )
                        })
                        .child(div().flex_1())
                        .child(muted(format!("{} · {}", spec.license, backend), p)),
                )
                .child(div().text_size(px(13.)).text_color(p.muted).child(spec.description))
                .child(muted(
                    format!(
                        "{} · {}{}",
                        spec.languages,
                        spec.speed_class,
                        measured
                            .map(|r| format!(" · ~{:.1}× {}", 1.0 / r.max(0.01), t("real time")))
                            .unwrap_or_default()
                    ),
                    p,
                ));
            if !available {
                card = card.child(div().text_size(px(12.)).text_color(p.danger).child(why));
            }
            if let Some(d) = dl {
                card = card.child(progress_bar(d.fraction, p, 4.)).child(
                    div().flex().items_center().gap_2().child(div().flex_1().child(muted(d.text.clone(), p))).child(
                        button(id("cancel-dl", mid), t("Cancel"), p, false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.cancel_download(mid);
                                cx.notify()
                            },
                        )),
                    ),
                );
            } else {
                let mut actions = div().flex().items_center().gap_2().pt_1();
                if installed {
                    actions = actions
                        .child(muted(tf("Installed · %1 on disk", &[&fmt_bytes(disk)]), p))
                        .child(div().flex_1())
                        .when(!active, |d| {
                            d.child(
                                button(id("use", mid), t("Use"), p, true)
                                    .on_click(cx.listener(move |this, _, _, cx| this.set_model(mid, cx))),
                            )
                        })
                        .child(
                            button(id("delete", mid), t("Delete"), p, false)
                                .on_click(cx.listener(move |this, _, _, cx| this.delete_model(mid, cx))),
                        );
                } else {
                    actions = actions
                        .child(muted(size.clone(), p))
                        .child(div().flex_1())
                        .when(disk > 0, |d| d.child(muted(tf("%1 partly downloaded", &[&fmt_bytes(disk)]), p)))
                        .child(
                            button(id("dl", mid), t("Download"), p, true)
                                .on_click(cx.listener(move |this, _, _, cx| this.download_model(mid, None, cx))),
                        );
                }
                card = card.child(actions);
                // GGUF quantizations: pick one.
                if let Some(bf) = bf.filter(|b| b.group_mode == GroupMode::One) {
                    let have = download::installed_groups(spec, backend);
                    let mut quants = div().flex().gap_1().items_center().child(muted(t("Quality:"), p));
                    for g in bf.group_names() {
                        let sel = self.settings.howard_quant == g;
                        let label = format!(
                            "{g} · {}{}",
                            fmt_bytes(bf.size(Some(&[g]))),
                            if have.contains(&g) { " ✓" } else { "" }
                        );
                        quants = quants.child(seg_item(id("quant", g), label, sel, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.settings.howard_quant = g.into();
                                this.save_settings();
                                if this.settings.model_id == mid {
                                    this.select_model(mid, true);
                                }
                                cx.notify()
                            },
                        )));
                    }
                    card = card.child(quants);
                }
            }
            if !spec.attribution.is_empty() {
                card = card.child(div().text_size(px(11.)).text_color(p.muted).child(spec.attribution));
            }
            body = body.child(card);
        }
        body = body.child(muted(tf("Models use %1 on this computer.", &[&fmt_bytes(download::disk_usage(None))]), p));
        body.into_any_element()
    }

    // ---- settings ---------------------------------------------------------

    fn sheet_settings(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.settings;
        let mut lang = div().flex().gap_1();
        for (v, label) in [("", t("System")), ("en", "English".to_string()), ("my", "မြန်မာ".to_string())] {
            lang = lang.child(
                seg_item(id("lang", if v.is_empty() { "auto" } else { v }), label, s.ui_language == v, p).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.set_setting(cx, |s| s.ui_language = v.into());
                        let ph = t("Search your library");
                        this.search.update(cx, |i, _| i.set_placeholder(ph));
                    }),
                ),
            );
        }
        let mut pause = div().flex().gap_1();
        for (v, label) in [("short", "Short"), ("normal", "Normal"), ("long", "Long")] {
            pause = pause.child(seg_item(id("pause", v), t(label), s.paragraph_pause == v, p).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.set_setting(cx, |s| s.paragraph_pause = v.into());
                    let secs = this.settings.paragraph_pause_seconds();
                    this.reader.set_paragraph_pause(secs);
                },
            )));
        }
        let mut wp = div().flex().gap_1();
        for (v, label) in [("pause", "Pause export"), ("slow", "Keep exporting")] {
            wp = wp.child(seg_item(id("wp", v), t(label), s.export_while_playing == v, p).on_click(
                cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.export_while_playing = v.into())),
            ));
        }
        let follow = s.follow_along;
        let version = env!("CARGO_PKG_VERSION");
        div()
            .flex()
            .flex_col()
            .child(row(t("Language"), lang, p))
            .child(row(t("Pause between paragraphs"), pause, p))
            .child(row(t("While you listen"), wp, p))
            .child(row(
                t("Follow along while reading"),
                seg_item("follow-set", if follow { t("On") } else { t("Off") }, follow, p).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.set_setting(cx, |s| s.follow_along = !s.follow_along);
                        this.follow = this.settings.follow_along;
                    },
                )),
                p,
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .pt_3()
                    .child(button("open-models2", t("Voices & Models…"), p, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.sheet = Some(Sheet::Models);
                            cx.notify()
                        },
                    )))
                    .child(button("shortcuts", t("Keyboard shortcuts"), p, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.sheet = Some(Sheet::Shortcuts);
                            cx.notify()
                        },
                    )))
                    .child(button("models-folder", t("Open models folder"), p, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            let d = sarphat_core::paths::models_dir();
                            this.reveal(&d, cx)
                        },
                    ))),
            )
            .child(div().pt_4().child(muted(format!("Sarphat {version} · Rust + GPUI"), p)))
            .child(muted(t("Fonts: Noto Sans Myanmar and Padauk (SIL Open Font License). Icons: Lucide (ISC)."), p))
            .into_any_element()
    }

    fn sheet_shortcuts(&mut self, p: &Palette) -> AnyElement {
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let rows = [
            ("Space".to_string(), t("Play / pause")),
            ("→ / ←".into(), t("Next / previous sentence")),
            ("⇧→ / ⇧←".into(), t("Next / previous paragraph")),
            (format!("{cmd}→ / {cmd}←"), t("Next / previous chapter")),
            ("J / L".into(), t("Back / forward 15 seconds")),
            ("] / [".into(), t("Faster / slower")),
            (format!("{cmd}B"), t("Add a bookmark")),
            (format!("{cmd}T"), t("Contents")),
            (format!("{cmd}O"), t("Import EPUB")),
            (format!("{cmd},"), t("Settings")),
            ("?".into(), t("Keyboard shortcuts")),
            ("Esc".into(), t("Close / back to library")),
        ];
        let mut body = div().flex().flex_col();
        for (k, what) in rows {
            body = body.child(
                div()
                    .flex()
                    .justify_between()
                    .py_1()
                    .border_b_1()
                    .border_color(p.border)
                    .child(div().text_size(px(14.)).child(what))
                    .child(div().text_size(px(13.)).px_2().rounded(px(4.)).bg(p.surface2).child(k)),
            );
        }
        body.into_any_element()
    }

    // ---- onboarding -------------------------------------------------------

    fn sheet_onboarding(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(15.)).line_height(px(26.)).child(t("Sarphat reads Burmese EPUB books aloud and turns them into MP3 audiobooks. Pick a voice model to start; it runs on this computer.")));
        for spec in MODELS.iter() {
            let backend = self.backend_for(spec);
            let installed = download::is_installed(spec, backend, None);
            let dl = self.downloads.get(spec.id);
            let size = spec
                .backend(backend)
                .map(|b| fmt_bytes(b.size(Some(&download::default_groups(b)))))
                .unwrap_or_default();
            let mid = spec.id;
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(spec.display_name))
                            .when(mid == "nara-mini-v1", |d| d.child(muted(t("Recommended"), p)))
                            .child(div().flex_1())
                            .child(
                                button(id("sample", mid), t("Listen"), p, false)
                                    .on_click(cx.listener(move |this, _, _, _| this.play_sample(mid))),
                            )
                            .child(match (installed, dl) {
                                (true, _) => button(id("ob-use", mid), t("Use"), p, true)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_model(mid, cx);
                                        this.settings.onboarded = true;
                                        this.save_settings();
                                        this.sheet = None;
                                        cx.notify()
                                    }))
                                    .into_any_element(),
                                (false, Some(d)) => {
                                    div().w(px(140.)).child(progress_bar(d.fraction, p, 4.)).into_any_element()
                                }
                                (false, None) => button(id("ob-dl", mid), tf("Download (%1)", &[&size]), p, true)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.settings.model_id = mid.into();
                                        this.download_model(mid, None, cx)
                                    }))
                                    .into_any_element(),
                            }),
                    )
                    .child(div().text_size(px(13.)).text_color(p.muted).child(spec.description)),
            );
        }
        body.child(div().flex().justify_end().child(button("ob-done", t("Continue"), p, false).on_click(cx.listener(
            |this, _, _, cx| {
                this.settings.onboarded = true;
                this.save_settings();
                this.sheet = None;
                cx.notify()
            },
        ))))
        .into_any_element()
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

trait EstimateExt {
    fn flatten_est(self) -> Option<(f64, f64, u64)>;
}

impl EstimateExt for Option<sarphat_tts::exporter::Estimate> {
    fn flatten_est(self) -> Option<(f64, f64, u64)> {
        self.map(|e| (e.audio_seconds, e.generate_seconds, e.bytes))
    }
}
