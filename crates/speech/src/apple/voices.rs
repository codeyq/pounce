//! The voices of macOS that speak text (AVSpeechSynthesizer), written into memory and never to a loudspeaker. Which voices there are is asked here; what one says
//! is made in a process of its own (`pounce speak-host`, `pounce-speak-host` for tests): the system gives what it writes to the main queue only, and that is
//! the thread of the window in Pounce and of nobody in a test. Nothing is downloaded and nobody is asked: only voices that lie on this Mac are used, and a
//! person's own voice (Personal Voice) is never listed.
#![allow(unsafe_code)]
use block2::RcBlock;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSArray, NSDate, NSString};
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A voice of the system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    /// As the system names it, e.g. com.apple.voice.compact.en-US.Samantha.
    pub id: String,
    pub name: String,
    /// BCP 47, e.g. en-US.
    pub language: String,
    /// default, enhanced, premium.
    pub quality: String,
}
/// What a voice said: mono samples, and how many a second.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub rate: u32,
    pub samples: Vec<f32>,
}
/// How it is said. `speed` and `pitch` of 1 are the voice's own.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Way {
    pub speed: f32,
    pub pitch: f32,
}
/// Instead of the system's (tests): voices, and what each says.
type Pretend = Box<dyn Fn(Option<(&str, &str, Way)>) -> std::result::Result<(Vec<Voice>, Option<Said>), String> + Send>;
static PRETEND: Mutex<Option<Pretend>> = Mutex::new(None);
#[doc(hidden)]
pub fn pretend(f: Option<Pretend>) {
    *PRETEND.lock().unwrap_or_else(|e| e.into_inner()) = f
}
fn pretended(q: Option<(&str, &str, Way)>) -> Option<std::result::Result<(Vec<Voice>, Option<Said>), String>> {
    PRETEND.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|f| f(q))
}
static HELPER: Mutex<Option<(PathBuf, Vec<String>)>> = Mutex::new(None);
/// The program that speaks for the system (`host`).
pub fn set_helper(program: PathBuf, args: &[&str]) {
    *HELPER.lock().unwrap_or_else(|e| e.into_inner()) = Some((program, args.iter().map(|a| a.to_string()).collect()))
}
fn voice_class() -> Option<&'static AnyClass> {
    AnyClass::get(c"AVSpeechSynthesisVoice")
}
/// The voices of this Mac, by language and name.
pub fn list() -> Vec<Voice> {
    if let Some(r) = pretended(None) {
        return r.map(|x| x.0).unwrap_or_default();
    }
    let Some(c) = voice_class() else { return vec![] };
    let mut v: Vec<Voice> = autoreleasepool(|_| {
        // SAFETY: a class method without arguments that returns an array of voices.
        let all: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![c, speechVoices] };
        all.map_or(vec![], |all| {
            all.iter()
                .filter_map(|x| {
                    // SAFETY: properties of AVSpeechSynthesisVoice; voiceTraits bit 2 is a Personal Voice, which is the person's own and is left out.
                    unsafe {
                        let traits: usize = msg_send![&*x, voiceTraits];
                        if traits & 2 != 0 {
                            return None;
                        }
                        let id: Retained<NSString> = msg_send![&*x, identifier];
                        let name: Retained<NSString> = msg_send![&*x, name];
                        let language: Retained<NSString> = msg_send![&*x, language];
                        let q: isize = msg_send![&*x, quality];
                        Some(Voice { id: id.to_string(), name: name.to_string(), language: language.to_string(), quality: ["default", "enhanced", "premium"][(q.clamp(1, 3) - 1) as usize].into() })
                    }
                })
                .collect()
        })
    });
    v.sort_by(|a, b| (&a.language, &a.name, &a.id).cmp(&(&b.language, &b.name, &b.id)));
    v
}
/// The longest that one text may take to be said.
const LONGEST: Duration = Duration::from_secs(120);
/// Most letters of a text.
pub const MOST: usize = 20_000;
/// What a voice of the system says. `voice` is its id (`list`).
pub fn say(text: &str, voice: &str, way: Way, cancelled: &dyn Fn() -> bool) -> Result<Said> {
    ensure!(!text.trim().is_empty(), "there is nothing to say: the text is empty");
    ensure!(text.chars().count() <= MOST, "the text has {} letters; at most {MOST} are said at once", text.chars().count());
    if let Some(r) = pretended(Some((text, voice, way))) {
        return r.map_err(|e| anyhow!("{e}"))?.1.context("the voice said nothing");
    }
    ensure!(list().iter().any(|v| v.id == voice), "there is no voice {voice} on this Mac; audio_process op=voices lists them (more are loaded in System Settings › Accessibility › Spoken Content, Pounce downloads none)");
    let (program, args) = HELPER.lock().unwrap_or_else(|e| e.into_inner()).clone().context("the voices of macOS speak in the application only, not in this process")?;
    let to = std::env::temp_dir().join(format!("pounce-said-{}-{}.f32", std::process::id(), hash64(text.as_bytes(), Instant::now().elapsed().as_nanos() as u64 ^ COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))));
    struct Gone(PathBuf, Child);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = self.1.kill();
            let _ = self.1.wait();
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let mut child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("the process that speaks does not start")?;
    let (mut input, out): (ChildStdin, _) = (child.stdin.take().context("no way in")?, child.stdout.take().context("no way out")?);
    let gone = Gone(to.clone(), child);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("pounce.speak".into()).spawn(move || {
        if let Some(Ok(l)) = BufReader::new(out).lines().next() {
            let _ = tx.send(l);
        }
    })?;
    writeln!(input, "{}", json!({"text": text, "voice": voice, "speed": way.speed, "pitch": way.pitch, "path": to}))?;
    input.flush()?;
    let t = Instant::now();
    let answer = loop {
        ensure!(!cancelled(), "cancelled; nothing was said");
        ensure!(t.elapsed() < LONGEST, "the voice of macOS did not end within {} s; nothing was said", LONGEST.as_secs());
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(l) => break serde_json::from_str::<Value>(&l).context("the process that speaks answered nothing that can be read")?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => bail!("the process that speaks ended without an answer"),
        }
    };
    if let Some(e) = answer["error"].as_str() {
        bail!("the voice of macOS does not say it: {e}")
    }
    let rate = answer["rate"].as_u64().filter(|r| (8000..=192_000).contains(r)).context("the voice said nothing")? as u32;
    let mut b = vec![];
    std::fs::File::open(&gone.0)?.read_to_end(&mut b)?;
    let samples: Vec<f32> = b.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
    ensure!(!samples.is_empty(), "the voice said nothing");
    Ok(Said { rate, samples })
}
static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// What the process that speaks does: a line of JSON in, the samples into the file that it names, a line of JSON out, until there are no more. Its main
/// thread is the one that the system gives what it writes to. It does not come back.
pub fn host() -> ! {
    // (one question is all that is asked of one process; more are answered one after the other)
    for l in std::io::stdin().lock().lines().map_while(|l| l.ok()) {
        let a = match serde_json::from_str::<Value>(&l) {
            Ok(q) => match speak(&q) {
                Ok((rate, n)) => json!({"rate": rate, "frames": n}),
                Err(e) => json!({"error": format!("{e:#}")}),
            },
            Err(_) => json!({"error": "no question"}),
        };
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{a}");
        let _ = o.flush();
    }
    std::process::exit(0)
}
/// Says a text into a file, on the main thread.
fn speak(q: &Value) -> Result<(u32, usize)> {
    let (text, voice, path) = (q["text"].as_str().context("text")?, q["voice"].as_str().context("voice")?, PathBuf::from(q["path"].as_str().context("path")?));
    let (speed, pitch) = (q["speed"].as_f64().unwrap_or(1.0) as f32, q["pitch"].as_f64().unwrap_or(1.0) as f32);
    let got: Arc<Mutex<(u32, Vec<f32>, bool)>> = Arc::new(Mutex::new((0, vec![], false)));
    let (synth_class, utterance_class, voice_class) = (AnyClass::get(c"AVSpeechSynthesizer"), AnyClass::get(c"AVSpeechUtterance"), voice_class());
    let (Some(sc), Some(uc), Some(vc)) = (synth_class, utterance_class, voice_class) else { bail!("this macOS has no AVSpeechSynthesizer") };
    let synth: Retained<AnyObject> = autoreleasepool(|_| -> Result<Retained<AnyObject>> {
        // SAFETY: class methods and setters of AVSpeechUtterance with live objects; the voice is looked up by its identifier, nil is None. The rate is that of
        // the system (0 to 1, AVSpeechUtteranceDefaultSpeechRate 0.5 is the voice's own), the pitch a factor (0.5 to 2).
        unsafe {
            let u: Retained<AnyObject> = msg_send![uc, speechUtteranceWithString: &*NSString::from_str(text)];
            let v: Option<Retained<AnyObject>> = msg_send![vc, voiceWithIdentifier: &*NSString::from_str(voice)];
            let v = v.context("there is no such voice on this Mac")?;
            let _: () = msg_send![&*u, setVoice: &*v];
            let _: () = msg_send![&*u, setRate: (0.5 * speed).clamp(0.0, 1.0)];
            let _: () = msg_send![&*u, setPitchMultiplier: pitch.clamp(0.5, 2.0)];
            let a: Allocated<AnyObject> = msg_send![sc, alloc];
            let s: Retained<AnyObject> = msg_send![a, init];
            let g = got.clone();
            let block = RcBlock::new(move |b: *mut AnyObject| {
                let mut g = g.lock().unwrap_or_else(|e| e.into_inner());
                // SAFETY: the system hands an AVAudioPCMBuffer that lives during the call; its data is read as its format says, nothing is kept of it.
                let Some(b) = b.as_ref() else { return };
                let n: u32 = msg_send![b, frameLength];
                if n == 0 {
                    g.2 = true;
                    return;
                }
                let f: Retained<AnyObject> = msg_send![b, format];
                let rate: f64 = msg_send![&*f, sampleRate];
                let kind: usize = msg_send![&*f, commonFormat];
                g.0 = rate as u32;
                match kind {
                    1 => {
                        let d: *const *const f32 = msg_send![b, floatChannelData];
                        if !d.is_null() && !(*d).is_null() {
                            g.1.extend_from_slice(std::slice::from_raw_parts(*d, n as usize))
                        }
                    }
                    3 => {
                        let d: *const *const i16 = msg_send![b, int16ChannelData];
                        if !d.is_null() && !(*d).is_null() {
                            g.1.extend(std::slice::from_raw_parts(*d, n as usize).iter().map(|x| *x as f32 / 32768.0))
                        }
                    }
                    _ => {}
                }
            });
            let _: () = msg_send![&*s, writeUtterance: &*u, toBufferCallback: &*block];
            Ok(s)
        }
    })?;
    // what is written comes on the main queue while the main loop turns
    let t = Instant::now();
    let run_loop = AnyClass::get(c"NSRunLoop").context("no run loop")?;
    while !got.lock().unwrap_or_else(|e| e.into_inner()).2 && t.elapsed() < LONGEST {
        autoreleasepool(|_| {
            // SAFETY: the main run loop of this, the main, thread runs for a moment.
            unsafe {
                let l: Retained<AnyObject> = msg_send![run_loop, mainRunLoop];
                let until = NSDate::dateWithTimeIntervalSinceNow(0.05);
                let _: () = msg_send![&*l, runUntilDate: &*until];
            }
        })
    }
    drop(synth);
    let g = got.lock().unwrap_or_else(|e| e.into_inner());
    ensure!(g.2, "it did not end within {} s", LONGEST.as_secs());
    ensure!(!g.1.is_empty() && g.0 > 0, "the voice said nothing");
    let bytes: Vec<u8> = g.1.iter().flat_map(|x| x.to_le_bytes()).collect();
    std::fs::write(&path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok((g.0, g.1.len()))
}
