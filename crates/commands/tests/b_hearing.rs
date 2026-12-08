//! `language=auto` hears the right language: what is heard decides, the answer says why, what fits no language of this Mac is not written down, and what was taken for the
//! wrong one goes when another is taken. And words whose times are estimated are parted where it is quiet. The recogniser is a stand-in: nothing of this Mac is asked or
//! listened to.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_speech::recognise::{Ctl, Heard, Recogniser, Request, State};
use pn_speech::{Language, script};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::*};

static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
/// What an ear makes of a piece: of which recording (its first sample says), from which second on, in which language: how sure it is.
type Sure = fn(f32, f64, &str) -> f32;
struct Ears {
    name: String,
    here: &'static [&'static str],
    mine: &'static [&'static str],
    sure: Sure,
    tried: parking_lot::Mutex<Vec<(String, f64, f64)>>,
}
impl Ears {
    fn new(here: &'static [&'static str], mine: &'static [&'static str], sure: Sure) -> Arc<Ears> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let e = Arc::new(Ears { name: format!("script-b-hearing-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)), here, mine, sure, tried: Default::default() });
        pn_speech::use_recogniser(e.clone());
        e
    }
}
impl Recogniser for Ears {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn state(&self, l: &Language) -> State {
        if self.here.contains(&l.id.as_str()) { State::Ready } else { State::NotInstalled }
    }
    fn languages(&self) -> Vec<Language> {
        ["zh-Hans", "en", "ja"].iter().filter_map(|l| Language::find(l)).collect()
    }
    fn recognise(&self, r: &Request, _: &Ctl) -> Result<Vec<Heard>> {
        let len = r.samples.len() as f64 / r.rate as f64;
        self.tried.lock().push((r.language.id.clone(), r.start, r.start + len));
        // (a recording is known by how loud it is)
        let loud = r.samples.iter().fold(0f32, |m, x| m.max(x.abs()));
        let c = (self.sure)(loud, r.start, &r.language.id);
        let text = if r.language.wide() { "词" } else { "word" };
        Ok((0..(len / 0.4) as usize).map(|i| Heard { start: r.start + i as f64 * 0.4, end: r.start + i as f64 * 0.4 + 0.36, text: text.into(), confidence: c }).collect())
    }
    fn preferred(&self) -> Vec<String> {
        self.mine.iter().map(|s| s.to_string()).collect()
    }
}
struct K {
    app: Arc<App>,
    files: Vec<PathBuf>,
    _home: Home,
}
/// Sentences with a breath between them, from a time on.
fn talk(seconds: f64, from: f64, loud: f32) -> Vec<f32> {
    let said: Vec<(f64, f64)> = (0..).map(|i| from + i as f64 * 3.0).take_while(|t| t + 2.5 < seconds).map(|t| (t, t + 2.5)).collect();
    script::voice(seconds, &said, 48000).into_iter().map(|x| x * loud).collect()
}
impl K {
    fn new(sounds: &[(&str, Vec<f32>)]) -> K {
        let home = Home::new();
        static N: AtomicUsize = AtomicUsize::new(0);
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let mut k = K { app, files: vec![], _home: home };
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        for (name, x) in sounds {
            let f = std::env::temp_dir().join(format!("pounce-b-hearing-{}-{}-{name}.wav", std::process::id(), N.fetch_add(1, Relaxed)));
            pn_audio::offline::write_wav(&f, 48000, 1, 16, x).unwrap();
            k.ok("media_import", json!({"paths": [f]}));
            k.files.push(f)
        }
        k
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: "agent:x", ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    /// Media by the order in which they came.
    fn id(&self, i: usize) -> String {
        format!("media:{}", self.media(i))
    }
    fn media(&self, i: usize) -> Id {
        let mut v: Vec<Id> = self.app.project().media.keys().copied().collect();
        v.sort_unstable();
        v[i]
    }
    fn listen(&self, i: usize, language: &str) -> Result<Value> {
        self.call("transcribe", json!({"op": "create", "ids": [self.id(i)], "language": language}))
    }
    fn languages(&self, i: usize) -> Vec<String> {
        self.app.project().media[&self.media(i)].heard().map(|t| t.language.clone()).collect()
    }
}
impl Drop for K {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
    }
}
/// A Chinese recording whose file says English, and that begins with a minute in which nobody speaks: it is heard as what it is, and the answer says why.
#[test]
fn what_is_spoken_decides() {
    let _g = ONE.lock();
    let ears = Ears::new(&["zh-Hans", "en"], &["en-US"], |_, _, l| if l == "zh-Hans" { 0.85 } else { 0.4 });
    let k = K::new(&[("lesson", talk(150.0, 62.0, 1.0))]);
    let id = k.media(0);
    k.app.engine.doc.edit("tag", "", |p| {
        p.media_mut(id)?.info.audio[0].language = "eng".into();
        Ok(())
    }).unwrap();
    let o = k.listen(0, "auto").unwrap();
    let t = &o["transcripts"][0];
    assert_eq!((t["language"].as_str(), k.languages(0)), (Some("zh-Hans"), vec!["zh-Hans".to_string()]), "{o}");
    let a = &t["auto"];
    assert!(a["by"] == "heard" && a["others"] == json!(["en"]) && a["mixed"].is_null() && a["doubtful"].is_null(), "{o}");
    assert!(a["why"].as_str().unwrap().contains("Chinese (Simplified) was heard best") && a["tried"][0]["language"] == "zh-Hans" && a["tried"][1]["score"].as_f64() < a["tried"][0]["score"].as_f64(), "{o}");
    // short pieces of speech, not its beginning
    let tried: Vec<_> = ears.tried.lock().iter().filter(|x| x.0 == "en").cloned().collect();
    assert!((2..=4).contains(&tried.len()) && tried.iter().all(|x| x.1 > 60.0 && x.2 - x.1 < 9.0), "{tried:?}");
    // a language that is asked for is not looked into
    let o = k.listen(0, "en").unwrap();
    assert!(o["transcripts"][0]["auto"].is_null(), "{o}");
}
/// Heard about as well in both: what the project has decides, then what this Mac is set to.
#[test]
fn what_is_likely_decides_what_is_close() {
    let _g = ONE.lock();
    Ears::new(&["zh-Hans", "en"], &["en-US"], |_, _, _| 0.7);
    let k = K::new(&[("a", talk(40.0, 1.0, 1.0)), ("b", talk(41.0, 1.0, 1.0))]);
    let o = k.listen(1, "auto").unwrap();
    assert!(o["transcripts"][0]["language"] == "en" && o["transcripts"][0]["auto"]["by"] == "close" && o["transcripts"][0]["auto"]["why"].as_str().unwrap().contains("this Mac is set to it"), "{o}");
    k.listen(0, "zh-Hans").unwrap();
    k.ok("transcript", json!({"op": "remove", "ids": [k.id(1)]}));
    let o = k.listen(1, "auto").unwrap();
    assert!(o["transcripts"][0]["language"] == "zh-Hans" && o["transcripts"][0]["auto"]["why"].as_str().unwrap().contains("other transcripts of this project"), "{o}");
}
/// Two languages in one recording: told, with what to do.
#[test]
fn a_mixed_recording_is_told() {
    let _g = ONE.lock();
    // Chinese, and English in its last quarter
    Ears::new(&["zh-Hans", "en"], &["zh-Hans-CN"], |_, at, l| if (at > 88.0) == (l == "en") { 0.9 } else { 0.2 });
    let k = K::new(&[("lesson", talk(120.0, 1.0, 1.0))]);
    let o = k.listen(0, "auto").unwrap();
    let a = &o["transcripts"][0]["auto"];
    assert!(o["transcripts"][0]["language"] == "zh-Hans" && a["mixed"] == "en" && a["say"].as_str().unwrap().contains("language=en"), "{o}");
}
/// None of the languages of this Mac: which to add is said, nothing is written down; with others it is left out and they are not.
#[test]
fn nonsense_is_not_written_down() {
    let _g = ONE.lock();
    // the soft one is Chinese
    Ears::new(&["en"], &["zh-Hans-CN", "en-CN"], |loud, _, _| if loud < 0.1 { 0.15 } else { 0.9 });
    let k = K::new(&[("english", talk(30.0, 1.0, 1.0)), ("chinese", talk(31.0, 1.0, 0.2))]);
    let e = format!("{:#}", k.listen(1, "auto").unwrap_err());
    assert!(e.contains("does not sound like English") && e.contains("probably in Chinese (Simplified) (zh-Hans)") && e.contains("Dictation") && e.contains("language=en"), "{e}");
    assert!(k.languages(1).is_empty());
    let o = k.ok("transcribe", json!({"op": "create", "ids": [k.id(0), k.id(1)]}));
    let of = |i: usize| o["transcripts"].as_array().unwrap().iter().find(|t| t["media"] == k.id(i).as_str()).unwrap().clone();
    assert!(of(0)["words"].as_u64().unwrap() > 10 && of(1)["reason"] == "another_language" && of(1)["language"] == "zh-Hans" && of(1)["say"].as_str().unwrap().contains("probably"), "{o}");
    assert_eq!((k.languages(0), k.languages(1)), (vec!["en".to_string()], vec![]));
    // whoever wants it has it
    k.listen(1, "en").unwrap();
    assert_eq!(k.languages(1), ["en"]);
}
/// What was taken for the wrong language goes when that is said, unless somebody has corrected it; else one language stands beside the other.
#[test]
fn the_wrong_guess_goes() {
    let _g = ONE.lock();
    Ears::new(&["zh-Hans", "en"], &["en-US"], |_, _, l| if l == "en" { 0.8 } else { 0.3 });
    let k = K::new(&[("a", talk(30.0, 1.0, 1.0)), ("b", talk(31.0, 1.0, 1.0))]);
    let instead = |i: usize| k.ok("transcribe", json!({"op": "create", "ids": [k.id(i)], "language": "zh-Hans", "instead": "en"}));
    k.listen(0, "auto").unwrap();
    k.listen(0, "zh-Hans").unwrap();
    assert_eq!(k.languages(0), ["zh-Hans", "en"]);
    instead(0);
    assert_eq!(k.languages(0), ["zh-Hans"]);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.languages(0), ["zh-Hans", "en"]);
    // corrected
    k.listen(1, "auto").unwrap();
    k.ok("transcript", json!({"op": "set", "id": k.id(1), "words": [0, 0], "text": "World"}));
    instead(1);
    assert_eq!(k.languages(1), ["zh-Hans", "en"]);
    let e = k.call("transcribe", json!({"op": "create", "ids": [k.id(1)], "language": "en", "instead": "klingon"})).unwrap_err();
    assert!(format!("{e:#}").contains("'klingon' is not known"), "{e:#}");
}
/// Words that came as one are parted where it is quiet, and a cut by them goes through none.
#[test]
fn estimated_words_are_parted_where_it_is_quiet() {
    let _g = ONE.lock();
    // how it is really said: by their lengths they would part at 0.9, 1.3 and 1.97 s
    let said = [(0.5, 0.8), (0.88, 1.45), (1.55, 1.8), (1.9, 2.5)];
    let h = |a: f64, b: f64, t: &str| Heard { start: a, end: b, text: t.into(), confidence: 0.9 };
    pn_speech::use_recogniser(Arc::new(script::Script::new("en", vec![h(0.5, 2.5, "one two three four"), h(3.2, 3.6, "five")])));
    let k = K::new(&[("words", script::voice(4.0, &[&said[..], &[(3.2, 3.6)]].concat(), 48000))]);
    k.ok("place", json!({"source": {"media": k.id(0)}, "mode": "append"}));
    k.listen(0, "en").unwrap();
    let p = k.app.project();
    let w: Vec<(f64, f64, bool)> = p.media[&k.media(0)].heard().next().unwrap().words.iter().map(|w| (w.start.secs(), w.end.secs(), w.estimated)).collect();
    assert_eq!(w.len(), 5);
    for (w, s) in w.iter().zip(&said) {
        assert!((w.0 - s.0).abs() < 0.05 && (w.1 - s.1).abs() < 0.05 && w.2, "{w:?} {s:?}");
    }
    // there is a pause on both sides: nothing to warn of, and what stays is whole
    let o = k.ok("transcript", json!({"op": "delete", "words": [1, 1]}));
    assert!(o["estimated_cuts"].is_null(), "{o}");
    let q = k.app.project().active().unwrap().clone();
    let cuts: Vec<(f64, f64)> = q.audio.iter().flat_map(|t| &t.clips).map(|c| (c.src_in.secs(), (c.src_in + c.dur).secs())).collect();
    assert!(cuts.len() == 2 && cuts[0].1 > 0.78 && cuts[0].1 < 0.90 && cuts[1].0 > 1.43 && cuts[1].0 < 1.57, "{cuts:?}");
}
