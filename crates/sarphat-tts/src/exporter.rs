//! Chapter / whole-book MP3 export as a background job queue with resume
//! (port of `sarphat/exporter.py`).
//!
//! - Output: one MP3 per chapter in `<folder>/<Book title>/NN - <Chapter>.mp3`,
//!   and/or one combined MP3 with ID3 CHAP/CTOC chapter marks.
//! - Resume: finished chapter files are skipped; synthesized segments are cached
//!   as float32 `.npy` in `cache/export/<book>/<model-voice>/<chapter>/` (the same
//!   files as the Python app) until every file that needs them is written.
//! - Shares the single TTS worker at export priority; while the reader plays the
//!   export pauses or slows down (setting).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use sarphat_core::{
    models, paths, py,
    text::{make_segments, SplitOptions, WordBreaks, PARAGRAPH_PAUSE},
    Library,
};

use crate::{
    audio::{self, chapter_file_name, npy, safe_file_name, ChapterMark, Mp3Writer, Tags},
    engine::{CancelToken, EngineError, Voice},
    worker::{Priority, Worker},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    PerChapter,
    Single,
    Both,
}

impl Output {
    fn per_chapter(self) -> bool {
        matches!(self, Output::PerChapter | Output::Both)
    }
    fn single(self) -> bool {
        matches!(self, Output::Single | Output::Both)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_active(self) -> bool {
        matches!(self, JobStatus::Queued | JobStatus::Running | JobStatus::Paused)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChapterStatus {
    Queued,
    Exporting,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterState {
    pub state: ChapterStatus,
    pub progress: f64,
    pub error: String,
}

/// What an export does while the reader is playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhilePlaying {
    Pause,
    Slow,
}

#[derive(Debug, Clone)]
pub struct ExportJob {
    pub id: String,
    pub book_id: String,
    pub book_title: String,
    pub chapters: Vec<usize>,
    pub folder: PathBuf,
    pub output: Output,
    pub bitrate: u32,
    pub model_id: String,
    pub voice: Voice,
    pub paragraph_pause: f64,
    pub status: JobStatus,
    pub error: String,
    pub chapter_states: BTreeMap<usize, ChapterState>,
    pub audio_seconds: f64,
    pub gen_seconds: f64,
    pub chars_done: usize,
    pub chars_total: usize,
    pub outputs: Vec<PathBuf>,
    pub cancel: CancelToken,
    /// Held back while the reader plays ("pause" mode).
    pub waiting_for_reader: bool,
}

impl ExportJob {
    pub fn book_folder(&self) -> PathBuf {
        self.folder.join(safe_file_name(&self.book_title, 80))
    }
    pub fn progress(&self) -> f64 {
        if self.chars_total == 0 {
            0.0
        } else {
            self.chars_done as f64 / self.chars_total as f64
        }
    }
    pub fn done_count(&self) -> usize {
        self.chapter_states.values().filter(|s| matches!(s.state, ChapterStatus::Done | ChapterStatus::Skipped)).count()
    }
    pub fn eta_seconds(&self) -> Option<f64> {
        if self.chars_done == 0 || self.gen_seconds == 0.0 {
            return None;
        }
        Some(self.gen_seconds / self.chars_done as f64 * (self.chars_total - self.chars_done) as f64)
    }
}

/// Rough numbers for the Export sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Estimate {
    pub chapters: usize,
    pub audio_seconds: f64,
    pub generate_seconds: f64,
    pub bytes: u64,
}

pub fn estimate(
    library: &Library,
    book_id: &str,
    chapters: &[usize],
    model_id: &str,
    rtf: Option<f64>,
    bitrate: u32,
) -> Estimate {
    let chars: usize =
        library.record(book_id).map(|r| chapters.iter().filter_map(|&c| r.chapter_chars.get(c)).sum()).unwrap_or(0);
    let audio = chars as f64 * 0.075; // measured average for Burmese speech
    let rtf = rtf.unwrap_or(if model_id == "nara-mini-v1" {
        0.25
    } else if model_id == "neutts-mini-1" {
        0.15 // 0.06 on an M1 Pro
    } else if models::catalog::is_apple_silicon() {
        0.8
    } else {
        2.5
    });
    Estimate {
        chapters: chapters.len(),
        audio_seconds: audio,
        generate_seconds: audio * rtf,
        bytes: (audio * bitrate as f64 * 1000.0 / 8.0) as u64,
    }
}

pub type JobRef = Arc<Mutex<ExportJob>>;
/// Reader audio for (book, chapter, model, voice) when the whole chapter is ready.
pub type ReaderAudio = Box<dyn Fn(&str, usize, &str, &str) -> Option<Vec<(Vec<f32>, f64)>> + Send + Sync>;
type ChangeFn = Box<dyn Fn(&ExportJob) + Send>;

struct Inner {
    library: Arc<Mutex<Library>>,
    worker: Arc<Worker>,
    reader_playing: Box<dyn Fn() -> bool + Send + Sync>,
    while_playing: Box<dyn Fn() -> WhilePlaying + Send + Sync>,
    reader_audio: Option<ReaderAudio>,
    jobs: Mutex<Vec<JobRef>>,
    paused: Mutex<bool>,
    cv: Condvar,
    running: Mutex<bool>,
    on_change: Mutex<ChangeFn>,
}

#[derive(Clone)]
pub struct Exporter {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

enum Stop {
    Cancelled,
    Failed(String),
}

impl From<EngineError> for Stop {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::Cancelled => Stop::Cancelled,
            EngineError::Failed(m) => Stop::Failed(m),
        }
    }
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Self {
        Stop::Failed(e.to_string())
    }
}

impl Exporter {
    pub fn new(library: Arc<Mutex<Library>>, worker: Arc<Worker>) -> Self {
        Self::with_reader(library, worker, Box::new(|| false), Box::new(|| WhilePlaying::Pause), None)
    }

    pub fn with_reader(
        library: Arc<Mutex<Library>>,
        worker: Arc<Worker>,
        reader_playing: Box<dyn Fn() -> bool + Send + Sync>,
        while_playing: Box<dyn Fn() -> WhilePlaying + Send + Sync>,
        reader_audio: Option<ReaderAudio>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                library,
                worker,
                reader_playing,
                while_playing,
                reader_audio,
                jobs: Mutex::new(Vec::new()),
                paused: Mutex::new(false),
                cv: Condvar::new(),
                running: Mutex::new(false),
                on_change: Mutex::new(Box::new(|_| {})),
            }),
        }
    }

    /// Called with the job (locked) after every change, from the export thread.
    /// The callback must not lock the job again.
    pub fn on_change(&self, f: impl Fn(&ExportJob) + Send + 'static) {
        *lock(&self.inner.on_change) = Box::new(f);
    }

    fn changed(&self, job: &ExportJob) {
        (lock(&self.inner.on_change))(job);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue(
        &self,
        book_id: &str,
        chapters: &[usize],
        folder: &Path,
        model_id: &str,
        voice: &Voice,
        output: Output,
        bitrate: u32,
        paragraph_pause: f64,
    ) -> Result<JobRef, String> {
        let (title, chapters, chars_total) = {
            let lib = lock(&self.inner.library);
            let rec = lib.record(book_id).ok_or("The book was removed from the library.")?;
            let mut cs: Vec<usize> = chapters.iter().copied().filter(|&c| c < rec.chapter_titles.len()).collect();
            cs.sort_unstable();
            cs.dedup();
            let total = cs.iter().filter_map(|&c| rec.chapter_chars.get(c)).sum();
            (rec.title.clone(), cs, total)
        };
        let job = ExportJob {
            id: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            book_id: book_id.into(),
            book_title: title,
            chapter_states: chapters
                .iter()
                .map(|&c| (c, ChapterState { state: ChapterStatus::Queued, progress: 0.0, error: String::new() }))
                .collect(),
            chapters,
            folder: folder.to_path_buf(),
            output,
            bitrate,
            model_id: model_id.into(),
            voice: voice.clone(),
            paragraph_pause,
            status: JobStatus::Queued,
            error: String::new(),
            audio_seconds: 0.0,
            gen_seconds: 0.0,
            chars_done: 0,
            chars_total,
            outputs: Vec::new(),
            cancel: CancelToken::new(),
            waiting_for_reader: false,
        };
        let job = Arc::new(Mutex::new(job));
        lock(&self.inner.jobs).push(job.clone());
        self.inner.cv.notify_all();
        {
            let mut running = lock(&self.inner.running);
            if !*running {
                *running = true;
                let me = self.clone();
                std::thread::Builder::new().name("exporter".into()).spawn(move || me.run()).unwrap();
            }
        }
        self.changed(&lock(&job));
        Ok(job)
    }

    pub fn jobs(&self) -> Vec<JobRef> {
        lock(&self.inner.jobs).clone()
    }

    pub fn active_jobs(&self) -> Vec<JobRef> {
        self.jobs().into_iter().filter(|j| lock(j).status.is_active()).collect()
    }

    pub fn pause(&self) {
        *lock(&self.inner.paused) = true;
        for j in self.active_jobs() {
            let mut j = lock(&j);
            j.status = JobStatus::Paused;
            self.changed(&j);
        }
    }

    pub fn resume(&self) {
        *lock(&self.inner.paused) = false;
        self.inner.cv.notify_all();
        for j in self.active_jobs() {
            let mut j = lock(&j);
            if j.status == JobStatus::Paused {
                j.status = JobStatus::Running;
            }
            self.changed(&j);
        }
    }

    pub fn is_paused(&self) -> bool {
        *lock(&self.inner.paused)
    }

    pub fn cancel(&self, job_id: Option<&str>) {
        for j in self.jobs() {
            let mut j = lock(&j);
            if job_id.is_none_or(|id| id == j.id) && j.status.is_active() {
                j.cancel.cancel();
                j.status = JobStatus::Cancelled;
                self.changed(&j);
            }
        }
        self.inner.cv.notify_all();
    }

    /// ("none"|"queued"|"exporting"|"done"|"failed", progress) for the contents drawer.
    pub fn chapter_status(&self, book_id: &str, chapter: usize) -> (&'static str, f64) {
        for j in self.jobs().iter().rev() {
            let j = lock(j);
            if j.book_id == book_id && j.status != JobStatus::Cancelled {
                if let Some(s) = j.chapter_states.get(&chapter) {
                    let name = match s.state {
                        ChapterStatus::Queued => "queued",
                        ChapterStatus::Exporting => "exporting",
                        ChapterStatus::Done | ChapterStatus::Skipped => "done",
                        ChapterStatus::Failed => "failed",
                    };
                    return (name, s.progress);
                }
            }
        }
        let lib = lock(&self.inner.library);
        if lib.record(book_id).is_some_and(|r| r.exported.contains_key(&chapter.to_string())) {
            return ("done", 1.0);
        }
        ("none", 0.0)
    }

    /// Block until no job is active (CLI). False on timeout.
    pub fn wait(&self, timeout: Option<Duration>) -> bool {
        let end = timeout.map(|t| Instant::now() + t);
        while !self.active_jobs().is_empty() {
            if end.is_some_and(|e| Instant::now() > e) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    // ---- export thread ------------------------------------------------------

    fn run(&self) {
        loop {
            let next = {
                let jobs = lock(&self.inner.jobs);
                jobs.iter().find(|j| matches!(lock(j).status, JobStatus::Queued | JobStatus::Paused)).cloned()
            };
            let Some(job) = next else {
                *lock(&self.inner.running) = false;
                // A job may have arrived between the search and the flag; pick it up.
                if self.jobs().iter().any(|j| lock(j).status == JobStatus::Queued) {
                    let mut running = lock(&self.inner.running);
                    if !*running {
                        *running = true;
                        continue;
                    }
                }
                return;
            };
            {
                let mut j = lock(&job);
                j.status = JobStatus::Running;
                self.changed(&j);
            }
            let result = self.run_job(&job);
            let mut j = lock(&job);
            match result {
                Ok(()) if !j.cancel.is_cancelled() => j.status = JobStatus::Done,
                Ok(()) | Err(Stop::Cancelled) => j.status = JobStatus::Cancelled,
                Err(Stop::Failed(e)) => {
                    j.status = JobStatus::Failed;
                    j.error = e;
                }
            }
            self.changed(&j);
        }
    }

    /// Honour pause and the reader having priority.
    fn gate(&self, job: &JobRef) -> Result<(), Stop> {
        loop {
            if lock(job).cancel.is_cancelled() {
                return Err(Stop::Cancelled);
            }
            {
                let paused = lock(&self.inner.paused);
                if *paused {
                    let _ = self.inner.cv.wait_timeout(paused, Duration::from_millis(250));
                    continue;
                }
            }
            if (self.inner.reader_playing)() {
                if (self.inner.while_playing)() == WhilePlaying::Pause {
                    let mut j = lock(job);
                    if !j.waiting_for_reader {
                        j.waiting_for_reader = true;
                        self.changed(&j);
                    }
                    drop(j);
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
                std::thread::sleep(Duration::from_millis(500)); // "slow": room for the reader
            }
            let mut j = lock(job);
            if j.waiting_for_reader {
                j.waiting_for_reader = false;
                self.changed(&j);
            }
            return Ok(());
        }
    }

    fn cache_dir(job: &ExportJob, chapter: usize) -> PathBuf {
        let key = format!("{}-{}", job.model_id, job.voice.id.replace(':', "_"));
        paths::cache_dir().join("export").join(&job.book_id).join(key).join(chapter.to_string())
    }

    /// Synthesized (samples, pause) pieces for one chapter, using and filling the cache.
    fn chapter_audio(
        &self,
        job: &JobRef,
        chapter: usize,
        text: &str,
        progress: &dyn Fn(f64),
    ) -> Result<Vec<(Vec<f32>, f64)>, Stop> {
        let (book_id, model_id, voice, paragraph_pause, cancel, cache) = {
            let j = lock(job);
            (
                j.book_id.clone(),
                j.model_id.clone(),
                j.voice.clone(),
                j.paragraph_pause,
                j.cancel.clone(),
                Self::cache_dir(&j, chapter),
            )
        };
        if let Some(reuse) = &self.inner.reader_audio {
            if let Some(pieces) = reuse(&book_id, chapter, &model_id, &voice.id) {
                progress(1.0);
                return Ok(pieces);
            }
        }
        let spec = models::get(&model_id).ok_or_else(|| Stop::Failed(format!("Unknown model {model_id:?}")))?;
        let p = spec.segment_params();
        let opts = SplitOptions {
            max_characters: p.max_characters,
            target_characters: p.target_characters,
            words: WordBreaks::from_env(),
        };
        let segments = make_segments(text, opts, p.merge_below);
        std::fs::create_dir_all(&cache)?;
        let mut pieces = Vec::with_capacity(segments.len());
        let rate = self.inner.worker.info().sample_rate.unwrap_or(spec.sample_rate) as f64;
        for (k, seg) in segments.iter().enumerate() {
            let pause = if seg.pause_after >= PARAGRAPH_PAUSE { paragraph_pause } else { seg.pause_after };
            let f = cache.join(format!("{k:05}.npy"));
            let audio = match npy::load(&f) {
                Ok(a) => a,
                Err(_) => {
                    self.gate(job)?;
                    let out = self
                        .inner
                        .worker
                        .synthesize(&seg.text, &voice, Priority::EXPORT, Some(cancel.clone()))
                        .wait()?;
                    lock(job).gen_seconds += out.elapsed.as_secs_f64();
                    npy::save(&f, &out.samples)?;
                    out.samples
                }
            };
            {
                let mut j = lock(job);
                j.audio_seconds += audio.len() as f64 / rate;
                j.chars_done += py::len(&seg.text);
            }
            pieces.push((audio, pause));
            progress((k + 1) as f64 / segments.len() as f64);
        }
        Ok(pieces)
    }

    fn run_job(&self, job: &JobRef) -> Result<(), Stop> {
        let (book_id, model_id, voice_name, output, bitrate, book_folder, chapters) = {
            let j = lock(job);
            (
                j.book_id.clone(),
                j.model_id.clone(),
                j.voice.name.clone(),
                j.output,
                j.bitrate,
                j.book_folder(),
                j.chapters.clone(),
            )
        };
        let (rec, book) = {
            let lib = lock(&self.inner.library);
            let rec =
                lib.record(&book_id).cloned().ok_or(Stop::Failed("The book was removed from the library.".into()))?;
            let book = lib.book(&book_id).map_err(|e| Stop::Failed(e.to_string()))?;
            (rec, book)
        };
        let spec = models::get(&model_id).ok_or_else(|| Stop::Failed(format!("Unknown model {model_id:?}")))?;
        let sr = self.inner.worker.info().sample_rate.unwrap_or(spec.sample_rate);
        let cover = book.cover_bytes().map(|(d, m)| (d, m.to_string()));
        let comment = format!("Read by {} · voice {voice_name} · Sarphat", spec.display_name);
        let total = book.chapters.len();
        std::fs::create_dir_all(&book_folder)?;

        let combined_path = book_folder.join(format!("{}.mp3", safe_file_name(&rec.title, 80)));
        let mut combined = if output.single() { Some(Mp3Writer::new(&combined_path, sr, bitrate)?) } else { None };
        let mut marks: Vec<ChapterMark> = Vec::new();
        let result = (|| -> Result<(), Stop> {
            for &chapter in &chapters {
                let ch = &book.chapters[chapter];
                let dest = book_folder.join(chapter_file_name(chapter, total, &ch.title));
                if output.per_chapter() && dest.exists() && !output.single() {
                    let mut j = lock(job);
                    let st = j.chapter_states.get_mut(&chapter).unwrap();
                    (st.state, st.progress) = (ChapterStatus::Skipped, 1.0);
                    j.chars_done += py::len(&ch.text);
                    self.changed(&j);
                    continue;
                }
                {
                    let mut j = lock(job);
                    j.chapter_states.get_mut(&chapter).unwrap().state = ChapterStatus::Exporting;
                    self.changed(&j);
                }
                let progress = |f: f64| {
                    let mut j = lock(job);
                    j.chapter_states.get_mut(&chapter).unwrap().progress = f * 0.97;
                    self.changed(&j);
                };
                let pieces = match self.chapter_audio(job, chapter, &ch.text, &progress) {
                    Ok(p) => p,
                    Err(Stop::Failed(e)) => {
                        let mut j = lock(job);
                        let st = j.chapter_states.get_mut(&chapter).unwrap();
                        (st.state, st.error) = (ChapterStatus::Failed, e.clone());
                        self.changed(&j);
                        return Err(Stop::Failed(e));
                    }
                    Err(e) => return Err(e),
                };
                let samples = audio::join(pieces.iter().map(|(a, p)| (a.as_slice(), *p)), sr);
                let tags = Tags {
                    title: ch.title.clone(),
                    album: rec.title.clone(),
                    artist: rec.author.clone(),
                    track: chapter as u32 + 1,
                    track_count: total as u32,
                    comment: comment.clone(),
                    cover: cover.clone(),
                    genre: "Audiobook".into(),
                };
                if output.per_chapter() && !dest.exists() {
                    let mut w = Mp3Writer::new(&dest, sr, bitrate)?;
                    if let Err(e) = w.write(&samples) {
                        w.abort();
                        return Err(e.into());
                    }
                    w.finish(Some(&tags), &[])?;
                    lock(job).outputs.push(dest.clone());
                    lock(&self.inner.library).set_exported(&book_id, chapter, Some(&dest.to_string_lossy()))?;
                }
                if let Some(c) = combined.as_mut() {
                    let mut start = c.duration_ms();
                    if !marks.is_empty() {
                        c.write(&vec![0.0; sr as usize])?; // 1 s between chapters
                        start = c.duration_ms();
                    }
                    c.write(&samples)?;
                    marks.push(ChapterMark { title: ch.title.clone(), start_ms: start, end_ms: c.duration_ms() });
                } else {
                    let _ = std::fs::remove_dir_all(Self::cache_dir(&lock(job), chapter));
                }
                let mut j = lock(job);
                let st = j.chapter_states.get_mut(&chapter).unwrap();
                (st.state, st.progress) = (ChapterStatus::Done, 1.0);
                self.changed(&j);
            }
            Ok(())
        })();
        match (result, combined.take()) {
            (Ok(()), Some(c)) => {
                let tags = Tags {
                    title: rec.title.clone(),
                    album: rec.title.clone(),
                    artist: rec.author.clone(),
                    comment,
                    cover,
                    genre: "Audiobook".into(),
                    ..Default::default()
                };
                c.finish(Some(&tags), &marks)?;
                let mut j = lock(job);
                j.outputs.push(combined_path);
                for &chapter in &chapters {
                    let _ = std::fs::remove_dir_all(Self::cache_dir(&j, chapter));
                }
                Ok(())
            }
            (r, c) => {
                if let Some(c) = c {
                    c.abort();
                }
                r
            }
        }
    }
}
