//! Phase 0 spike B (GPUI): can a native GPUI view replace the web-view book
//! page? It checks four things:
//!
//! 1. Burmese shapes correctly with the bundled fonts (Noto Sans Myanmar, Padauk).
//! 2. One segment (a character range inside a paragraph) is highlighted.
//! 3. A click on the text finds the segment under the pointer.
//! 4. A long chapter scrolls smoothly in a virtualized list, and "scroll to
//!    segment" works.
//!
//! Input is the `setSegments` payload that `dump_chapters.py` writes:
//! `{"paragraphs": [text], "segments": [[paragraph, char_start, char_end]]}`.
//!
//!   cargo run -p gpui-reader -- [chapter.json] [--repeat N] [--font Padauk] [--play]
//!
//! `--play` advances the highlight every 400 ms and scrolls to keep it visible,
//! which simulates read-along. `--quit-after S` exits after S seconds and prints
//! timing stats.

use std::{
    borrow::Cow,
    ops::Range,
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{
    div, font, list, prelude::*, px, rgb, size, App, Application, Bounds, Context, ElementId, Font, FontWeight,
    HighlightStyle, InteractiveText, ListAlignment, ListState, Pixels, SharedString, StyledText, TextRun, Window,
    WindowBounds, WindowOptions,
};
use serde::Deserialize;

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

#[derive(Deserialize)]
struct Payload {
    paragraphs: Vec<String>,
    segments: Vec<(usize, usize, usize)>,
}

/// One paragraph with its segments as byte ranges (the payload uses Python
/// code-point offsets; GPUI uses UTF-8 byte ranges).
struct Para {
    text: SharedString,
    segs: Vec<(usize, Range<usize>)>, // (global segment index, byte range)
    /// Line-break opportunities (UAX #14 + ICU4X Burmese dictionary/LSTM), byte offsets.
    breaks: Vec<usize>,
    /// Lines laid out for a given width: (width, byte ranges).
    lines: Option<(Pixels, Vec<Range<usize>>)>,
}

fn line_breaks(text: &str) -> Vec<usize> {
    static SEG: std::sync::OnceLock<icu_segmenter::LineSegmenterBorrowed<'static>> = std::sync::OnceLock::new();
    SEG.get_or_init(|| icu_segmenter::LineSegmenter::new_auto(Default::default())).segment_str(text).collect()
}

/// Greedy line filling over break opportunities, measured with real shaped widths
/// (GPUI's own wrapper measures char by char and may split a Burmese cluster).
fn layout_lines(para: &Para, font: &Font, size: Pixels, width: Pixels, window: &mut Window) -> Vec<Range<usize>> {
    let text: &str = &para.text;
    let measure = |r: Range<usize>, window: &mut Window| -> Pixels {
        let run = TextRun { len: r.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(SharedString::from(text[r].to_string()), size, &[run], None).width
    };
    let mut lines = Vec::new();
    let mut line_start = 0;
    let mut last_ok = 0; // furthest break that still fits
    let mut prev = 0;
    for &b in para.breaks.iter().filter(|&&b| b > 0) {
        // Ignore trailing spaces when checking the fit.
        let end = line_start + text[line_start..b].trim_end().len();
        if measure(line_start..end, window) > width && last_ok > line_start {
            lines.push(line_start..last_ok);
            line_start = last_ok;
        }
        last_ok = b;
        prev = b;
    }
    let _ = prev;
    if line_start < text.len() {
        lines.push(line_start..text.len());
    }
    lines
}

fn byte_range(text: &str, start: usize, end: usize) -> Range<usize> {
    let mut idx = text.char_indices().map(|(b, _)| b).chain(std::iter::once(text.len()));
    let s = idx.nth(start).unwrap_or(text.len());
    let e = if end > start { idx.nth(end - start - 1).unwrap_or(text.len()) } else { s };
    s..e
}

fn load(path: &PathBuf, repeat: usize) -> (Vec<Para>, Vec<usize>) {
    let p: Payload = serde_json::from_str(&std::fs::read_to_string(path).expect("read chapter json")).expect("json");
    let mut paras = Vec::new();
    let mut seg_para = Vec::new(); // segment index -> paragraph index
    for r in 0..repeat {
        let base = paras.len();
        for t in &p.paragraphs {
            paras.push(Para { text: t.clone().into(), segs: Vec::new(), breaks: line_breaks(t), lines: None });
        }
        for &(pi, a, b) in &p.segments {
            let para = &mut paras[base + pi];
            let range = byte_range(&para.text, a, b);
            para.segs.push((seg_para.len(), range));
            seg_para.push(base + pi);
        }
        let _ = r;
    }
    (paras, seg_para)
}

struct Reader {
    paras: Vec<Para>,
    seg_para: Vec<usize>,
    current: Option<usize>,
    list: ListState,
    font: SharedString,
    status: SharedString,
    started: Instant,
    frames: u32,
}

impl Reader {
    fn set_current(&mut self, seg: usize, cx: &mut Context<Self>) {
        let seg = seg.min(self.seg_para.len().saturating_sub(1));
        // `list` caches rendered items: re-render only the paragraphs whose
        // highlight changed (the old one and the new one).
        let old = self.current.map(|s| self.seg_para[s]);
        self.current = Some(seg);
        let p = self.seg_para[seg];
        for ix in old.into_iter().chain(Some(p)) {
            self.list.splice(ix..ix + 1, 1);
        }
        // Item-based jump when the target is far from the top item: it does not
        // depend on measured heights (scroll_to_reveal_item counts unmeasured
        // items as zero height and lands short). Near jumps keep the smooth reveal.
        let top = self.list.logical_scroll_top().item_ix;
        if p < top || p > top + 8 {
            self.list.scroll_to(gpui::ListOffset { item_ix: p.saturating_sub(1), offset_in_item: px(0.) });
        } else {
            self.list.scroll_to_reveal_item(p);
        }
        self.status = format!("segment {seg} / {} (paragraph {p})", self.seg_para.len()).into();
        cx.notify();
    }

    fn render_para(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if std::env::var_os("SPIKE_DEBUG").is_some() {
            eprintln!("render ix {ix} current_para {:?}", self.current.map(|c| self.seg_para[c]));
        }
        let heading = ix == 0;
        let size = if heading { px(28.) } else { px(20.) };
        let mut f = font(self.font.clone());
        if heading {
            f.weight = FontWeight::BOLD;
        }
        let width = window.viewport_size().width - px(2. * 56.);
        let stale = self.paras[ix].lines.as_ref().is_none_or(|(w, _)| (*w - width).abs() > px(0.5));
        if stale {
            let lines = layout_lines(&self.paras[ix], &f, size, width, window);
            self.paras[ix].lines = Some((width, lines));
        }
        let para = &self.paras[ix];
        let lines = para.lines.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        let highlight = HighlightStyle { background_color: Some(gpui::rgba(0x1f6f782e).into()), ..Default::default() };
        let entity = cx.entity();
        let mut col = div()
            .px(px(56.))
            .pb(px(14.))
            .text_size(size)
            .when(heading, |d| d.font_weight(FontWeight::BOLD).pt(px(24.)))
            .line_height(px(if heading { 48. } else { 40. }))
            .whitespace_nowrap()
            .flex()
            .flex_col();
        for (ln, line) in lines.iter().enumerate() {
            // Segment pieces that fall on this line, in line-local byte offsets.
            let mut clicks = Vec::new();
            let mut globals = Vec::new();
            let mut highs = Vec::new();
            for (g, r) in &para.segs {
                let a = r.start.max(line.start);
                let b = r.end.min(line.end);
                if a < b {
                    let local = a - line.start..b - line.start;
                    if Some(*g) == self.current {
                        highs.push((local.clone(), highlight));
                    }
                    clicks.push(local);
                    globals.push(*g);
                }
            }
            if !highs.is_empty() && std::env::var_os("SPIKE_DEBUG").is_some() {
                eprintln!("render para {ix} line {ln} highlight {:?}", highs.iter().map(|h| h.0.clone()).collect::<Vec<_>>());
            }
            let text = SharedString::from(para.text[line.clone()].to_string());
            let entity = entity.clone();
            let id = ElementId::NamedInteger("line".into(), (ix * 10_000 + ln) as u64);
            col = col.child(InteractiveText::new(id, StyledText::new(text).with_highlights(highs)).on_click(clicks, move |i, _w, cx| {
                let seg = globals[i];
                entity.update(cx, |this, cx| {
                    this.set_current(seg, cx);
                    println!("SPIKE clicked segment {seg}");
                });
            }));
        }
        col.into_any_element()
    }
}

impl Render for Reader {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x1b1f1f))
            .font_family(self.font.clone())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0xdddddd))
                    .text_size(px(13.))
                    .child(format!("font: {}", self.font))
                    .child(self.status.clone()),
            )
            .child(
                list(self.list.clone(), cx.processor(|this, ix, window, cx| this.render_para(ix, window, cx)))
                    .flex_1()
                    .pt_4(),
            )
    }
}

fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args
        .iter()
        .take_while(|a| !a.starts_with("--"))
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../out/book/0.json")));
    let repeat: usize = arg(&args, "--repeat").unwrap_or(1);
    let font: String = arg(&args, "--font").unwrap_or_else(|| "Noto Sans Myanmar".into());
    let play = args.iter().any(|a| a == "--play");
    let quit_after: Option<f32> = arg(&args, "--quit-after");
    let start_seg: Option<usize> = arg(&args, "--seg");

    let t0 = Instant::now();
    let (paras, seg_para) = load(&path, repeat);
    println!("SPIKE loaded {} paragraphs, {} segments in {:?}", paras.len(), seg_para.len(), t0.elapsed());

    Application::new().run(move |cx: &mut App| {
        let fonts = ["NotoSansMyanmar-Variable.ttf", "Padauk-Regular.ttf", "Padauk-Bold.ttf"]
            .iter()
            .map(|f| Cow::Owned(std::fs::read(format!("{REPO}/sarphat/ui/fonts/{f}")).expect("font")))
            .collect();
        cx.text_system().add_fonts(fonts).expect("add fonts");
        println!("SPIKE font families: {:?}", cx.text_system().all_font_names().into_iter().filter(|n| n.contains("Myanmar") || n.contains("Padauk")).collect::<Vec<_>>());

        let bounds = Bounds::centered(None, size(px(900.), px(820.)), cx);
        let window = cx
            .open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                |_, cx| {
                    let n = paras.len();
                    cx.new(|_| Reader {
                        paras,
                        seg_para,
                        current: None,
                        list: ListState::new(n, ListAlignment::Top, px(800.)),
                        font: font.into(),
                        status: "ready".into(),
                        started: Instant::now(),
                        frames: 0,
                    })
                },
            )
            .expect("window");
        cx.activate(true);

        let reader = window.update(cx, |_, _, cx| cx.entity()).expect("entity");
        if let Some(s) = start_seg {
            reader.update(cx, |r, cx| r.set_current(s, cx));
        }
        cx.spawn(async move |cx| {
            let mut i = start_seg.unwrap_or(0);
            loop {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let done = reader
                    .update(cx, |r, cx| {
                        if play && i < r.seg_para.len() {
                            r.set_current(i, cx);
                            i += 1;
                        }
                        let secs = r.started.elapsed().as_secs_f32();
                        if quit_after.is_some_and(|q| secs >= q) {
                            println!("SPIKE frames={} in {secs:.1}s (renders of the root view, not GPU frames)", r.frames);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(true);
                if done {
                    cx.update(|cx| cx.quit()).ok();
                    break;
                }
            }
        })
        .detach();
    });
}
