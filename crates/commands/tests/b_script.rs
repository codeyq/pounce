//! txt-script-align: synthetic reads of a screenplay (takes that read scenes with misheard, dropped and added words, a restart, chatter) are
//! aligned to its lines; at least 95 % of the lines are said by a take that really says them, on V1 and A1 in the order of the script, and the
//! other takes of a line lie beside it on the alternate tracks. Fountain, Final Draft and plain text give the same cut.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, p: f64) -> bool {
        (self.next() % 10_000) as f64 / 10_000.0 < p
    }
}
const WORDS: &str = "the a we had driven all night to see this valley it was cold up there on ridge river light morning never again you said nothing about \
money house father brother train station letter window kitchen table quiet road north winter summer coffee laugh promise remember forget truth \
answer question doctor sister mountain bridge harbour stone garden candle music silence storm because maybe always tomorrow yesterday \
listen carry break follow open close bring leave stay wait run walk speak hold build burn find lose keep send take give";
/// The script: (scene, speaker, words of the line).
fn script() -> Vec<(usize, &'static str, Vec<String>)> {
    let words: Vec<&str> = WORDS.split_whitespace().collect();
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let speakers = ["ANNA", "BOB", "CARL"];
    let short = [vec!["Yes."], vec!["No", "way."], vec!["Okay", "then."], vec!["Why?"]];
    let mut out = vec![];
    for (scene, n) in [(0, 16), (1, 14)] {
        for i in 0..n {
            let line: Vec<String> = if i % 7 == 3 {
                short[(i / 7 + scene) % 4].iter().map(|s| s.to_string()).collect()
            } else {
                let len = 4 + r.below(10) as usize;
                let mut v: Vec<String> = (0..len).map(|_| words[r.below(words.len() as u64) as usize].to_string()).collect();
                v[0] = v[0][..1].to_uppercase() + &v[0][1..];
                *v.last_mut().unwrap() += ".";
                v
            };
            out.push((scene, speakers[(i + scene) % 3], line));
        }
    }
    out
}
fn fountain(s: &[(usize, &str, Vec<String>)]) -> String {
    let mut t = String::from("Title: The Valley\nAuthor: Nobody\n\n");
    let mut scene = usize::MAX;
    for (sc, who, line) in s {
        if *sc != scene {
            scene = *sc;
            t += &format!("{}\n\nThey come in.\n\n", ["INT. KITCHEN - NIGHT", "EXT. RIDGE - DAWN"][*sc]);
        }
        t += &format!("{who}\n(quietly)\n{}\n\n", line.join(" "));
    }
    t
}
fn fdx(s: &[(usize, &str, Vec<String>)]) -> String {
    let mut t = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FinalDraft DocumentType=\"Script\" Version=\"5\"><Content>\n");
    let mut scene = usize::MAX;
    for (sc, who, line) in s {
        if *sc != scene {
            scene = *sc;
            t += &format!("<Paragraph Type=\"Scene Heading\"><Text>{}</Text></Paragraph>\n", ["INT. KITCHEN - NIGHT", "EXT. RIDGE - DAWN"][*sc]);
        }
        t += &format!("<Paragraph Type=\"Character\"><Text>{who}</Text></Paragraph>\n<Paragraph Type=\"Dialogue\"><Text>{}</Text></Paragraph>\n", line.join(" "));
    }
    t + "</Content></FinalDraft>\n"
}
fn text(s: &[(usize, &str, Vec<String>)]) -> String {
    s.iter().map(|(_, who, line)| format!("{who}: {}\n", line.join(" "))).collect()
}
/// A recogniser that mishears: a letter of 7 % of the words is wrong, 3 % are not heard, "um" comes in 3 % of the gaps.
fn heard(w: &str, r: &mut Rng) -> Option<Vec<String>> {
    if r.chance(0.03) {
        return None;
    }
    let mut w = w.trim_end_matches(['.', '?', ',']).to_lowercase();
    if r.chance(0.07) && w.len() > 2 {
        let i = 1 + r.below(w.len() as u64 - 1) as usize;
        w.replace_range(i..i + 1, ["e", "a", "o", "i"][r.below(4) as usize]);
    }
    let mut v = vec![w];
    if r.chance(0.03) {
        v.push("um".into())
    }
    Some(v)
}
/// A take reads `lines` of the script (indices; a repeated index is a restart); its transcript and where each line was said (media seconds).
fn take(s: &[(usize, &str, Vec<String>)], lines: &[usize], seed: u64, chatter: bool) -> (Transcript, Vec<(usize, f64, f64)>) {
    let mut r = Rng(seed);
    let mut t = 1.0;
    let mut words = vec![];
    let mut truth = vec![];
    let say = |w: &str, t: &mut f64, words: &mut Vec<Word>| {
        words.push(Word::new(Time::from_secs(*t), Time::from_secs(*t + 0.3), w));
        *t += 0.35;
    };
    say("action", &mut t, &mut words);
    t += 0.8;
    if chatter {
        for w in "so where do we put the camera for this one then".split(' ') {
            say(w, &mut t, &mut words)
        }
    }
    for i in lines {
        let a = t;
        let mut last = t;
        for w in &s[*i].2 {
            for x in heard(w, &mut r).unwrap_or_default() {
                say(&x, &mut t, &mut words);
                last = t - 0.05;
            }
        }
        truth.push((*i, a, last));
        t += 0.9;
    }
    say("cut", &mut t, &mut words);
    (Transcript { language: "en".into(), source: "script".into(), words, ..Default::default() }, truth)
}
struct Kit {
    app: Arc<App>,
    /// media, and (line, from, to) of what it says
    takes: Vec<(Id, Vec<(usize, f64, f64)>)>,
    lines: Vec<(usize, &'static str, Vec<String>)>,
}
fn kit() -> Kit {
    let lines = script();
    let (a, b): (Vec<usize>, Vec<usize>) = ((0..16).collect(), (16..30).collect());
    let mut restart: Vec<usize> = (0..6).collect();
    restart.extend(3..10);
    let reads: Vec<(Vec<usize>, bool)> = vec![(a.clone(), false), (a.clone(), true), (restart, false), (b.clone(), false), (b[2..].to_vec(), true), (vec![], true)];
    let mut p = Project::default();
    let mut takes = vec![];
    for (k, (which, chatter)) in reads.iter().enumerate() {
        let (tr, truth) = take(&lines, which, 1000 + k as u64, *chatter);
        let d = Time::from_secs(240.0);
        let info = MediaInfo {
            duration: d,
            video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: R.to_frame(d), par: 1.0, ..Default::default() }],
            audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
            ..Default::default()
        };
        let id = p.add_media(MediaItem { name: format!("take {}", k + 1), path: format!("/m/take{}.mov", k + 1), info, offline: true, transcripts: vec![Arc::new(tr)], ..Default::default() });
        takes.push((id, truth));
    }
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, takes, lines }
}
fn call(app: &App, tool: &str, v: Value) -> Value {
    app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
/// Whether a read in the answer (media, source) is a true read of the line.
fn true_read(k: &Kit, line: usize, media: &Value, source: &Value) -> bool {
    let id = pn_commands::id_of(media).unwrap();
    let (a, b) = (source[0].as_f64().unwrap(), source[1].as_f64().unwrap());
    k.takes.iter().filter(|t| t.0 == id).flat_map(|t| &t.1).any(|(i, x, y)| *i == line && a <= *x + 0.01 && b >= *y - 0.01 && a > x - 0.6 && b < y + 0.6)
}
/// 29 of 30 lines by a true read (line 25 is cut where its last word ends: the truth here has the "um" after it in the line).
#[test]
fn synthetic_reads_align_to_the_lines() {
    let k = kit();
    let before = project_bytes(&k.app.project(), None).unwrap();
    let o = call(&k.app, "transcript", json!({"op": "align_script", "text": fountain(&k.lines), "format": "fountain"}));
    assert_eq!((o["title"].as_str(), o["scenes"].as_u64(), o["of"].as_u64()), (Some("The Valley"), Some(2), Some(30)), "{o}");
    let rows = o["lines"].as_array().unwrap();
    let mut right = 0;
    let (mut alts, mut true_alts) = (0, 0);
    let mut seen = 0;
    for (i, r) in rows.iter().enumerate() {
        if r["found"] == true && true_read(&k, i, &r["media"], &r["source"]) {
            right += 1;
        } else {
            println!("line {}: {r}", i + 1);
        }
        for x in r["alternates"].as_array().into_iter().flatten() {
            alts += 1;
            if true_read(&k, i, &x["media"], &x["source"]) {
                true_alts += 1;
            }
        }
        seen += r["alternates"].as_array().map_or(0, |v| v.len()) + usize::from(r["found"] == true);
    }
    let truth: usize = k.takes.iter().map(|t| t.1.len()).sum();
    println!("script: {right} of 30 lines by a true read; alternates {true_alts} of {alts} true; {seen} of {truth} reads found");
    assert!(right * 100 >= 95 * 30, "{right} of 30 lines are said by a take that says them");
    assert!(true_alts * 100 >= 95 * alts.max(1), "{true_alts} of {alts} alternates are true");
    assert!(seen * 100 >= 90 * truth, "{seen} of {truth} reads are found");
    // V1 and A1: the lines in the order of the script, one after the other; the alternates beside them, switched off
    let p = k.app.project();
    let s = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
    let names: Vec<String> = s.video[0].clips.iter().map(|c| c.name.split(' ').next().unwrap().to_string()).collect();
    assert_eq!(names, (1..=30).map(|n| n.to_string()).collect::<Vec<_>>());
    for w in s.video[0].clips.windows(2) {
        assert_eq!(w[0].end(), w[1].start, "no gaps between the lines");
    }
    assert!(s.video.len() > 1 && s.video.iter().skip(1).all(|t| t.muted) && s.audio.iter().skip(1).all(|t| t.muted), "alternates are switched off");
    for t in s.video.iter().skip(1) {
        for c in &t.clips {
            let n: usize = c.name.split(' ').next().unwrap().parse().unwrap();
            let main = s.video[0].clips.iter().find(|x| x.name.split(' ').next() == Some(&n.to_string())).unwrap();
            assert_eq!(c.start, main.start, "an alternate of line {n} begins with it");
        }
    }
    assert_eq!(s.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["INT. KITCHEN - NIGHT", "EXT. RIDGE - DAWN"]);
    // one step of undo
    k.app.engine.doc.undo();
    assert!(project_bytes(&k.app.project(), None).unwrap() == before);
    // Final Draft and plain text give the same cut
    let cut = |o: &Value| o["lines"].as_array().unwrap().iter().map(|r| (r["media"].clone(), r["source"].clone())).collect::<Vec<_>>();
    for (doc, format) in [(fdx(&k.lines), "fdx"), (text(&k.lines), "text")] {
        let x = call(&k.app, "transcript", json!({"op": "align_script", "text": doc, "format": format}));
        assert_eq!(cut(&x), cut(&o), "{format}");
        k.app.engine.doc.undo();
    }
}
#[test]
fn what_is_not_there_is_said() {
    let k = kit();
    let e = format!("{:#}", k.app.call(&Ctx::none(), "transcript", json!({"op": "align_script", "text": "INT. NOWHERE\n\nZED\nNobody ever reads this sentence aloud to anyone at all.\n", "format": "fountain"})).err().expect("it should be refused"));
    assert!(e.contains("none of the 1 lines"), "{e}");
    let e = format!("{:#}", k.app.call(&Ctx::none(), "transcript", json!({"op": "align_script", "text": "just action here", "format": "fountain"})).err().expect("it should be refused"));
    assert!(e.contains("nobody says anything"), "{e}");
    let mut doc = fountain(&k.lines);
    doc += "ZED\nNobody ever reads this sentence aloud to anyone at all.\n";
    let o = call(&k.app, "transcript", json!({"op": "align_script", "text": doc}));
    assert!(o["not_found"].as_array().unwrap().contains(&json!(31)), "{o}");
    assert!(o["warnings"].to_string().contains("of 31 lines are said in no transcript"));
}
