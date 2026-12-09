//! Dialogs and popovers, laid out like the Python app's QML: Settings
//! (General · Voices & Models · Export · Shortcuts · About), the voice and
//! appearance popovers, Add my voice / Record your voice, Export, Contents,
//! Shortcuts and onboarding.

use crate::app::*;
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::widgets::*;
use gpui::{div, img, prelude::*, px, relative, AnyElement, App, Context, FontWeight, SharedString, Window};
use sarphat_core::models::{download, GroupMode, ModelSpec, MODELS};
use sarphat_tts::audio::voice_clip;
use sarphat_tts::engine::backend_available;
use sarphat_tts::VoiceKind;

const NARA: &str = "nara-mini-v1";
const HOWARD: &str = "howard-0.6b";

/// Height of the player bar, so the voice popover sits just above it.
const PLAYER_BAR: f32 = 100.;
/// Height of the reader's top bar, so the appearance popover sits below it.
const TOP_BAR: f32 = 64.;

fn h(s: impl Into<SharedString>, size: f32) -> gpui::Div {
    div().text_size(px(size)).font_weight(FontWeight::SEMIBOLD).child(s.into())
}

fn body_text(s: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div().text_size(px(13.)).line_height(px(19.)).text_color(p.muted).child(s.into())
}

impl SarphatApp {
    pub fn render_sheet(&mut self, s: Sheet, p: &Palette, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let close = move |w: &mut Window, cx: &mut App| entity.update(cx, |this, cx| this.close_sheet(w, cx));
        let el = match s {
            Sheet::Settings => modal(860., Some(680.), p, self.settings_dialog(p, cx), close),
            Sheet::Voice => {
                let anchor = if self.voice_from_top {
                    Anchor::TopRight(TOP_BAR, 12.)
                } else {
                    Anchor::BottomRight(PLAYER_BAR, 12.)
                };
                popover(anchor, 340., p, self.voice_popover(p, cx), close)
            }
            Sheet::Appearance => {
                popover(Anchor::TopRight(TOP_BAR, 12.), 340., p, self.appearance_popover(p, cx), close)
            }
            Sheet::Contents => sheet(t("Contents"), 460., Some(640.), p, self.sheet_contents(p, cx), close),
            Sheet::Export => modal(520., None, p, self.export_dialog(p, cx), close),
            Sheet::Shortcuts => sheet(t("Keyboard shortcuts"), 480., None, p, shortcuts_list(p), close),
            Sheet::Onboarding => sheet(t("Welcome to Sarphat"), 560., None, p, self.sheet_onboarding(p, cx), close),
            Sheet::AddVoice => modal(420., None, p, self.add_voice_dialog(p, cx), close),
            // Like the Python dialog: only Esc or Cancel closes it, so a stray
            // click doesn't throw away a take.
            Sheet::RecordVoice => modal(480., None, p, self.record_dialog(p, cx), |_, _| {}),
        };
        let mut layer = div().absolute().inset_0().child(el);
        if let Some(mid) = self.confirm_delete {
            layer = layer.child(self.confirm_delete_dialog(mid, p, cx));
        }
        layer.into_any_element()
    }

    pub fn close_sheet(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.sheet {
            Some(Sheet::Onboarding) => {
                self.settings.onboarded = true;
                self.save_settings();
            }
            Some(Sheet::RecordVoice) => self.cancel_recording(),
            _ => {}
        }
        self.sheet = None;
        self.open_select = None;
        w.focus(&self.focus);
        cx.notify()
    }

    // ================================================================
    // Settings
    // ================================================================

    fn settings_dialog(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let pages = [
            (t("General"), "settings", t("Language, theme and playback behaviour.")),
            (t("Voices & Models"), "audio-lines", t("Download voices and choose the one used for reading.")),
            (t("Export"), "share", t("Audiobook quality and where files are saved.")),
            (t("Shortcuts"), "keyboard", t("Keyboard shortcuts in the reader.")),
            (t("About"), "info", String::new()),
        ];
        let tab = self.settings_tab.min(pages.len() - 1);

        let mut nav = div()
            .w(px(210.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(12.))
            .pt(px(20.))
            .bg(p.surface)
            .border_r_1()
            .border_color(p.border)
            .child(h(t("Settings"), 18.).pl(px(10.)).pb(px(14.)));
        let hover = p.surface2.opacity(0.6);
        for (i, (title, ic, _)) in pages.iter().enumerate() {
            let cur = i == tab;
            nav = nav.child(
                div()
                    .id(eid("nav", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(cur, |d| d.bg(p.surface2))
                    .when(!cur, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = i;
                        this.open_select = None;
                        cx.notify()
                    }))
                    .child(icon(ic, 16., if cur { p.accent } else { p.muted }))
                    .child(
                        div()
                            .text_size(px(13.))
                            .when(cur, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(title.clone()),
                    ),
            );
        }
        nav = nav
            .child(div().flex_1())
            .child(muted(format!("Sarphat {}", env!("CARGO_PKG_VERSION")), p).pl(px(10.)).text_size(px(11.)));

        let (title, _, sub) = &pages[tab];
        let content = match tab {
            0 => self.settings_general(p, cx),
            1 => self.settings_models(p, cx),
            2 => self.settings_export(p, cx),
            3 => shortcuts_list(p),
            _ => self.settings_about(p),
        };
        let page = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .gap_3()
                    .pl(px(28.))
                    .pr(px(14.))
                    .pt(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .pt(px(6.))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(h(title.clone(), 20.))
                            .when(!sub.is_empty(), |d| d.child(body_text(sub.clone(), p))),
                    )
                    .child(
                        icon_button("settings-close", "x", p, 16.)
                            .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx))),
                    ),
            )
            .child(
                div()
                    .id(eid("settings-page", tab))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(28.))
                    .pt(px(20.))
                    .pb(px(24.))
                    .child(content),
            );
        div().flex().size_full().min_h_0().child(nav).child(page).into_any_element()
    }

    fn settings_general(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        const LANGS: [&str; 3] = ["", "en", "my"];
        const THEMES: [&str; 6] = ["auto", "light", "paper", "dusk", "night", "black"];
        let li = LANGS.iter().position(|k| *k == self.settings.ui_language);
        let language = self.select(
            "set-lang",
            vec![t("Follow system"), "English".into(), "မြန်မာ".into()],
            li,
            200.,
            32.,
            true,
            p,
            cx,
            |this, i, cx| {
                this.set_setting(cx, |s| s.ui_language = LANGS[i].into());
                let ph = t("Search title or author");
                this.search.update(cx, |input, _| input.set_placeholder(ph));
            },
        );
        let ti = THEMES.iter().position(|k| *k == self.settings.theme).or(Some(0));
        let theme = self.select(
            "set-theme",
            vec![t("Follow system"), t("Light"), t("Paper"), t("Dusk"), t("Night"), t("Black")],
            ti,
            200.,
            32.,
            true,
            p,
            cx,
            |this, i, cx| this.set_setting(cx, |s| s.theme = THEMES[i].into()),
        );
        let background_hint = if cfg!(target_os = "macos") {
            t("Closing the window while a book plays keeps it playing; click Sarphat in the Dock to come back.")
        } else {
            t("Closing the window while a book plays minimises it and keeps playing.")
        };
        let bg = toggle("set-bg", self.settings.background_listening, p).on_click(
            cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.background_listening = !s.background_listening)),
        );
        let follow = toggle("set-follow", self.settings.follow_along, p).on_click(cx.listener(|this, _, _, cx| {
            this.set_setting(cx, |s| s.follow_along = !s.follow_along);
            this.follow = this.settings.follow_along;
        }));
        const PAUSES: [&str; 3] = ["short", "normal", "long"];
        let pi = PAUSES.iter().position(|k| *k == self.settings.paragraph_pause);
        let pause =
            segmented("set-pause", vec![t("Short").into(), t("Normal").into(), t("Long").into()], pi, false, p, |i| {
                cx.listener(move |this, _, _, cx| {
                    this.set_setting(cx, |s| s.paragraph_pause = PAUSES[i].into());
                    let secs = this.settings.paragraph_pause_seconds();
                    this.reader.set_paragraph_pause(secs);
                })
            });
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(group(
                Some(t("Appearance")),
                vec![
                    setting_row(t("Language"), Some(t("Language of menus and buttons.")), language, p),
                    setting_row(t("Theme"), Some(t("Colours for the library and reader.")), theme, p),
                ],
                p,
            ))
            .child(group(
                Some(t("Playback")),
                vec![
                    setting_row(t("Keep playing in the background"), Some(background_hint), bg, p),
                    setting_row(
                        t("Follow along while listening"),
                        Some(t("Scroll the page and highlight the sentence being read.")),
                        follow,
                        p,
                    ),
                    setting_row(t("Paragraph pause"), Some(t("Silence between paragraphs.")), pause, p),
                ],
                p,
            ))
            .into_any_element()
    }

    fn settings_models(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().flex().flex_col().gap(px(16.));
        for spec in MODELS.iter() {
            col = col.child(self.model_card(spec, p, cx));
        }
        col.child(
            div()
                .flex()
                .items_center()
                .pt(px(2.))
                .child(
                    div()
                        .flex_1()
                        .child(muted(tf("Disk used by models: %1", &[&fmt_bytes(download::disk_usage(None))]), p)),
                )
                .child(
                    pill("models-folder", t("Open models folder"), Some("folder-open"), Btn::Flat, true, p).on_click(
                        cx.listener(|this, _, _, cx| {
                            let d = sarphat_core::paths::models_dir();
                            this.reveal(&d, cx)
                        }),
                    ),
                ),
        )
        .into_any_element()
    }

    /// One card per model (QML `ModelCard`): name and status, description,
    /// specs, voice / quality chips, and actions.
    fn model_card(&mut self, spec: &'static ModelSpec, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mid = spec.id;
        let backend = self.backend_for(spec);
        let bf = spec.backend(backend);
        let installed = download::is_installed(spec, backend, None);
        let have = download::installed_groups(spec, backend);
        let (available, why) = backend_available(backend);
        let dl = self.downloads.get(mid).map(|d| (d.fraction, d.text.clone()));
        let downloading = dl.is_some();
        let active = mid == self.settings.model_id;
        let mode = bf.map(|b| b.group_mode).unwrap_or(GroupMode::Any);
        let groups: Vec<&'static str> = bf.map(|b| b.group_names().collect()).unwrap_or_default();
        if !self.chosen.contains_key(mid) {
            let init = match mode {
                GroupMode::One => groups.iter().copied().filter(|g| *g == self.settings.howard_quant).collect(),
                GroupMode::Any if !installed => groups.first().copied().into_iter().collect(),
                GroupMode::Any => vec![],
            };
            self.chosen.insert(mid, init);
        }
        let chosen = self.chosen.get(mid).cloned().unwrap_or_default();
        let needs_download = !installed || chosen.iter().any(|g| !have.contains(g));
        let size_text = bf.map(|b| fmt_bytes(b.size(Some(&download::default_groups(b))))).unwrap_or_default();
        let status = if downloading {
            t("Downloading")
        } else if installed {
            tf("Installed · %1", &[&fmt_bytes(download::disk_usage(Some(mid)))])
        } else {
            size_text
        };
        let dot = if downloading {
            gpui::rgb(0xB7791F).into()
        } else if installed {
            p.success
        } else {
            p.border
        };
        let speed = self
            .settings
            .measured_rtf
            .get(&format!("{mid}/{backend}"))
            .map(|r| tf("~%1× real time", &[&format!("{:.1}", 1.0 / r.max(0.01))]))
            .unwrap_or_else(|| t(spec.speed_class));

        let mut card = div()
            .flex()
            .flex_col()
            .p(px(20.))
            .rounded(px(12.))
            .bg(p.bg)
            .border_color(if active { p.accent } else { p.border })
            .when(active, |d| d.border_2())
            .when(!active, |d| d.border_1())
            // header
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(h(spec.display_name, 16.))
                    .when(active, |d| d.child(badge(t("Default"), p)))
                    .child(div().flex_1())
                    .child(div().size(px(6.)).rounded_full().bg(dot))
                    .child(muted(status, p)),
            )
            .child(body_text(t(spec.description), p).pt(px(4.)))
            // specs
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .pt(px(14.))
                    .child(spec_chip(t("Languages"), t(spec.languages), p))
                    .child(spec_chip(t("Speed"), speed, p))
                    .child(spec_chip(t("License"), spec.license, p))
                    .child(spec_chip(t("Backend"), backend, p)),
            );
        if !available {
            card = card.child(
                div()
                    .pt(px(10.))
                    .text_size(px(12.))
                    .text_color(gpui::rgb(0xB7791F))
                    .child(tf("Not available on this computer: %1", &[&why])),
            );
        }
        // backend choice, when more than one can run here (Howard on Apple silicon: GGUF or MLX)
        let runnable: Vec<&'static str> = spec.backend_names().filter(|b| backend_available(b).0).collect();
        if runnable.len() > 1 {
            let mut chips = div().flex().flex_wrap().gap(px(8.)).pt(px(8.));
            for b in runnable {
                let on = b == backend;
                let got = download::is_installed(spec, b, None);
                let hover = p.surface;
                chips = chips.child(
                    div()
                        .id(eid(&format!("backend-{mid}"), b))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(16.))
                        .border_1()
                        .border_color(if on { p.accent } else { p.border })
                        .bg(if on { p.accent.opacity(0.10) } else { p.bg })
                        .when(!on, |d| d.hover(move |s| s.bg(hover)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings.backend = b.into();
                            this.save_settings();
                            this.chosen.remove(mid); // download choices differ per backend
                            if this.settings.model_id == mid {
                                this.select_model(mid, true);
                            }
                            cx.notify()
                        }))
                        .when(on, |d| d.child(icon("check", 14., p.accent)))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if on { p.accent } else { p.text })
                                .child(b.to_uppercase()),
                        )
                        .child(muted(if got { t("Installed") } else { t("Not downloaded") }, p)),
                );
            }
            card = card.child(caption(t("Engine"), p).pt(px(18.))).child(chips);
        }
        // voices / quality chips
        if !groups.is_empty() {
            let mut chips = div().flex().flex_wrap().gap(px(8.)).pt(px(8.));
            for g in groups {
                let got = have.contains(&g);
                let on = chosen.contains(&g) || (got && mode == GroupMode::Any);
                let name = match g {
                    "Q8_0" => t("Q8_0 (better)"),
                    "Q4_K_M" => t("Q4_K_M (smaller)"),
                    _ => spec.presets.iter().find(|v| v.id == g).map(|v| v.name.to_string()).unwrap_or(g.into()),
                };
                let size = bf.and_then(|b| b.group(g)).map(|f| f.iter().map(|x| x.size).sum::<u64>()).unwrap_or(0);
                let hover = p.surface;
                chips = chips.child(
                    div()
                        .id(eid(&format!("chip-{mid}"), g))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(16.))
                        .border_1()
                        .border_color(if on { p.accent } else { p.border })
                        .bg(if on { p.accent.opacity(0.10) } else { p.bg })
                        .when(!on, |d| d.hover(move |s| s.bg(hover)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let c = this.chosen.entry(mid).or_default();
                            if mode == GroupMode::One {
                                c.clear();
                                c.push(g);
                                this.settings.howard_quant = g.into();
                                this.save_settings();
                                if this.settings.model_id == mid {
                                    this.select_model(mid, true);
                                }
                            } else if let Some(i) = c.iter().position(|x| *x == g) {
                                c.remove(i);
                            } else {
                                c.push(g);
                            }
                            cx.notify()
                        }))
                        .when(on, |d| d.child(icon("check", 14., p.accent)))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if on { p.accent } else { p.text })
                                .child(name),
                        )
                        .child(muted(if got { t("Installed") } else { fmt_bytes(size) }, p)),
                );
            }
            card = card
                .child(caption(if mode == GroupMode::One { t("Quality") } else { t("Voices") }, p).pt(px(18.)))
                .child(chips);
        }
        if let Some((frac, text)) = &dl {
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(16.))
                    .child(progress_bar(*frac, p, 4.))
                    .child(muted(text.clone(), p).text_size(px(11.)).truncate()),
            );
        }
        // actions
        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pt(px(14.))
            .ml(px(-12.))
            .child(
                pill(eid("sample", mid), t("Sample"), Some("play"), Btn::Flat, true, p)
                    .on_click(cx.listener(move |this, _, _, _| this.play_sample(mid))),
            )
            .when(installed && !downloading, |d| {
                d.child(pill(eid("delete", mid), t("Delete"), Some("trash-2"), Btn::Danger, true, p).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.confirm_delete = Some(mid);
                        cx.notify()
                    }),
                ))
            })
            .child(div().flex_1());
        if downloading {
            actions = actions.child(pill(eid("cancel-dl", mid), t("Cancel"), None, Btn::Default, true, p).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.cancel_download(mid);
                    cx.notify()
                }),
            ));
        } else if needs_download {
            let label = if installed { t("Download selected") } else { t("Download") };
            let kind = if installed { Btn::Default } else { Btn::Primary };
            let b = disabled(pill(eid("dl", mid), label, Some("download"), kind, true, p), !available);
            actions = actions.child(if available {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    let groups = this.chosen.get(mid).cloned();
                    this.download_model(mid, groups, cx)
                }))
            } else {
                b
            });
        }
        if installed && !downloading && !active {
            actions = actions.child(
                pill(eid("use", mid), t("Set as default"), None, Btn::Primary, true, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_model(mid, cx))),
            );
        }
        if active {
            actions = actions.child(muted(t("Used for reading"), p));
        }
        card.child(divider(p).mt(px(18.))).child(actions).into_any_element()
    }

    fn confirm_delete_dialog(&mut self, mid: &'static str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let name = sarphat_core::models::get(mid).map(|s| s.display_name).unwrap_or(mid);
        let entity = cx.entity();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .child(h(tf("Delete %1?", &[name]), 17.))
            .child(body_text(
                t("The model files are removed from this computer. You can download them again later."),
                p,
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(pill("del-cancel", t("Cancel"), None, Btn::Flat, false, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirm_delete = None;
                            cx.notify()
                        },
                    )))
                    .child(
                        pill("del-ok", t("Delete"), Some("trash-2"), Btn::Primary, false, p)
                            .bg(p.danger)
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.confirm_delete = None;
                                this.chosen.remove(mid);
                                this.delete_model(mid, cx)
                            })),
                    ),
            );
        modal(380., None, p, body.into_any_element(), move |_, cx| {
            entity.update(cx, |this, cx| {
                this.confirm_delete = None;
                cx.notify()
            })
        })
        .into_any_element()
    }

    fn settings_export(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        const RATES: [i64; 3] = [64, 96, 128];
        const WP: [&str; 2] = ["pause", "slow"];
        let quality = segmented(
            "set-kbps",
            RATES.iter().map(|b| SharedString::from(format!("{b} kbps"))).collect(),
            RATES.iter().position(|b| *b == self.settings.bitrate),
            false,
            p,
            |i| cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.bitrate = RATES[i])),
        );
        let wp = segmented(
            "set-wp",
            vec![t("Pause").into(), t("Slow down").into()],
            WP.iter().position(|k| *k == self.settings.export_while_playing),
            false,
            p,
            |i| cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.export_while_playing = WP[i].into())),
        );
        let folder = if self.settings.export_folder.is_empty() {
            t("Music folder (default)")
        } else {
            self.settings.export_folder.clone()
        };
        let choose = div()
            .flex()
            .gap(px(6.))
            .child(
                pill("set-folder", t("Choose…"), Some("folder-open"), Btn::Default, true, p)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_export_folder(cx))),
            )
            .child(pill("set-reveal", t("Show"), None, Btn::Flat, true, p).on_click(cx.listener(|this, _, _, cx| {
                let f = this.export_form.folder.clone();
                this.reveal(&f, cx)
            })));
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(group(
                Some(t("Audiobook")),
                vec![
                    setting_row(
                        t("Default quality"),
                        Some(t("Higher bitrates sound better and make larger files.")),
                        quality,
                        p,
                    ),
                    setting_row(
                        t("While the reader is playing"),
                        Some(t("What exports do when you are also listening.")),
                        wp,
                        p,
                    ),
                ],
                p,
            ))
            .child(group(Some(t("Location")), vec![setting_row(t("Export folder"), Some(folder), choose, p)], p))
            .into_any_element()
    }

    fn settings_about(&mut self, p: &Palette) -> AnyElement {
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(img(gpui::ImageSource::Resource(gpui::Resource::Embedded("icon.png".into()))).size(px(72.)))
            .child(h(format!("Sarphat {}", env!("CARGO_PKG_VERSION")), 18.))
            .child(div().text_size(px(13.)).child(t("Reads EPUB books aloud in Burmese and exports MP3 audiobooks.")))
            .child(caption(t("Models"), p).pt(px(6.)));
        for spec in MODELS.iter() {
            col = col.child(div().text_size(px(13.)).line_height(px(19.)).child(spec.attribution));
        }
        col.child(body_text(
            t("Bundled fonts: Padauk (SIL) and Noto Sans Myanmar (Google), SIL Open Font License. Icons: Lucide (ISC). Nara Mini's Burmese text frontend is included under Apache 2.0 with its NOTICE."),
            p,
        ).text_size(px(12.)))
        .into_any_element()
    }

    // ================================================================
    // Voice popover
    // ================================================================

    fn voice_popover(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().flex().flex_col().gap(px(12.)).child(caption(t("Model"), p));

        // ---- model choice ----
        let mut models = div().flex().gap(px(8.));
        for (mid, name, sub) in
            [(NARA, t("Nara Mini"), t("fast · Burmese only")), (HOWARD, t("Howard"), t("natural · Burmese + English"))]
        {
            let Some(spec) = sarphat_core::models::get(mid) else { continue };
            let installed = !download::installed_backends(spec).is_empty();
            let dl = self.downloads.get(mid).map(|d| d.fraction);
            let sel = self.settings.model_id == mid;
            let size = spec
                .backend(self.backend_for(spec))
                .map(|b| fmt_bytes(b.size(Some(&download::default_groups(b)))))
                .unwrap_or_default();
            let line = match (dl, installed) {
                (Some(f), _) => format!("{}%", (f * 100.0).round()),
                (None, true) => sub,
                (None, false) => tf("Download (%1)", &[&size]),
            };
            let hover = p.surface2;
            models = models.child(
                div()
                    .id(eid("pick-model", mid))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(66.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(12.))
                    .pt(px(10.))
                    .rounded(px(10.))
                    .border_color(if sel { p.accent } else { p.border })
                    .when(sel, |d| d.border_2().bg(p.accent.opacity(0.08)))
                    .when(!sel, |d| d.border_1().bg(p.bg).hover(move |s| s.bg(hover)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if installed {
                            this.set_model(mid, cx)
                        } else if !this.downloads.contains_key(mid) {
                            this.download_model(mid, None, cx)
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if sel { p.accent } else { p.text })
                                    .child(name),
                            )
                            .when(sel, |d| d.child(icon("check", 14., p.accent)))
                            .when(!installed && dl.is_none(), |d| d.child(icon("download", 14., p.muted))),
                    )
                    .child(muted(line, p).text_size(px(11.)).line_clamp(2)),
            );
        }
        col = col.child(models);
        match &self.model_state {
            ModelState::Loading(m) => col = col.child(muted(m.clone(), p)),
            ModelState::Error(e) => col = col.child(div().text_size(px(12.)).text_color(p.danger).child(e.clone())),
            _ => {}
        }

        // ---- voices ----
        col = col.child(caption(t("Voice"), p).pt(px(6.)));
        let cur = self.current_voice().map(|v| v.id);
        let mut list = div().id("voice-list").flex().flex_col().gap(px(2.)).max_h(px(5. * 44.)).overflow_y_scroll();
        for v in self.voices.clone() {
            let sel = cur.as_deref() == Some(v.id.as_str());
            let user = v.kind == VoiceKind::Reference && v.id.starts_with("user:");
            let (vid, vid2, vid3) = (v.id.clone(), v.id.clone(), v.id.clone());
            let letter = v.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let hover = p.surface2;
            list = list.child(
                div()
                    .id(eid("voice", &v.id))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(42.))
                    .pl(px(10.))
                    .pr(px(3.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(sel, |d| d.bg(p.accent.opacity(0.10)))
                    .when(!sel, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_voice(&vid, cx)))
                    .child(
                        div()
                            .size(px(28.))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if sel { p.accent } else { p.surface2 })
                            .text_color(if sel { p.accent_text } else { p.text })
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .map(|d| {
                                if user {
                                    d.child(icon("mic", 14., if sel { p.accent_text } else { p.text }))
                                } else {
                                    d.child(letter)
                                }
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if sel { p.accent } else { p.text })
                            .when(sel, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(v.name.clone()),
                    )
                    .child(div().size(px(28.)).flex_none().when(user, |d| {
                        d.child(icon_button(eid("rmvoice", &v.id), "trash-2", p, 14.).size(px(28.)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_voice(&vid3, cx)
                            }),
                        ))
                    }))
                    .child(icon_button(eid("preview", &v.id), "play", p, 14.).size(px(28.)).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.preview_voice(&vid2, cx)
                        },
                    ))),
            );
        }
        col = col.child(list);
        if self.settings.model_id == HOWARD && self.model_state == ModelState::Ready {
            let hover = p.surface2;
            col = col.child(
                div()
                    .id("add-voice")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(42.))
                    .pl(px(10.))
                    .mt(px(-10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sheet = Some(Sheet::AddVoice);
                        cx.notify()
                    }))
                    .child(
                        div()
                            .size(px(28.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("plus", 14., p.accent)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(t("Add my voice…")),
                    ),
            );
        }
        if self.voices.is_empty() && !matches!(self.model_state, ModelState::Loading(_)) {
            col = col.child(body_text(t("Download the model to choose a voice."), p));
        }
        col = col.child(divider(p));

        // ---- playback ----
        let label = |s: String| div().w(px(112.)).flex_none().text_size(px(13.)).child(s);
        let rate = self.player.rate();
        let speed = self.slider("speed", rate, 0.5, 3.0, 0.05, p, cx, |this, v, cx| this.set_speed(v, cx));
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(label(t("Speed")))
                .child(speed)
                .child(muted(format!("{rate:.2}×"), p).w(px(44.)).flex().justify_end()),
        );
        const PAUSES: [&str; 3] = ["short", "normal", "long"];
        let pause = segmented(
            "pop-pause",
            vec![t("Short").into(), t("Normal").into(), t("Long").into()],
            PAUSES.iter().position(|k| *k == self.settings.paragraph_pause),
            true,
            p,
            |i| {
                cx.listener(move |this, _, _, cx| {
                    this.set_setting(cx, |s| s.paragraph_pause = PAUSES[i].into());
                    let secs = this.settings.paragraph_pause_seconds();
                    this.reader.set_paragraph_pause(secs);
                })
            },
        );
        col = col.child(div().flex().items_center().gap(px(12.)).child(label(t("Paragraph pause"))).child(pause));
        if self.settings.model_id == NARA {
            const EN: [&str; 2] = ["skip", "spell"];
            let mode = self.record().map(|r| r.english_words).unwrap_or_else(|| "spell".into());
            let en = segmented(
                "pop-en",
                vec![t("Skip").into(), t("Spell letters").into()],
                EN.iter().position(|k| *k == mode),
                true,
                p,
                |i| cx.listener(move |this, _, _, cx| this.set_english_words(EN[i], cx)),
            );
            col = col.child(div().flex().items_center().gap(px(12.)).child(label(t("English words"))).child(en));
        }
        col.child(divider(p))
            .child(div().flex().ml(px(-12.)).child(
                pill("pop-models", t("Voices & Models…"), Some("settings"), Btn::Flat, true, p).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.open_settings(1);
                        cx.notify()
                    },
                )),
            ))
            .into_any_element()
    }

    // ================================================================
    // Add my voice / Record your voice
    // ================================================================

    fn add_voice_dialog(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .child(h(t("Add my voice"), 18.))
            .child(body_text(
                t("Use 5–15 seconds of clear speech. Only clone a voice with the speaker's permission."),
                p,
            ))
            .child(text_field(self.voice_name.clone().into_any_element(), p))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .pt(px(4.))
                    .child(pill("av-record", t("Record…"), Some("mic"), Btn::Default, false, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.open_record();
                            cx.notify()
                        },
                    )))
                    .child(
                        pill("av-file", t("Choose a file…"), Some("folder-open"), Btn::Primary, false, p)
                            .on_click(cx.listener(|this, _, _, cx| this.add_voice_file(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        pill("av-cancel", t("Cancel"), None, Btn::Flat, false, p)
                            .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx))),
                    ),
            )
            .into_any_element()
    }

    fn record_dialog(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let st = self.rec.state;
        let secs = match st {
            RecState::Recording => self.recorder.as_ref().map(|r| r.seconds()).unwrap_or(0.0),
            _ => self.rec.seconds,
        };
        let level = self.recorder.as_ref().map(|r| r.level()).unwrap_or(0.0);
        let (min, max) = (voice_clip::MIN_SECONDS, voice_clip::MAX_SECONDS);
        let long_enough = secs >= min;
        let english = self.rec.english;
        let passage = voice_clip::reading_passage(english, self.rec.passage);
        let fmt = |s: f64| format!("0:{:02}", s.floor() as u64);
        let recording = st == RecState::Recording;
        let can_listen = st == RecState::Stopped && !self.rec.take.is_empty();

        let mic_sel = {
            let cur = if self.settings.microphone.is_empty() {
                Some(0)
            } else {
                self.rec.mics.iter().skip(1).position(|m| *m == self.settings.microphone).map(|i| i + 1).or(Some(0))
            };
            self.select("mic", self.rec.mics.clone(), cur, 330., 36., !recording, p, cx, |this, i, cx| {
                let name = if i == 0 { String::new() } else { this.rec.mics.get(i).cloned().unwrap_or_default() };
                this.set_setting(cx, |s| s.microphone = name)
            })
        };
        let lang_sel = div().w(px(330.)).flex_none().flex().child(segmented(
            "rec-lang",
            vec!["မြန်မာ".into(), "English".into()],
            Some(english as usize),
            true,
            p,
            |i| {
                cx.listener(move |this, _, _, cx| {
                    let want = i == 1;
                    if this.rec.state != RecState::Recording && this.rec.english != want {
                        this.rec.english = want;
                        this.rec.passage = 0;
                        cx.notify()
                    }
                })
            },
        ));
        let red: gpui::Hsla = gpui::rgb(0xD64545).into();
        let mut passage_box = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(16.))
            .rounded(px(10.))
            .bg(p.surface)
            .border_color(if recording { p.accent } else { p.border })
            .when(recording, |d| d.border_2())
            .when(!recording, |d| d.border_1());
        for line in passage.lines() {
            passage_box = passage_box
                .child(
                    div()
                        .text_size(px(18.))
                        .line_height(px(32.))
                        .when(!english, |d| d.font_family("Noto Sans Myanmar"))
                        .child(line),
                );
        }

        let meter = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("listen")
                    .size(px(36.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if recording {
                        red
                    } else if can_listen {
                        p.accent
                    } else {
                        p.surface2
                    })
                    .when(can_listen, |d| {
                        d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.play_recording();
                            cx.notify()
                        }))
                    })
                    .child(icon(
                        if can_listen && self.listening() {
                            "pause"
                        } else if can_listen {
                            "play"
                        } else {
                            "mic"
                        },
                        18.,
                        if recording {
                            gpui::white()
                        } else if can_listen {
                            p.accent_text
                        } else {
                            p.muted
                        },
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(progress_bar(((level as f64).sqrt() * 1.2).min(1.0), p, 6.))
                    .child(
                        div()
                            .relative()
                            .h(px(8.))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(2.5))
                                    .left_0()
                                    .right_0()
                                    .h(px(3.))
                                    .rounded(px(1.5))
                                    .bg(p.surface2)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded(px(1.5))
                                            .bg(if long_enough { p.accent } else { p.muted })
                                            .w(relative((secs / max).min(1.0) as f32)),
                                    ),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(relative((min / max) as f32))
                                    .w(px(1.))
                                    .h(px(8.))
                                    .bg(p.muted),
                            ),
                    ),
            )
            .child(muted(format!("{} / {}", fmt(secs), fmt(max)), p).text_size(px(13.)));

        let note = if !self.rec.error.is_empty() {
            Some(div().text_size(px(13.)).text_color(p.danger).child(self.rec.error.clone()))
        } else if st == RecState::Stopped && !long_enough {
            Some(body_text(
                tf(
                    "That take is shorter than %1 seconds. Record again and read the whole passage.",
                    &[&format!("{min:.0}")],
                ),
                p,
            ))
        } else if st == RecState::Stopped {
            Some(body_text(t("Press play to listen back, then save the voice or record again."), p))
        } else {
            None
        };

        let mut buttons = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                pill("rec-cancel", t("Cancel"), None, Btn::Flat, false, p)
                    .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx))),
            )
            .child(div().flex_1());
        match st {
            RecState::Idle => {
                buttons = buttons.child(
                    pill("rec-start", t("Start recording"), Some("mic"), Btn::Primary, false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.start_recording(cx))),
                )
            }
            RecState::Recording => {
                let b = pill(
                    "rec-stop",
                    if long_enough { t("Stop") } else { t("Keep reading…") },
                    None,
                    Btn::Primary,
                    false,
                    p,
                );
                buttons = buttons.child(if long_enough {
                    b.on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
                } else {
                    disabled(b, true)
                })
            }
            RecState::Stopped => {
                buttons = buttons.child(
                    pill("rec-again", t("Record again"), None, Btn::Default, false, p)
                        .on_click(cx.listener(|this, _, _, cx| this.start_recording(cx))),
                );
                let ok = long_enough && !self.rec.take.is_empty();
                let b = disabled(pill("rec-save", t("Save voice"), None, Btn::Primary, false, p), !ok);
                buttons = buttons.child(if ok {
                    b.on_click(cx.listener(|this, _, _, cx| this.save_recording(cx)))
                } else {
                    b
                });
            }
        }

        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(24.))
            .child(
                div().flex().flex_col().gap(px(6.)).child(h(t("Record your voice"), 18.)).child(body_text(
                    tf(
                        "Read the passage below in your normal voice, in a quiet room. Record at least %1 seconds; recording stops by itself at %2.",
                        &[&format!("{min:.0}"), &format!("{max:.0}")],
                    ),
                    p,
                )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(muted(t("Language"), p).text_size(px(13.)).flex_1())
                    .child(lang_sel),
            )
            .child(passage_box)
            .child(div().flex().justify_end().mt(px(-8.)).child({
                let b = disabled(pill("rec-passage", t("Different passage"), None, Btn::Flat, true, p), recording);
                if recording {
                    b
                } else {
                    b.on_click(cx.listener(|this, _, _, cx| {
                        this.rec.passage = (this.rec.passage + 1) % voice_clip::READING_PASSAGES.len();
                        cx.notify()
                    }))
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(muted(t("Microphone"), p).text_size(px(13.)).flex_1())
                    .child(mic_sel),
            )
            .child(meter)
            .when_some(note, |d, n| d.child(n))
            .child(buttons)
            .into_any_element()
    }

    // ================================================================
    // Appearance popover
    // ================================================================

    fn appearance_popover(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let label = |s: String| div().w(px(96.)).flex_none().text_size(px(13.)).child(s);
        let value = |s: String| muted(s, p).w(px(44.)).flex().justify_end().text_size(px(13.));
        let fonts: Vec<String> = theme::READING_FONTS.iter().map(|s| s.to_string()).collect();
        let fi = fonts.iter().position(|f| *f == self.settings.font).or(Some(0));
        let font = self.select("font", fonts.clone(), fi, 300., 36., true, p, cx, move |this, i, cx| {
            let f = fonts[i].clone();
            this.set_setting(cx, |s| s.font = f)
        });
        let size = self.settings.font_size;
        let lh = self.settings.line_height;
        let ps = self.settings.paragraph_spacing;
        let size_s = self.slider("font-size", size as f64, 14., 32., 1., p, cx, |this, v, cx| {
            this.set_setting(cx, |s| s.font_size = v.round() as i64)
        });
        let lh_s = self.slider("line-height", lh, 1.6, 2.4, 0.1, p, cx, |this, v, cx| {
            this.set_setting(cx, |s| s.line_height = (v * 10.).round() / 10.)
        });
        let ps_s = self.slider("para-spacing", ps, 0., 2., 0.1, p, cx, |this, v, cx| {
            this.set_setting(cx, |s| s.paragraph_spacing = (v * 10.).round() / 10.)
        });
        const MARGINS: [&str; 3] = ["narrow", "normal", "wide"];
        let margins = segmented(
            "margins",
            vec![t("Narrow").into(), t("Normal").into(), t("Wide").into()],
            MARGINS.iter().position(|m| *m == self.settings.margins),
            true,
            p,
            |i| cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.margins = MARGINS[i].into())),
        );
        let dim = toggle("dim", self.settings.dim_rest, p)
            .on_click(cx.listener(|this, _, _, cx| this.set_setting(cx, |s| s.dim_rest = !s.dim_rest)));

        let mut swatches = div().flex();
        for (key, name) in [
            ("auto", t("Auto")),
            ("light", t("Light")),
            ("paper", t("Paper")),
            ("dusk", t("Dusk")),
            ("night", t("Night")),
            ("black", t("Black")),
        ] {
            let on =
                self.settings.theme == key || (key == "auto" && !theme::THEMES.contains(&self.settings.theme.as_str()));
            let (left, right) = if key == "auto" {
                (theme::palette("light", false).bg, theme::palette("night", true).bg)
            } else {
                let c = theme::palette(key, false).bg;
                (c, c)
            };
            let ring = p.border;
            // A slightly stronger edge than the popover border so pale swatches
            // (Light, Paper) still read as circles.
            let swatch_edge = p.muted.opacity(0.35);
            swatches = swatches.child(
                div()
                    .id(eid("swatch", key))
                    .group("swatch")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.theme = key.into())))
                    .child(
                        div()
                            .size(px(40.))
                            .rounded_full()
                            .border_2()
                            .border_color(if on { p.accent } else { gpui::transparent_black() })
                            .when(!on, |d| d.group_hover("swatch", move |s| s.border_color(ring)))
                            .flex()
                            .items_center()
                            .justify_center()
                            // GPUI does not clip children to a rounded parent, so each half
                            // carries its own rounding and the hairline sits on top.
                            .child(
                                div()
                                    .relative()
                                    .size(px(32.))
                                    .flex()
                                    .child(div().w(px(16.)).h_full().rounded_l(px(16.)).bg(left))
                                    .child(div().w(px(16.)).h_full().rounded_r(px(16.)).bg(right))
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(swatch_edge),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(if on { p.text } else { p.muted })
                            .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(name),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(caption(t("Text"), p))
            .child(font)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(label(t("Size")))
                    .child(size_s)
                    .child(value(format!("{size} px"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(label(t("Line height")))
                    .child(lh_s)
                    .child(value(format!("{lh:.1}"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(label(t("Paragraphs")))
                    .child(ps_s)
                    .child(value(format!("{ps:.1}"))),
            )
            .child(div().flex().items_center().gap(px(12.)).child(label(t("Margins"))).child(margins))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().flex_1().text_size(px(13.)).child(t("Dim the rest while reading")))
                    .child(dim),
            )
            .child(divider(p))
            .child(caption(t("Theme"), p))
            .child(swatches)
            .into_any_element()
    }

    // ================================================================
    // Export
    // ================================================================

    fn export_dialog(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let titles = self.record().map(|r| r.chapter_titles).unwrap_or_default();
        let n = titles.len();
        let scope = self.export_form.scope;
        // Keep the range in step with the scope.
        match scope {
            "chapter" => {
                self.export_form.from = self.chapter.min(n.saturating_sub(1));
                self.export_form.to = self.export_form.from;
            }
            "book" => {
                self.export_form.from = 0;
                self.export_form.to = n.saturating_sub(1);
            }
            _ => {}
        }
        const SCOPES: [&str; 3] = ["chapter", "book", "range"];
        let what = segmented(
            "ex-scope",
            vec![t("This chapter").into(), t("Whole book").into(), t("Chapters…").into()],
            SCOPES.iter().position(|s| *s == scope),
            true,
            p,
            |i| {
                cx.listener(move |this, _, _, cx| {
                    this.export_form.scope = SCOPES[i];
                    if SCOPES[i] == "range" {
                        this.export_form.from = this.chapter;
                        this.export_form.to = n.saturating_sub(1);
                    }
                    cx.notify()
                })
            },
        );
        let label = |s: String| div().w(px(80.)).flex_none().text_size(px(13.)).text_color(p.muted).child(s);
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(h(t("Export audiobook"), 18.).pb(px(4.)))
            .child(caption(t("What"), p))
            .child(what);
        if scope == "range" {
            let names: Vec<String> = titles.iter().enumerate().map(|(i, t)| format!("{}. {}", i + 1, t)).collect();
            let from = self.select(
                "ex-from",
                names.clone(),
                Some(self.export_form.from),
                200.,
                32.,
                true,
                p,
                cx,
                |this, i, cx| {
                    this.export_form.from = i;
                    this.export_form.to = this.export_form.to.max(i);
                    cx.notify()
                },
            );
            let to = self.select("ex-to", names, Some(self.export_form.to), 200., 32., true, p, cx, |this, i, cx| {
                this.export_form.to = i;
                this.export_form.from = this.export_form.from.min(i);
                cx.notify()
            });
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(13.)).child(t("From")))
                    .child(from)
                    .child(div().text_size(px(13.)).child(t("to")))
                    .child(to),
            );
        }
        if scope != "chapter" {
            let mut radios = div().flex().flex_col().gap(px(6.));
            for (v, l) in [
                ("per_chapter", t("One MP3 per chapter (folder)")),
                ("single", t("One MP3 with chapter markers")),
                ("both", t("Both")),
            ] {
                let on = self.settings.export_output == v;
                radios = radios.child(
                    div()
                        .id(eid("ex-out", v))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.export_output = v.into())),
                        )
                        .child(
                            div()
                                .size(px(16.))
                                .rounded_full()
                                .border_1()
                                .border_color(if on { p.accent } else { p.border })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(p.accent))),
                        )
                        .child(div().text_size(px(13.)).child(l)),
                );
            }
            col = col.child(caption(t("Output"), p)).child(radios);
        }
        const RATES: [i64; 3] = [64, 96, 128];
        let quality = segmented(
            "ex-kbps",
            RATES.iter().map(|b| SharedString::from(format!("{b} kbps"))).collect(),
            RATES.iter().position(|b| *b == self.settings.bitrate),
            false,
            p,
            |i| cx.listener(move |this, _, _, cx| this.set_setting(cx, |s| s.bitrate = RATES[i])),
        );
        let model = sarphat_core::models::get(&self.settings.model_id).map(|s| s.display_name).unwrap_or("");
        let voice = self.current_voice().map(|v| v.name).unwrap_or_else(|| t("No voice"));
        let folder = self.export_form.folder.to_string_lossy().into_owned();
        col = col
            .child(div().flex().items_center().gap(px(8.)).child(label(t("Quality"))).child(quality))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(label(t("Voice")))
                    .child(div().flex_1().truncate().text_size(px(13.)).child(format!("{model} · {voice}")))
                    .child(pill("ex-voice", t("Change…"), None, Btn::Default, true, p).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.sheet = Some(Sheet::Voice);
                            cx.notify()
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(label(t("Folder")))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).child(folder))
                    .child(
                        pill("ex-folder", t("Choose…"), None, Btn::Default, true, p)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_export_folder(cx))),
                    ),
            );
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
            let e = sarphat_tts::exporter::estimate(
                &lib,
                bid,
                &chapters,
                &self.settings.model_id,
                rtf,
                self.settings.bitrate as u32,
            );
            Some((e.audio_seconds, e.generate_seconds, e.bytes))
        });
        if let Some((audio, gen, bytes)) = estimate {
            col = col.child(div().p(px(10.)).rounded(px(10.)).bg(p.surface).border_1().border_color(p.border).child(
                body_text(
                    tf(
                        "About %1 of audio (%3); takes about %2 to make.",
                        &[&fmt_long(audio), &fmt_long(gen), &fmt_bytes(bytes)],
                    ),
                    p,
                ),
            ));
        }
        col.child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    pill("ex-cancel", t("Cancel"), None, Btn::Flat, false, p)
                        .on_click(cx.listener(|this, _, w, cx| this.close_sheet(w, cx))),
                )
                .child(pill("ex-start", t("Start export"), Some("share"), Btn::Primary, false, p).on_click(
                    cx.listener(|this, _, w, cx| {
                        this.start_export(cx);
                        this.close_sheet(w, cx)
                    }),
                )),
        )
        .p(px(24.))
        .into_any_element()
    }

    // ================================================================
    // Contents
    // ================================================================

    fn sheet_contents(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let tabs = segmented(
            "contents-tab",
            vec![t("Chapters").into(), t("Bookmarks").into()],
            Some(self.bookmarks_tab as usize),
            true,
            p,
            |i| {
                cx.listener(move |this, _, _, cx| {
                    this.bookmarks_tab = i == 1;
                    cx.notify()
                })
            },
        );
        let mut list = div().flex().flex_col().gap(px(2.)).pt(px(12.));
        let hover = p.surface;
        if !self.bookmarks_tab {
            let rec = self.record();
            let titles = rec.as_ref().map(|r| r.chapter_titles.clone()).unwrap_or_default();
            let exported = rec.map(|r| r.exported).unwrap_or_default();
            for (i, title) in titles.iter().enumerate() {
                let cur = i == self.chapter;
                let done = exported.contains_key(&i.to_string());
                list = list.child(
                    div()
                        .id(eid("ch", i))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(38.))
                        .px(px(10.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .when(cur, |d| d.bg(p.accent.opacity(0.10)))
                        .when(!cur, |d| d.hover(move |s| s.bg(hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sheet = None;
                            let playing = this.reader.is_playing() || this.reader.is_generating();
                            this.save_position();
                            this.open_chapter(i, 0, playing, cx)
                        }))
                        .child(muted(format!("{}", i + 1), p).w(px(24.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .when(cur, |d| d.text_color(p.accent).font_weight(FontWeight::SEMIBOLD))
                                .child(title.clone()),
                        )
                        .when(done, |d| d.child(icon("check", 14., p.success))),
                );
            }
        } else {
            let marks = self.record().map(|r| r.bookmarks).unwrap_or_default();
            if marks.is_empty() {
                list =
                    list.child(body_text(t("No bookmarks yet. Use the bookmark button while reading."), p).p(px(10.)));
            }
            for (i, m) in marks.iter().enumerate() {
                let (ch, seg) = (m.chapter, m.segment);
                list = list.child(
                    div()
                        .id(eid("bm", i))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(ch, seg, cx)))
                        .child(icon("bookmark-plus", 14., p.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_size(px(13.)).line_clamp(2).child(m.text.clone()))
                                .child(muted(tf("Chapter %1", &[&(ch + 1).to_string()]), p)),
                        )
                        .child(icon_button(eid("bm-del", i), "trash-2", p, 13.).on_click(cx.listener(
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

    // ================================================================
    // Onboarding
    // ================================================================

    fn sheet_onboarding(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap(px(12.)).child(body_text(
            t("Sarphat reads Burmese EPUB books aloud and turns them into MP3 audiobooks. Pick a voice model to start; it runs on this computer."),
            p,
        ).text_size(px(14.)).line_height(px(22.)));
        for spec in MODELS.iter() {
            let backend = self.backend_for(spec);
            let installed = download::is_installed(spec, backend, None);
            let dl = self.downloads.get(spec.id).map(|d| d.fraction);
            let size = spec
                .backend(backend)
                .map(|b| fmt_bytes(b.size(Some(&download::default_groups(b)))))
                .unwrap_or_default();
            let mid = spec.id;
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(16.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(h(spec.display_name, 15.))
                            .when(mid == NARA, |d| d.child(badge(t("Recommended"), p)))
                            .child(div().flex_1())
                            .child(
                                pill(eid("sample", mid), t("Listen"), Some("play"), Btn::Flat, true, p)
                                    .on_click(cx.listener(move |this, _, _, _| this.play_sample(mid))),
                            )
                            .child(match (installed, dl) {
                                (true, _) => pill(eid("ob-use", mid), t("Use"), None, Btn::Primary, true, p)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_model(mid, cx);
                                        this.settings.onboarded = true;
                                        this.save_settings();
                                        this.sheet = None;
                                        cx.notify()
                                    }))
                                    .into_any_element(),
                                (false, Some(f)) => div().w(px(140.)).child(progress_bar(f, p, 4.)).into_any_element(),
                                (false, None) => pill(
                                    eid("ob-dl", mid),
                                    tf("Download (%1)", &[&size]),
                                    Some("download"),
                                    Btn::Primary,
                                    true,
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.settings.model_id = mid.into();
                                    this.download_model(mid, None, cx)
                                }))
                                .into_any_element(),
                            }),
                    )
                    .child(body_text(t(spec.description), p)),
            );
        }
        body.child(div().flex().justify_end().pt(px(4.)).child(
            pill("ob-done", t("Continue"), None, Btn::Default, false, p).on_click(cx.listener(|this, _, w, cx| {
                this.settings.onboarded = true;
                this.save_settings();
                this.close_sheet(w, cx)
            })),
        ))
        .into_any_element()
    }
}

/// Bordered single-line field around a `TextInput`.
fn text_field(input: AnyElement, p: &Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .h(px(36.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(p.bg)
        .border_1()
        .border_color(p.border)
        .text_size(px(13.))
        .child(input)
}

fn shortcuts_list(p: &Palette) -> AnyElement {
    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let rows = [
        ("Space".to_string(), t("Play / pause")),
        ("← / →".into(), t("Previous / next sentence")),
        ("Shift + ← / →".into(), t("Previous / next paragraph")),
        (format!("{cmd} ← / →"), t("Previous / next chapter")),
        ("[ / ]".into(), t("Slower / faster")),
        ("J / L".into(), t("Back / forward 15 seconds")),
        (format!("{cmd}T"), t("Contents")),
        (format!("{cmd}B"), t("Bookmark")),
        (format!("{cmd}O"), t("Import EPUB")),
        (format!("{cmd},"), t("Settings")),
        ("Esc".into(), t("Close / back to library")),
        ("?".into(), t("Show shortcuts")),
    ];
    let mut list = div().flex().flex_col().rounded(px(12.)).border_1().border_color(p.border);
    for (i, (k, what)) in rows.into_iter().enumerate() {
        list = list.child(
            div()
                .flex()
                .items_center()
                .h(px(40.))
                .px(px(16.))
                .when(i > 0, |d| d.border_t_1().border_color(p.border))
                .child(div().flex_1().text_size(px(13.)).child(what))
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.))
                        .text_color(p.accent)
                        .font_family(if cfg!(target_os = "macos") { "Menlo" } else { "monospace" })
                        .child(k),
                ),
        );
    }
    list.into_any_element()
}
