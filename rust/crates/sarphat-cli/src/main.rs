//! `sarphat` command line. Same subcommands and output as the Python CLI;
//! the subcommands land phase by phase (see RUST_REWRITE_PLAN.md §9).

use std::{
    io::Write,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use sarphat_core::{
    models::{self, download, GroupMode},
    text::{make_segments, segment_params, SplitOptions, WordBreaks},
    EpubBook,
};
use sarphat_tts::{
    audio, create_engine,
    engine::{backend_available, best_backend},
    nara::frontend::EnglishWords,
    CancelToken, Engine, EngineOptions, ModelKey, Voice,
};

#[derive(Parser)]
#[command(name = "sarphat", about = "Burmese EPUB read-aloud and MP3 export", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum ModelsAction {
    List,
    Download,
    Remove,
}

#[derive(Clone, Copy, ValueEnum)]
enum English {
    Skip,
    Spell,
}

#[derive(Subcommand)]
enum Cmd {
    /// List, download or remove TTS models.
    Models {
        action: ModelsAction,
        #[arg(default_value = "nara-mini-v1")]
        model: String,
        #[arg(long)]
        backend: Option<String>,
        /// Nara voices to fetch, comma separated.
        #[arg(long)]
        voices: Option<String>,
        /// Howard GGUF quantization.
        #[arg(long, value_parser = ["Q8_0", "Q4_K_M"])]
        quant: Option<String>,
    },
    /// Speak text to a WAV file.
    Speak {
        /// The text, or "-" for stdin.
        text: String,
        #[arg(short, long, default_value = "speech.wav")]
        output: PathBuf,
        #[arg(long, default_value = "nara-mini-v1")]
        model: String,
        #[arg(long)]
        voice: Option<String>,
        #[arg(long)]
        backend: Option<String>,
        #[arg(long, value_enum, default_value = "spell")]
        english: English,
        /// Howard GGUF quantization.
        #[arg(long)]
        quant: Option<String>,
        #[arg(long)]
        seed: Option<i64>,
    },
    /// Show how text is segmented.
    Split {
        /// The text, or "-" for stdin.
        text: String,
        #[arg(long, default_value = "nara-mini-v1")]
        model: String,
    },
    /// Show an EPUB's metadata and chapters as the app reads them.
    Epub {
        epub: PathBuf,
        /// Print the full text of this chapter (1-based).
        #[arg(long)]
        chapter: Option<usize>,
    },
}

/// Python's `_human`: B, then KB/MB/GB with one decimal (powers of 1000).
fn human(n: u64) -> String {
    let mut x = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if x < 1000.0 || unit == "GB" {
            return if unit == "B" { format!("{x:.0} {unit}") } else { format!("{x:.1} {unit}") };
        }
        x /= 1000.0;
    }
    unreachable!()
}

fn spec_of(model: &str) -> Result<&'static models::ModelSpec> {
    models::get(model)
        .ok_or_else(|| anyhow!("Unknown model {model:?}; choose one of {}", models::catalog::ids().join(", ")))
}

fn cmd_models(
    action: ModelsAction,
    model: &str,
    backend: Option<String>,
    voices: Option<String>,
    quant: Option<String>,
) -> Result<()> {
    if let ModelsAction::List = action {
        for spec in models::MODELS {
            println!("{:15} {} — {} [{}]", spec.id, spec.display_name, spec.description, spec.license);
            for (b, bf) in spec.backends {
                let (ok, why) = backend_available(b);
                let inst = if bf.groups.is_empty() { vec![] } else { download::installed_groups(spec, b) };
                let state = if download::is_installed(spec, b, None) { "installed" } else { "not installed" };
                println!(
                    "   {b:5} {} {state}{}{}",
                    human(bf.size(None)),
                    if inst.is_empty() { String::new() } else { format!(" {}", inst.join(",")) },
                    if ok { String::new() } else { format!("  (unavailable: {why})") }
                );
            }
        }
        println!("Disk used: {}", human(download::disk_usage(None)));
        return Ok(());
    }
    let spec = spec_of(model)?;
    if let ModelsAction::Remove = action {
        download::remove(spec, backend.as_deref(), None)?;
        println!("Removed {}{}.", spec.display_name, backend.map(|b| format!(" {b}")).unwrap_or_default());
        return Ok(());
    }
    let backend = backend
        .as_deref()
        .and_then(|b| spec.backend_names().find(|x| *x == b))
        .or_else(|| best_backend(spec))
        .or_else(|| spec.backend_names().next())
        .unwrap();
    let bf = spec.backend(backend).unwrap();
    let groups: Option<Vec<String>> = if let Some(v) = voices {
        Some(v.split(',').map(str::to_string).collect())
    } else if let Some(q) = quant {
        Some(vec![q])
    } else if bf.group_mode == GroupMode::Any && !bf.groups.is_empty() {
        Some(vec![bf.groups[0].0.to_string()])
    } else {
        None
    };
    let groups_ref: Option<Vec<&str>> = groups.as_ref().map(|g| g.iter().map(String::as_str).collect());
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let _ = ctrlc_handler(move || c.store(true, std::sync::atomic::Ordering::SeqCst));
    let show = |p: &download::Progress| {
        let eta = p.eta_seconds().map(|s| format!(" ETA {}s", s as u64)).unwrap_or_default();
        let name: String = p.file.chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
        eprint!("\r{:5.1}% {}/{} {name:40}{eta}   ", p.fraction() * 100.0, human(p.done), human(p.total));
        let _ = std::io::stderr().flush();
    };
    match download::download(spec, backend, groups_ref.as_deref(), show, &cancel) {
        Ok(root) => {
            println!("\nInstalled to {}", root.display());
            Ok(())
        }
        Err(download::DownloadError::Cancelled) => {
            println!("\nCancelled; run again to resume.");
            std::process::exit(130)
        }
        Err(e) => Err(e.into()),
    }
}

/// Ctrl-C sets the flag once; a second Ctrl-C exits.
fn ctrlc_handler(f: impl Fn() + Send + 'static) -> Result<()> {
    ctrlc::set_handler(f).map_err(|e| anyhow!(e))
}

fn engine_and_voice(key: &ModelKey, voice_id: Option<&str>) -> Result<(Box<dyn Engine>, Voice)> {
    let mut engine = create_engine(key)?;
    engine.load(&mut |m| eprintln!("{m}"))?;
    let voices = engine.voices();
    if voices.is_empty() {
        bail!("{} has no installed voices.", engine.spec().display_name);
    }
    let voice = match voice_id {
        Some(v) => voices.iter().find(|x| x.id == v || x.name.to_lowercase() == v.to_lowercase()).cloned().ok_or_else(
            || {
                anyhow!(
                    "Unknown voice {v:?}; available: {}",
                    voices.iter().map(|x| x.id.as_str()).collect::<Vec<_>>().join(", ")
                )
            },
        )?,
        None => voices[0].clone(),
    };
    Ok((engine, voice))
}

#[allow(clippy::too_many_arguments)]
fn cmd_speak(
    text: String,
    output: PathBuf,
    model: &str,
    voice: Option<String>,
    backend: Option<String>,
    english: English,
    quant: Option<String>,
    seed: Option<i64>,
) -> Result<()> {
    let spec = spec_of(model)?;
    let key = ModelKey {
        model_id: spec.id.into(),
        backend,
        options: EngineOptions {
            english_words: match english {
                English::Skip => EnglishWords::Skip,
                English::Spell => EnglishWords::Spell,
            },
            quant,
            seed,
            threads: None,
        },
    };
    let (mut engine, voice) = engine_and_voice(&key, voice.as_deref())?;
    let text = if text == "-" { std::io::read_to_string(std::io::stdin())? } else { text };
    let p = spec.segment_params();
    let opts = SplitOptions {
        max_characters: p.max_characters,
        target_characters: p.target_characters,
        words: WordBreaks::from_env(),
    };
    let sr = engine.sample_rate();
    let cancel = CancelToken::new();
    let t0 = Instant::now();
    let mut pieces = Vec::new();
    for s in make_segments(&text, opts, p.merge_below) {
        let audio = engine.synthesize(&s.text, &voice, &cancel)?;
        eprintln!("  [{}] {:.2}s  {}", s.index, audio.len() as f64 / sr as f64, s.text);
        pieces.push((audio, s.pause_after));
    }
    let samples = audio::join(pieces.iter().map(|(a, p)| (a.as_slice(), *p)), sr);
    let elapsed = t0.elapsed().as_secs_f64();
    let dur = samples.len() as f64 / sr as f64;
    if output.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")) {
        bail!("MP3 output arrives with export (Phase 3); use a .wav path");
    }
    audio::write_wav(&output, &samples, sr)?;
    println!("Saved {dur:.2}s of audio to {} (RTF {:.2})", output.display(), elapsed / dur.max(1e-6));
    engine.close();
    if !samples.iter().all(|s| s.is_finite()) {
        std::process::exit(1);
    }
    Ok(())
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Models { action, model, backend, voices, quant } => cmd_models(action, &model, backend, voices, quant)?,
        Cmd::Speak { text, output, model, voice, backend, english, quant, seed } => {
            cmd_speak(text, output, &model, voice, backend, english, quant, seed)?
        }
        Cmd::Split { text, model } => {
            let p = segment_params(&model).with_context(|| format!("unknown model {model:?}"))?;
            let text = if text == "-" { std::io::read_to_string(std::io::stdin())? } else { text };
            let opts = SplitOptions {
                max_characters: p.max_characters,
                target_characters: p.target_characters,
                words: WordBreaks::from_env(),
            };
            for s in make_segments(&text, opts, p.merge_below) {
                println!("{}:{} [{}:{}] {}", s.paragraph, s.index, s.char_start, s.char_end, s.text);
            }
        }
        Cmd::Epub { epub, chapter } => {
            let b = EpubBook::open(&epub)?;
            if let Some(n) = chapter {
                let Some(c) = n.checked_sub(1).and_then(|i| b.chapters.get(i)) else { bail!("no chapter {n}") };
                println!("{}", c.text);
                return Ok(());
            }
            println!(
                "title:      {}\nauthor:     {}\nidentifier: {}\nlanguage:   {}",
                b.title, b.author, b.identifier, b.language
            );
            println!("cover:      {}", b.cover_path.as_deref().unwrap_or("-"));
            let p = sarphat_core::text::normalize::zawgyi_probability(
                &b.chapters.iter().map(|c| c.text.as_str()).collect::<String>(),
            );
            if p >= sarphat_core::text::normalize::ZAWGYI_THRESHOLD {
                println!("warning:    this book looks Zawgyi-encoded ({p:.2}); it is not converted yet");
            }
            for c in &b.chapters {
                println!("{:>4}  {:>7} chars  {}", c.id + 1, c.text.chars().count(), c.title);
            }
        }
    }
    Ok(())
}
