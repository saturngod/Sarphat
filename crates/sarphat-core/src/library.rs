//! Imported EPUBs, copied into the data dir, with a `library.json` index in
//! the same format as the Python app.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{epub::EpubBook, paths, EpubError};

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub chapter: usize,
    pub segment: usize,
    pub text: String,
    #[serde(default)]
    pub note: String,
    /// "" = bookmark, else highlight colour (yellow/green/blue/pink).
    #[serde(default)]
    pub color: String,
    #[serde(default = "now")]
    pub created: f64,
}

impl Bookmark {
    pub fn new(chapter: usize, segment: usize, text: impl Into<String>) -> Self {
        Self { chapter, segment, text: text.into(), note: String::new(), color: String::new(), created: now() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookRecord {
    pub id: String,
    pub title: String,
    pub author: String,
    #[serde(default)]
    pub identifier: String,
    #[serde(default)]
    pub chapter_titles: Vec<String>,
    #[serde(default)]
    pub last_chapter: usize,
    #[serde(default)]
    pub last_segment: usize,
    #[serde(default)]
    pub last_scroll: f64,
    #[serde(default = "now")]
    pub added: f64,
    #[serde(default)]
    pub last_opened: f64,
    #[serde(default)]
    pub finished: bool,
    /// Chapter index (as a string, JSON keys) → "done" or the exported MP3's path.
    #[serde(default)]
    pub exported: IndexMap<String, String>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    /// "skip" | "spell": how Nara handles English words in this book.
    #[serde(default = "default_english")]
    pub english_words: String,
    /// Chapter character counts (code points), for progress and time estimates.
    #[serde(default)]
    pub chapter_chars: Vec<usize>,
    /// Keys this version does not know, kept on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn default_english() -> String {
    "spell".into()
}

impl BookRecord {
    pub fn progress(&self) -> f64 {
        if self.finished {
            return 1.0;
        }
        let total: usize = self.chapter_chars.iter().sum();
        let total = if total == 0 { 1 } else { total };
        let done: usize = self.chapter_chars.iter().take(self.last_chapter).sum();
        (done as f64 / total as f64).min(1.0)
    }
}

/// The library. Clone-free; share it behind an `Arc` if needed.
pub struct Library {
    pub directory: PathBuf,
    pub books: Vec<BookRecord>,
    cache: Mutex<HashMap<String, Arc<EpubBook>>>,
    /// A `note_position` is not on disk yet.
    unsaved: AtomicBool,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(transparent)]
    Epub(#[from] EpubError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Library {
    pub fn open_default() -> Self {
        Self::open(paths::library_dir())
    }

    pub fn open(directory: impl Into<PathBuf>) -> Self {
        let directory = directory.into();
        let _ = std::fs::create_dir_all(&directory);
        let raw: Value = paths::read_json(&directory.join("library.json"), Value::Array(vec![]));
        // Skip entries that do not parse, like the Python loader.
        let books = raw
            .as_array()
            .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
            .unwrap_or_default();
        Self { directory, books, cache: Mutex::new(HashMap::new()), unsaved: AtomicBool::new(false) }
    }

    pub fn index_path(&self) -> PathBuf {
        self.directory.join("library.json")
    }

    pub fn file_path(&self, book_id: &str) -> PathBuf {
        self.directory.join(format!("{book_id}.epub"))
    }

    pub fn record(&self, book_id: &str) -> Option<&BookRecord> {
        self.books.iter().find(|b| b.id == book_id)
    }

    fn record_mut(&mut self, book_id: &str) -> Option<&mut BookRecord> {
        self.books.iter_mut().find(|b| b.id == book_id)
    }

    pub fn find_duplicate(&self, identifier: &str, title: &str, author: &str) -> Option<&BookRecord> {
        self.books.iter().find(|b| {
            if !identifier.is_empty() {
                b.identifier == identifier
            } else {
                b.title == title && b.author == author
            }
        })
    }

    /// Up to `n` opened, unfinished books, most recent first.
    pub fn recent(&self, n: usize) -> Vec<&BookRecord> {
        let mut opened: Vec<&BookRecord> = self.books.iter().filter(|b| b.last_opened != 0.0 && !b.finished).collect();
        opened.sort_by(|a, b| b.last_opened.total_cmp(&a.last_opened));
        opened.truncate(n);
        opened
    }

    /// Parse, copy into the library and index. A duplicate (same OPF
    /// identifier, or same title and author without one) returns the existing record.
    pub fn import_book(&mut self, source: &Path, allow_duplicate: bool) -> Result<BookRecord, LibraryError> {
        let book = EpubBook::open(source)?;
        if !allow_duplicate {
            if let Some(dup) = self.find_duplicate(&book.identifier, &book.title, &book.author) {
                return Ok(dup.clone());
            }
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        let dest = self.file_path(&id);
        std::fs::copy(source, &dest)?;
        let book = EpubBook::open(&dest)?;
        let record = BookRecord {
            id: id.clone(),
            title: book.title.clone(),
            author: book.author.clone(),
            identifier: book.identifier.clone(),
            chapter_titles: book.chapters.iter().map(|c| c.title.clone()).collect(),
            chapter_chars: book.chapters.iter().map(|c| c.text.chars().count()).collect(),
            last_chapter: 0,
            last_segment: 0,
            last_scroll: 0.0,
            added: now(),
            last_opened: 0.0,
            finished: false,
            exported: IndexMap::new(),
            bookmarks: Vec::new(),
            english_words: default_english(),
            extra: Map::new(),
        };
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(id, Arc::new(book));
        self.books.push(record.clone());
        self.save()?;
        Ok(record)
    }

    /// The parsed book, opened once and cached.
    pub fn book(&self, book_id: &str) -> Result<Arc<EpubBook>, EpubError> {
        if let Some(b) = self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(book_id) {
            return Ok(b.clone());
        }
        let b = Arc::new(EpubBook::open(self.file_path(book_id))?);
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).insert(book_id.to_string(), b.clone());
        Ok(b)
    }

    /// Change a record; saves only if something changed (or a noted position is unsaved).
    pub fn update(&mut self, book_id: &str, f: impl FnOnce(&mut BookRecord)) -> std::io::Result<()> {
        let Some(rec) = self.record_mut(book_id) else { return Ok(()) };
        let before = rec.clone();
        f(rec);
        if *rec != before || self.unsaved.load(Ordering::Relaxed) {
            self.save()?;
        }
        Ok(())
    }

    pub fn set_position(
        &mut self,
        book_id: &str,
        chapter: usize,
        segment: usize,
        scroll: Option<f64>,
    ) -> std::io::Result<()> {
        self.update(book_id, |r| {
            r.last_chapter = chapter;
            r.last_segment = segment;
            if let Some(s) = scroll {
                r.last_scroll = s;
            }
        })
    }

    /// `set_position` without writing the index: it is called for every spoken
    /// sentence. `flush`, or any other save, puts it on disk.
    pub fn note_position(&mut self, book_id: &str, chapter: usize, segment: usize) {
        if let Some(r) = self.record_mut(book_id) {
            if (r.last_chapter, r.last_segment) != (chapter, segment) {
                (r.last_chapter, r.last_segment) = (chapter, segment);
                self.unsaved.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Save noted positions, if there are any.
    pub fn flush(&self) -> std::io::Result<()> {
        if self.unsaved.load(Ordering::Relaxed) {
            self.save()?;
        }
        Ok(())
    }

    pub fn mark_opened(&mut self, book_id: &str) -> std::io::Result<()> {
        self.update(book_id, |r| r.last_opened = now())
    }

    pub fn set_exported(&mut self, book_id: &str, chapter: usize, value: Option<&str>) -> std::io::Result<()> {
        let Some(rec) = self.record_mut(book_id) else { return Ok(()) };
        match value {
            None => {
                rec.exported.shift_remove(&chapter.to_string());
            }
            Some(v) => {
                rec.exported.insert(chapter.to_string(), v.to_string());
            }
        }
        self.save()
    }

    pub fn add_bookmark(&mut self, book_id: &str, mark: Bookmark) -> std::io::Result<()> {
        let Some(rec) = self.record_mut(book_id) else { return Ok(()) };
        rec.bookmarks.push(mark);
        self.save()
    }

    pub fn remove_bookmark(&mut self, book_id: &str, index: usize) -> std::io::Result<()> {
        let Some(rec) = self.record_mut(book_id) else { return Ok(()) };
        if index < rec.bookmarks.len() {
            rec.bookmarks.remove(index);
            self.save()?;
        }
        Ok(())
    }

    pub fn remove(&mut self, book_id: &str) -> std::io::Result<()> {
        self.books.retain(|b| b.id != book_id);
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).remove(book_id);
        let _ = std::fs::remove_file(self.file_path(book_id));
        self.save()
    }

    pub fn save(&self) -> std::io::Result<()> {
        paths::atomic_write_json(&self.index_path(), &self.books)?;
        self.unsaved.store(false, Ordering::Relaxed);
        Ok(())
    }
}
