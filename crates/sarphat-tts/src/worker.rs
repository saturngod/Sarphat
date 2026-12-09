//! The single inference worker (port of `sarphat/tts/worker.py`): one thread
//! owns the loaded model and runs one job at a time from a priority queue.
//! Reader requests beat export requests. Only one model is loaded at once;
//! switching unloads the old one.

use std::{
    cmp::Ordering,
    collections::BinaryHeap,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
        Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::engine::{create_engine, CancelToken, Engine, EngineError, ModelKey, Result, Voice};

/// Lower runs first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Priority(pub i32);

impl Priority {
    pub const LOAD: Priority = Priority(-1);
    pub const PREVIEW: Priority = Priority(0);
    pub const READER: Priority = Priority(1);
    pub const EXPORT: Priority = Priority(10);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Loading(String),
    Ready(String),
    Error(String),
    Idle,
}

pub type EngineFactory = Box<dyn Fn(&ModelKey) -> Result<Box<dyn Engine>> + Send>;
type CallFn = Box<dyn FnOnce(Result<&mut dyn Engine>) + Send>;
type StatusFn = Box<dyn Fn(&Status) + Send>;

enum Kind {
    Load(Sender<Result<()>>),
    Unload(Sender<Result<()>>),
    Synth { text: String, voice: Voice, reply: Sender<Result<Synthesized>> },
    Call(CallFn),
}

struct Job {
    priority: Priority,
    seq: u64,
    cancel: CancelToken,
    kind: Kind,
}

impl PartialEq for Job {
    fn eq(&self, o: &Self) -> bool {
        (self.priority, self.seq) == (o.priority, o.seq)
    }
}
impl Eq for Job {}
impl PartialOrd for Job {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Job {
    /// BinaryHeap is a max-heap: the lowest (priority, seq) must compare greatest.
    fn cmp(&self, o: &Self) -> Ordering {
        (o.priority, o.seq).cmp(&(self.priority, self.seq))
    }
}

#[derive(Debug, Clone)]
pub struct Synthesized {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub elapsed: Duration,
}

/// The answer to one request.
pub struct Ticket<T> {
    rx: Receiver<Result<T>>,
    pub cancel: CancelToken,
}

impl<T> Ticket<T> {
    pub fn wait(self) -> Result<T> {
        self.rx.recv().unwrap_or(Err(EngineError::Cancelled))
    }
    pub fn wait_timeout(&self, t: Duration) -> Option<Result<T>> {
        match self.rx.recv_timeout(t) {
            Ok(r) => Some(r),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Err(EngineError::Cancelled)),
        }
    }
    pub fn try_get(&self) -> Option<Result<T>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(EngineError::Cancelled)),
        }
    }
}

struct Queue {
    heap: BinaryHeap<Job>,
    seq: u64,
    stop: bool,
    wanted: Option<ModelKey>,
}

/// What the UI can read at any time.
#[derive(Debug, Clone, Default)]
pub struct WorkerInfo {
    pub sample_rate: Option<u32>,
    pub voices: Vec<Voice>,
    pub model: Option<ModelKey>,
    /// "reader" or "export" while a synthesis runs.
    pub busy_with: &'static str,
}

struct Shared {
    queue: Mutex<Queue>,
    cv: Condvar,
    info: Mutex<WorkerInfo>,
    on_status: Mutex<StatusFn>,
}

pub struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Default for Worker {
    fn default() -> Self {
        Self::new(Box::new(create_engine))
    }
}

impl Worker {
    pub fn new(factory: EngineFactory) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue { heap: BinaryHeap::new(), seq: 0, stop: false, wanted: None }),
            cv: Condvar::new(),
            info: Mutex::new(WorkerInfo::default()),
            on_status: Mutex::new(Box::new(|_| {})),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("tts-worker".into()).spawn(move || run(s, factory)).unwrap();
        Self { shared, thread: Some(thread) }
    }

    /// Status changes (called on the worker thread).
    pub fn on_status(&self, f: impl Fn(&Status) + Send + 'static) {
        *lock(&self.shared.on_status) = Box::new(f);
    }

    pub fn info(&self) -> WorkerInfo {
        lock(&self.shared.info).clone()
    }

    fn submit(&self, priority: Priority, cancel: CancelToken, kind: Kind, set_wanted: Option<Option<ModelKey>>) {
        let mut q = lock(&self.shared.queue);
        if let Some(w) = set_wanted {
            q.wanted = w;
        }
        q.seq += 1;
        let seq = q.seq;
        q.heap.push(Job { priority, seq, cancel, kind });
        self.shared.cv.notify_one();
    }

    /// Select the model; it loads on the worker thread before any later job.
    pub fn set_model(&self, key: ModelKey) -> Ticket<()> {
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        self.submit(Priority::LOAD, cancel.clone(), Kind::Load(tx), Some(Some(key)));
        Ticket { rx, cancel }
    }

    /// Close the loaded model (e.g. before deleting its files).
    pub fn unload(&self) -> Ticket<()> {
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        self.submit(Priority::LOAD, cancel.clone(), Kind::Unload(tx), Some(None));
        Ticket { rx, cancel }
    }

    pub fn synthesize(
        &self,
        text: &str,
        voice: &Voice,
        priority: Priority,
        cancel: Option<CancelToken>,
    ) -> Ticket<Synthesized> {
        let (tx, rx) = mpsc::channel();
        let cancel = cancel.unwrap_or_default();
        self.submit(priority, cancel.clone(), Kind::Synth { text: text.into(), voice: voice.clone(), reply: tx }, None);
        Ticket { rx, cancel }
    }

    /// Run `f(engine)` on the worker thread.
    pub fn call<T: Send + 'static>(
        &self,
        priority: Priority,
        f: impl FnOnce(&mut dyn Engine) -> Result<T> + Send + 'static,
    ) -> Ticket<T> {
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        let call: CallFn = Box::new(move |engine| {
            let _ = tx.send(engine.and_then(f));
        });
        self.submit(priority, cancel.clone(), Kind::Call(call), None);
        Ticket { rx, cancel }
    }

    /// Re-read the loaded engine's voices (e.g. after a user voice was added on
    /// disk) into `info().voices`, then report `Ready` so the UI picks them up.
    pub fn refresh_voices(&self) -> Ticket<()> {
        let shared = self.shared.clone();
        self.call(Priority::LOAD, move |e| {
            let voices = e.voices();
            let model_id = {
                let mut info = lock(&shared.info);
                info.voices = voices;
                info.model.as_ref().map(|k| k.model_id.clone()).unwrap_or_default()
            };
            (lock(&shared.on_status))(&Status::Ready(model_id));
            Ok(())
        })
    }

    /// Queued jobs (of one priority, or all).
    pub fn pending(&self, priority: Option<Priority>) -> usize {
        lock(&self.shared.queue).heap.iter().filter(|j| priority.is_none_or(|p| j.priority == p)).count()
    }

    pub fn shutdown(&mut self) {
        {
            let mut q = lock(&self.shared.queue);
            q.stop = true;
            for j in q.heap.drain() {
                j.cancel.cancel();
            }
            self.shared.cv.notify_all();
        }
        if let Some(t) = self.thread.take() {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !t.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(shared: Arc<Shared>, factory: EngineFactory) {
    let mut engine: Option<Box<dyn Engine>> = None;
    let mut engine_key: Option<ModelKey> = None;
    let status = |s: Status| (lock(&shared.on_status))(&s);

    let ensure = |engine: &mut Option<Box<dyn Engine>>, engine_key: &mut Option<ModelKey>| -> Result<()> {
        let wanted = lock(&shared.queue).wanted.clone();
        let Some(wanted) = wanted else { return Err(EngineError::failed("No model selected.")) };
        if engine.is_some() && engine_key.as_ref() == Some(&wanted) {
            return Ok(());
        }
        if let Some(mut e) = engine.take() {
            e.close();
        }
        *engine_key = None;
        status(Status::Loading(wanted.model_id.clone()));
        let result = factory(&wanted).and_then(|mut e| {
            e.load(&mut |m| status(Status::Loading(m.to_string())))?;
            Ok(e)
        });
        match result {
            Ok(e) => {
                {
                    let mut info = lock(&shared.info);
                    info.sample_rate = Some(e.sample_rate());
                    info.voices = e.voices();
                    info.model = Some(wanted.clone());
                }
                *engine = Some(e);
                *engine_key = Some(wanted.clone());
                status(Status::Ready(wanted.model_id));
                Ok(())
            }
            Err(err) => {
                status(Status::Error(err.to_string()));
                Err(err)
            }
        }
    };

    loop {
        let job = {
            let mut q = lock(&shared.queue);
            while q.heap.is_empty() && !q.stop {
                q = shared.cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
            if q.stop {
                break;
            }
            q.heap.pop().unwrap()
        };
        if job.cancel.is_cancelled() {
            match job.kind {
                Kind::Load(tx) | Kind::Unload(tx) => drop(tx.send(Err(EngineError::Cancelled))),
                Kind::Synth { reply, .. } => drop(reply.send(Err(EngineError::Cancelled))),
                Kind::Call(f) => f(Err(EngineError::Cancelled)),
            }
            continue;
        }
        match job.kind {
            Kind::Unload(tx) => {
                if let Some(mut e) = engine.take() {
                    e.close();
                }
                engine_key = None;
                *lock(&shared.info) = WorkerInfo::default();
                status(Status::Idle);
                let _ = tx.send(Ok(()));
            }
            Kind::Load(tx) => {
                let _ = tx.send(ensure(&mut engine, &mut engine_key));
            }
            Kind::Call(f) => match ensure(&mut engine, &mut engine_key) {
                Ok(()) => f(Ok(engine.as_deref_mut().unwrap())),
                Err(e) => f(Err(e)),
            },
            Kind::Synth { text, voice, reply } => {
                if let Err(e) = ensure(&mut engine, &mut engine_key) {
                    let _ = reply.send(Err(e));
                    continue;
                }
                let e = engine.as_deref_mut().unwrap();
                lock(&shared.info).busy_with = if job.priority <= Priority::READER { "reader" } else { "export" };
                let started = Instant::now();
                let result = e.synthesize(&text, &voice, &job.cancel).map(|samples| Synthesized {
                    samples,
                    sample_rate: e.sample_rate(),
                    elapsed: started.elapsed(),
                });
                lock(&shared.info).busy_with = "";
                let _ = reply.send(result);
            }
        }
    }
    if let Some(mut e) = engine.take() {
        e.close();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering as AO};

    use super::*;
    use crate::engine::VoiceKind;
    use sarphat_core::models::{ModelSpec, NARA};

    struct Fake {
        log: Arc<Mutex<Vec<String>>>,
        extra: Arc<AtomicUsize>,
    }

    impl Engine for Fake {
        fn spec(&self) -> &'static ModelSpec {
            &NARA
        }
        fn backend(&self) -> &'static str {
            "fake"
        }
        fn load(&mut self, _: &mut dyn FnMut(&str)) -> Result<()> {
            Ok(())
        }
        fn voices(&self) -> Vec<Voice> {
            let mut v = vec![Voice::preset("v", "V")];
            v.extend((0..self.extra.load(AO::SeqCst)).map(|i| Voice::preset("u", &format!("U{i}"))));
            v
        }
        fn synthesize(&mut self, text: &str, _: &Voice, cancel: &CancelToken) -> Result<Vec<f32>> {
            std::thread::sleep(Duration::from_millis(30));
            cancel.check()?;
            lock(&self.log).push(text.to_string());
            Ok(vec![0.0; text.len()])
        }
        fn close(&mut self) {}
    }

    #[test]
    fn priorities_cancel_and_model_switch() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let loads = Arc::new(AtomicUsize::new(0));
        let (l, n) = (log.clone(), loads.clone());
        let w = Worker::new(Box::new(move |_| {
            n.fetch_add(1, AO::SeqCst);
            Ok(Box::new(Fake { log: l.clone(), extra: Arc::default() }) as Box<dyn Engine>)
        }));
        let v = Voice { id: "v".into(), name: "V".into(), kind: VoiceKind::Preset, ref_audio: None };
        // Nothing selected yet.
        assert!(w.synthesize("x", &v, Priority::READER, None).wait().is_err());
        w.set_model(ModelKey::new("nara-mini-v1")).wait().unwrap();
        // Block the worker, then queue export before reader: reader must run first.
        let first = w.synthesize("first", &v, Priority::EXPORT, None);
        std::thread::sleep(Duration::from_millis(5));
        let e1 = w.synthesize("export", &v, Priority::EXPORT, None);
        let r1 = w.synthesize("reader", &v, Priority::READER, None);
        let gone = w.synthesize("cancelled", &v, Priority::READER, None);
        gone.cancel.cancel();
        assert_eq!(r1.wait().unwrap().samples.len(), 6);
        e1.wait().unwrap();
        first.wait().unwrap();
        assert_eq!(gone.wait().unwrap_err(), EngineError::Cancelled);
        assert_eq!(*lock(&log), ["first", "reader", "export"]);
        // Same key: no reload; a different key reloads.
        w.set_model(ModelKey::new("nara-mini-v1")).wait().unwrap();
        assert_eq!(loads.load(AO::SeqCst), 1);
        let mut k = ModelKey::new("nara-mini-v1");
        k.options.threads = Some(1);
        w.set_model(k).wait().unwrap();
        assert_eq!(loads.load(AO::SeqCst), 2);
        assert_eq!(w.call(Priority::PREVIEW, |e| Ok(e.voices().len())).wait().unwrap(), 1);
        assert_eq!(w.info().voices.len(), 1);
        w.unload().wait().unwrap();
        assert!(w.info().model.is_none());
    }

    #[test]
    fn refresh_voices_picks_up_new_ones_without_reload() {
        let loads = Arc::new(AtomicUsize::new(0));
        let extra = Arc::new(AtomicUsize::new(0));
        let (n, x) = (loads.clone(), extra.clone());
        let w = Worker::new(Box::new(move |_| {
            n.fetch_add(1, AO::SeqCst);
            Ok(Box::new(Fake { log: Arc::default(), extra: x.clone() }) as Box<dyn Engine>)
        }));
        let ready = Arc::new(AtomicUsize::new(0));
        let r = ready.clone();
        w.on_status(move |s| {
            if matches!(s, Status::Ready(_)) {
                r.fetch_add(1, AO::SeqCst);
            }
        });
        w.set_model(ModelKey::new("nara-mini-v1")).wait().unwrap();
        assert_eq!(w.info().voices.len(), 1);
        extra.store(1, AO::SeqCst);
        w.refresh_voices().wait().unwrap();
        assert_eq!(w.info().voices.len(), 2);
        assert_eq!(loads.load(AO::SeqCst), 1);
        assert_eq!(ready.load(AO::SeqCst), 2);
    }
}
