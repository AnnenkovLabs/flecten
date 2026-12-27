//! Microphone to words: a fast draft while the user speaks, an exact text when the phrase is over.

use crate::body::Mic;
use futures_channel::mpsc::UnboundedSender;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// All words of the current phrase so far. The `loose` end may still change.
    /// `stamp` is for `Ears::forgotten`.
    Partial { firm: String, loose: String, stamp: u64 },
    /// The phrase is over, second pass done.
    Final(String, u64),
    /// The microphone or the model stopped working. A sentence for the user.
    Failed(String),
    /// Loudness of the last 33 ms, 0.0 (-55 dBFS) to 1.0 (-15 dBFS), about 30 times a second while sound arrives.
    Level(f32),
    /// The open microphone stopped delivering sound, for example it was unplugged.
    Lost(String),
    /// The open microphone delivers nothing but zeros: it is muted.
    Silent,
    /// A minute of sound waits for the model. The open microphone gives it no more.
    Behind,
}

enum Cmd {
    Audio(Vec<f32>),
    Listen(bool),
    Lang(String),
    Terms(Vec<String>),
    Stops(u64),
    Quit,
}

/// Window of 33 ms.
const LEVEL_WINDOW: usize = 528;

struct Meter {
    out: UnboundedSender<Heard>,
    window: Vec<f32>,
    fresh: usize,
    /// Samples of pure silence since the microphone opened; None once it has made a sound.
    zeros: Option<usize>,
}

/// Two seconds: a device may start with a moment of zeros.
const MUTED: usize = 32_000;

impl Meter {
    fn push(&mut self, pcm: &[f32]) {
        if pcm.iter().any(|&x| x != 0.0) {
            self.zeros = None;
        } else if let Some(zeros) = &mut self.zeros {
            let before = *zeros;
            *zeros += pcm.len();
            if before < MUTED && *zeros >= MUTED {
                let _ = self.out.unbounded_send(Heard::Silent);
            }
        }
        self.window.extend_from_slice(pcm);
        self.fresh += pcm.len();
        let excess = self.window.len().saturating_sub(LEVEL_WINDOW);
        self.window.drain(..excess);
        if self.fresh >= LEVEL_WINDOW {
            self.fresh -= LEVEL_WINDOW;
            let mean = self.window.iter().map(|x| x * x).sum::<f32>() / self.window.len() as f32;
            let db = 10.0 * mean.max(1e-12).log10();
            let _ = self.out.unbounded_send(Heard::Level(((db + 55.0) / 40.0).clamp(0.0, 1.0)));
        }
    }
}

/// A minute of samples.
const BACKLOG: usize = 60 * 16_000;

/// Hands the sound of one open microphone to the model, but lets no more than a minute of it wait:
/// past that the model cannot keep up, and the queue would grow as long as the person speaks.
fn feed(tx: Sender<Cmd>, out: UnboundedSender<Heard>, waiting: Arc<AtomicUsize>) -> impl FnMut(&[f32]) + Send + 'static {
    let mut told = false;
    move |pcm| {
        if waiting.load(Relaxed) < BACKLOG {
            waiting.fetch_add(pcm.len(), Relaxed);
            let _ = tx.send(Cmd::Audio(pcm.to_vec()));
        } else if !std::mem::replace(&mut told, true) {
            let _ = out.unbounded_send(Heard::Behind);
        }
    }
}

pub struct Ears {
    tx: Sender<Cmd>,
    out: UnboundedSender<Heard>,
    mic: RefCell<Option<Mic>>,
    /// The chosen microphone, None is the system default.
    wanted: RefCell<Option<String>>,
    /// How often what was being heard was thrown away. A phrase carries the number it began under.
    stops: Cell<u64>,
    /// Samples the worker has not taken yet.
    waiting: Arc<AtomicUsize>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Ears {
    fn drop(&mut self) {
        self.mic.take();
        let _ = self.tx.send(Cmd::Quit);
        // the models must be freed before the process exits
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Ears {
    /// Loads the models on its own thread. What is said before they are ready waits and is heard then. `lang` is "ru", "uk" or "en".
    pub fn start(models: &Path, lang: &str, out: UnboundedSender<Heard>) -> Result<Self, String> {
        #[cfg(feature = "ears")]
        {
            let (tx, rx) = channel();
            let waiting = Arc::new(AtomicUsize::new(0));
            let worker = engine::spawn(models.to_path_buf(), lang.to_string(), rx, waiting.clone(), out.clone())?;
            Ok(Ears { tx, out, mic: RefCell::new(None), wanted: RefCell::new(None), stops: Cell::new(0), waiting, worker: Some(worker) })
        }
        #[cfg(not(feature = "ears"))]
        {
            let _ = (models, lang, out, channel::<Cmd>);
            Err("This build of Flamewake cannot listen: speech recognition was left out.".into())
        }
    }
    /// Opens or closes the microphone. Closing ends the phrase at once.
    pub fn listen(&self, on: bool) -> Result<(), String> {
        let mut mic = self.mic.borrow_mut();
        if on && mic.is_none() {
            let mut feed = feed(self.tx.clone(), self.out.clone(), self.waiting.clone());
            let mut meter = Meter { out: self.out.clone(), window: Vec::new(), fresh: 0, zeros: Some(0) };
            let out = self.out.clone();
            *mic = Some(Mic::open(self.wanted.borrow().as_deref(), move |pcm| {
                meter.push(pcm);
                feed(pcm);
            }, move |e| { let _ = out.unbounded_send(Heard::Lost(e)); })?);
        } else if !on {
            *mic = None;
        }
        let _ = self.tx.send(Cmd::Listen(on));
        Ok(())
    }
    /// What was said until now starts no work, also when its text is ready only later.
    pub fn forget(&self) {
        self.stops.set(self.stops.get() + 1);
        let _ = self.tx.send(Cmd::Stops(self.stops.get()));
    }
    pub fn forgotten(&self, stamp: u64) -> bool { stamp < self.stops.get() }
    /// From the next time the microphone opens.
    pub fn set_mic(&self, name: Option<String>) {
        *self.wanted.borrow_mut() = name;
    }
    /// From the next phrase on.
    pub fn set_lang(&self, lang: &str) {
        let _ = self.tx.send(Cmd::Lang(lang.to_string()));
    }
    /// Names and words to expect, from the next phrase on. Only the exact text knows them, the draft does not.
    pub fn set_terms(&self, terms: Vec<String>) {
        let _ = self.tx.send(Cmd::Terms(terms));
    }
}

#[cfg(feature = "ears")]
mod engine {
    use super::{Cmd, Heard};
    use futures_channel::mpsc::UnboundedSender;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};
    use transcribe_cpp::{
        Backend, Error, Model, ModelOptions, ParakeetBufferedStreamOptions, RunOptions, Session, StreamExtension,
        StreamOptions, TurnOptions, TurnSession, VadSession, VadSessionOptions,
    };

    /// Silero works on 512 samples, 32 ms.
    const BLOCK: usize = 512;
    const MS: usize = 16;
    const START_BLOCKS: u32 = 3;
    const PRE_ROLL: usize = 400 * MS / BLOCK + START_BLOCKS as usize + 1;
    /// After this much silence the turn model says whether the user has finished or only thinks.
    const PAUSE_MS: usize = 400;
    const UNFINISHED_MS: usize = 1500;
    /// Without the turn model.
    const END_SILENCE_MS: usize = 700;
    const LONG_PHRASE: usize = 60_000 * MS;

    pub fn spawn(models: PathBuf, lang: String, rx: Receiver<Cmd>, waiting: Arc<AtomicUsize>, out: UnboundedSender<Heard>) -> Result<std::thread::JoinHandle<()>, String> {
        std::thread::Builder::new()
            .name("ears".into())
            .spawn(move || {
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let (mut src, mut asr) = match load(&models, &lang, rx, waiting) {
                        Ok(pair) => pair,
                        Err(e) => return drop(out.unbounded_send(Heard::Failed(e))),
                    };
                    if let Err(e) = asr.work(&mut src, &out) {
                        let _ = out.unbounded_send(Heard::Failed(e));
                    }
                }));
                if run.is_err() {
                    let _ = out.unbounded_send(Heard::Failed("The speech model crashed, so I cannot hear you now.".into()));
                }
            })
            .map_err(|e| format!("Could not start the listening thread: {e}"))
    }

    fn load(models: &std::path::Path, lang: &str, rx: Receiver<Cmd>, waiting: Arc<AtomicUsize>) -> Result<(Src, Asr), String> {
        transcribe_cpp::disable_logging();
        let cpu = ModelOptions { backend: Backend::Cpu, ..Default::default() };
        let vad = Model::load_with(models.join("silero-vad.gguf"), &cpu)
            .and_then(|m| m.vad_session_with(&VadSessionOptions { n_threads: 1 }))
            .map_err(|e| format!("Could not load the voice detector: {e}"))?;
        let path = models.join("nemotron-unified-Q8_0.gguf");
        let backend = if cfg!(target_os = "macos") { Backend::Metal } else { Backend::Vulkan };
        let gpu = ModelOptions { backend, ..Default::default() };
        let (sess, on_gpu) = match open(&path, &gpu) {
            Ok(s) => (s, true),
            Err(_) => (open(&path, &cpu).map_err(|e| format!("Could not load the speech model: {e}"))?, false),
        };
        let run = RunOptions { language: Some(lang.to_string()), ..Default::default() };
        // An installation from before this model listens without it.
        let turn = Model::load_with(models.join("smart-turn-v3.2-Q8_0.gguf"), &cpu).and_then(|m| m.turn_session()).ok();
        let src = Src { rx, vad, buf: Vec::new(), ready: VecDeque::new(), lang: lang.to_string(), terms: Vec::new(), stops: 0, waiting };
        Ok((src, Asr { sess, turn, path, run, on_gpu, level: 0 }))
    }

    /// How much silence ends the phrase: little after a finished sentence, much after "to the, um".
    fn patience(turn: &mut Option<TurnSession>, audio: &[f32]) -> usize {
        match turn.as_mut().and_then(|t| t.run(audio, &TurnOptions::default()).ok()) {
            Some(r) if r.ended => PAUSE_MS,
            Some(_) => UNFINISHED_MS,
            None => END_SILENCE_MS,
        }
    }

    /// Loads the model and exercises every path once, so a lack of memory shows up now and not mid-sentence.
    fn open(path: &PathBuf, o: &ModelOptions) -> Result<Session, Error> {
        let mut sess = Model::load_with(path, o)?.session()?;
        let quiet = vec![0.0f32; 16_000];
        let run = RunOptions { language: Some("en".into()), ..Default::default() };
        sess.run(&quiet, &run)?;
        let mut stream = sess.stream(&run, &stream_options(0))?;
        stream.feed(&quiet)?;
        drop(stream);
        Ok(sess)
    }

    /// Level 0 is the fast draft, level 1 the slower chunks, 2 no draft at all.
    fn stream_options(level: u8) -> StreamOptions {
        let ms = if level == 0 { 160 } else { 560 };
        StreamOptions {
            family: Some(StreamExtension::ParakeetBuffered(ParakeetBufferedStreamOptions {
                left_ms: Some(5600),
                chunk_ms: Some(ms),
                right_ms: Some(ms),
            })),
            ..Default::default()
        }
    }

    enum Ev {
        Block(Vec<f32>, f32),
        Flush,
        Closed,
    }

    /// Sound in, 32 ms blocks with their speech probability out.
    struct Src {
        rx: Receiver<Cmd>,
        vad: VadSession,
        buf: Vec<f32>,
        ready: VecDeque<(Vec<f32>, f32)>,
        lang: String,
        terms: Vec<String>,
        stops: u64,
        waiting: Arc<AtomicUsize>,
    }

    impl Src {
        fn next(&mut self) -> Result<Ev, String> {
            loop {
                if let Some((b, p)) = self.ready.pop_front() {
                    return Ok(Ev::Block(b, p));
                }
                match self.rx.recv() {
                    Err(_) | Ok(Cmd::Quit) => return Ok(Ev::Closed),
                    Ok(Cmd::Listen(true)) => {}
                    Ok(Cmd::Lang(lang)) => self.lang = lang,
                    Ok(Cmd::Terms(terms)) => self.terms = terms,
                    Ok(Cmd::Stops(n)) => self.stops = n,
                    Ok(Cmd::Listen(false)) => {
                        self.buf.clear();
                        self.vad.stream_reset();
                        return Ok(Ev::Flush);
                    }
                    Ok(Cmd::Audio(pcm)) => {
                        self.waiting.fetch_sub(pcm.len(), Relaxed);
                        self.buf.extend(pcm);
                        let whole = self.buf.len() / BLOCK * BLOCK;
                        if whole == 0 {
                            continue;
                        }
                        let probs = self
                            .vad
                            .stream_feed(&self.buf[..whole])
                            .map_err(|e| format!("The voice detector stopped: {e}"))?
                            .probs;
                        for (b, p) in self.buf[..whole].chunks(BLOCK).zip(probs) {
                            self.ready.push_back((b.to_vec(), p));
                        }
                        self.buf.drain(..whole);
                    }
                }
            }
        }
    }

    enum Pass {
        Ended,
        Degrade,
        Failed,
        Closed,
    }

    struct Phrase {
        audio: Vec<f32>,
        silence_ms: usize,
        /// The silence that ends the phrase, decided once in every pause.
        patience: Option<usize>,
        shown: Option<(String, String)>,
        stamp: u64,
    }

    struct Asr {
        sess: Session,
        turn: Option<TurnSession>,
        path: PathBuf,
        run: RunOptions,
        on_gpu: bool,
        level: u8,
    }

    impl Asr {
        fn work(&mut self, src: &mut Src, out: &UnboundedSender<Heard>) -> Result<(), String> {
            let mut ring: VecDeque<Vec<f32>> = VecDeque::new();
            let mut loud = 0;
            loop {
                match src.next()? {
                    Ev::Closed => return Ok(()),
                    Ev::Flush => {
                        ring.clear();
                        loud = 0;
                    }
                    Ev::Block(b, p) => {
                        ring.push_back(b);
                        if ring.len() > PRE_ROLL {
                            ring.pop_front();
                        }
                        loud = if p >= 0.5 { loud + 1 } else { 0 };
                        if loud >= START_BLOCKS {
                            let audio = ring.drain(..).flatten().collect();
                            loud = 0;
                            if !self.phrase(src, audio, out)? {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }

        /// One phrase from the first speech to the final text. False when the input is gone.
        fn phrase(&mut self, src: &mut Src, audio: Vec<f32>, out: &UnboundedSender<Heard>) -> Result<bool, String> {
            self.run.language = Some(src.lang.clone());
            self.run.vocabulary = src.terms.clone();
            // The graphics card may have been busy with something else, so every phrase starts fast again.
            if self.on_gpu {
                self.level = 0;
            }
            let mut ph = Phrase { audio, silence_ms: 0, patience: None, shown: None, stamp: src.stops };
            let alive = loop {
                match self.pass(src, &mut ph, out)? {
                    Pass::Ended => break true,
                    Pass::Closed => break false,
                    Pass::Degrade => self.level += 1,
                    Pass::Failed if self.on_gpu => self.to_cpu()?,
                    Pass::Failed => self.level = 2,
                }
            };
            let mut text = self.sess.run(&ph.audio, &self.run);
            if text.is_err() && self.on_gpu {
                self.to_cpu()?;
                text = self.sess.run(&ph.audio, &self.run);
            }
            match text.map(|t| t.text.trim().to_string()) {
                Ok(t) if !t.is_empty() => {
                    let _ = out.unbounded_send(Heard::Final(t, ph.stamp));
                }
                Ok(_) if ph.shown.is_some() => {
                    let _ = out.unbounded_send(Heard::Partial { firm: String::new(), loose: String::new(), stamp: ph.stamp });
                }
                Ok(_) => {}
                Err(e) => {
                    let _ = out.unbounded_send(Heard::Failed(format!("I could not turn your words into text: {e}")));
                }
            }
            Ok(alive)
        }

        fn to_cpu(&mut self) -> Result<(), String> {
            let cpu = ModelOptions { backend: Backend::Cpu, ..Default::default() };
            self.sess = open(&self.path, &cpu).map_err(|e| format!("Could not move the speech model to the processor: {e}"))?;
            self.on_gpu = false;
            Ok(())
        }

        /// Streams the phrase so far (replaying it) and then what keeps arriving, until the phrase ends.
        fn pass(&mut self, src: &mut Src, ph: &mut Phrase, out: &UnboundedSender<Heard>) -> Result<Pass, String> {
            let mut stream = if self.level < 2 {
                match self.sess.stream(&self.run, &stream_options(self.level)) {
                    Ok(s) => Some(s),
                    Err(_) => return Ok(Pass::Failed),
                }
            } else {
                None
            };
            let chunk = if self.level == 0 { 160 * MS } else { 560 * MS };
            let (mut fed, mut spent) = (0, Duration::ZERO);
            loop {
                if let Some(s) = stream.as_mut().filter(|_| ph.audio.len() - fed >= chunk) {
                    let t = Instant::now();
                    let up = s.feed(&ph.audio[fed..]);
                    spent += t.elapsed();
                    fed = ph.audio.len();
                    let Ok(up) = up else { return Ok(Pass::Failed) };
                    if up.committed_changed || up.tentative_changed {
                        // Joined they are the sentence, so the space between them stays.
                        let text = s.text();
                        let firm = text.committed.trim_start();
                        let loose = text.tentative.trim_end();
                        let now = (firm.to_string(), if firm.is_empty() { loose.trim_start() } else { loose }.to_string());
                        if ph.shown.as_ref() != Some(&now) && !(now.0.is_empty() && now.1.is_empty()) {
                            let _ = out.unbounded_send(Heard::Partial { firm: now.0.clone(), loose: now.1.clone(), stamp: ph.stamp });
                            ph.shown = Some(now);
                        }
                    }
                    // shortcut: judged on 1.5 s or more of audio per pass, so one slow chunk cannot trip it
                    if fed >= 1500 * MS && spent.as_secs_f64() > fed as f64 / 16_000.0 {
                        return Ok(Pass::Degrade);
                    }
                }
                match src.next()? {
                    Ev::Closed => return Ok(Pass::Closed),
                    Ev::Flush => return Ok(Pass::Ended),
                    Ev::Block(b, p) => {
                        ph.audio.extend(b);
                        if p >= 0.5 {
                            ph.silence_ms = 0;
                            ph.patience = None;
                        } else if p < 0.35 {
                            ph.silence_ms += BLOCK / MS;
                        }
                        if ph.audio.len() > LONG_PHRASE { return Ok(Pass::Ended) }
                        if ph.silence_ms < PAUSE_MS { continue }
                        let patience = *ph.patience.get_or_insert_with(|| patience(&mut self.turn, &ph.audio));
                        if ph.silence_ms >= patience {
                            return Ok(Pass::Ended);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn sound_past_a_minute_of_backlog_is_not_taken_and_said_once() {
    let (tx, rx) = channel();
    let (out, mut heard) = futures_channel::mpsc::unbounded();
    let mut feed = feed(tx, out, Arc::default());
    for _ in 0..63 { feed(&[0.1; 16_000]) }
    assert_eq!(rx.try_iter().count(), 60);
    assert_eq!(heard.try_recv().ok(), Some(Heard::Behind));
    assert!(heard.try_recv().is_err());
}
