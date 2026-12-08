//! `sarphat` command line. Same subcommands and output as the Python CLI;
//! the subcommands land phase by phase (see RUST_REWRITE_PLAN.md §9).

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use sarphat_core::{
    text::{make_segments, segment_params, SplitOptions, WordBreaks},
    EpubBook,
};

#[derive(Parser)]
#[command(name = "sarphat", about = "Burmese EPUB read-aloud and MP3 export", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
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

fn main() -> Result<()> {
    match Cli::parse().cmd {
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
