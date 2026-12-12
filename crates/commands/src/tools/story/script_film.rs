//! `assemble op=script`: a film out of a text. It is said by a voice of this Mac, pictures of the project that show what is said lie over it, with captions, music and the right loudness.
use super::super::voices;
use super::*;

/// Seconds of silence between sentences, and between paragraphs.
const PAUSE: f64 = 0.28;
const BREAK: f64 = 0.7;
/// Letters at most.
const MOST: usize = 12_000;
const LOUD: f64 = -14.0;

/// The sentences of a text, and whether a paragraph ends behind each.
fn sentences(text: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let c: Vec<char> = line.chars().collect();
        let (mut now, begun) = (String::new(), out.len());
        for (i, x) in c.iter().enumerate() {
            now.push(*x);
            let next = c.get(i + 1);
            let ends = match x {
                '。' | '！' | '？' | '；' | '!' | '?' | ';' | '…' => !next.is_some_and(|n| "。！？；!?;…”’」』\"')）".contains(*n)),
                // (a number has a point too)
                '.' => next.is_none_or(|n| n.is_whitespace()),
                '”' | '」' | '』' => i > 0 && "。！？!?…".contains(c[i - 1]),
                _ => false,
            };
            // (a word or two go along with what comes next)
            if ends && now.trim().chars().count() >= 4 {
                out.push((now.trim().to_string(), false));
                now.clear()
            }
        }
        if !now.trim().is_empty() {
            let short = now.trim().chars().count() < 4 && out.len() > begun;
            match out.last_mut() {
                Some(l) if short => {
                    l.0.push(' ');
                    l.0 += now.trim()
                }
                _ => out.push((now.trim().to_string(), false)),
            }
        }
        if let Some(l) = out.last_mut() {
            l.1 = true
        }
    }
    out
}
/// The language that a text is in, as voices name it.
fn language(text: &str) -> &'static str {
    let many = |f: &dyn Fn(u32) -> bool| text.chars().filter(|c| f(*c as u32)).count();
    let (kana, hangul, han) = (many(&|c| (0x3040..0x3100).contains(&c)), many(&|c| (0xac00..0xd7b0).contains(&c)), many(&|c| (0x4e00..0xa000).contains(&c)));
    let letters = many(&|c| char::from_u32(c).is_some_and(|c| c.is_ascii_alphabetic()));
    match () {
        _ if kana * 8 > han && kana > 2 => "ja",
        _ if hangul * 3 > letters && hangul > 2 => "ko",
        _ if han * 2 > letters && han > 1 => "zh",
        _ => "en",
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let text = a.need("text")?;
    let list = sentences(text);
    ensure!(!list.is_empty(), "text: there is nothing to say");
    let n = text.chars().count();
    ensure!(n <= MOST, "text: {n} letters; a film is made of at most {MOST}");
    let named = media_ids(&p, &Args::new(json!({"ids": a.get("ids").cloned().unwrap_or(json!([]))}))?)?;
    let seen = |i: &&Id| p.media.get(i).is_some_and(|m| m.info.has_video() || m.info.is_still());
    let pictures: Vec<Id> = if a.get("ids").is_some() { named.iter().filter(seen).copied().collect() } else { all_footage(&p).into_iter().chain(all_photos(&p)).collect() };
    ensure!(!pictures.is_empty(), "there are no pictures to show: import recordings or photos first");
    let voice = match a.str("voice") {
        Some(v) => v.to_string(),
        None => voices::voice_for(language(text))?,
    };
    let speed = a.f64("speed").unwrap_or(100.0);
    ensure!((voices::SPEED.0..=voices::SPEED.1).contains(&speed), "speed: {speed} %; {} to {} % of the voice's own", voices::SPEED.0, voices::SPEED.1);
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"sentences": list.len(), "voice": voice, "pictures": pictures.len(), "note": "Nothing was made."}).into());
    }
    // said sentence by sentence: so it is known when each of them is
    let (mut samples, mut rate, mut lines, mut by): (Vec<f32>, u32, Vec<(f64, f64)>, String) = (vec![], 0, vec![], String::new());
    for (i, (s, ends)) in list.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(0.4 * i as f64 / list.len() as f64, "saying it");
        let (x, who) = voices::say(app, c, s, &voice, speed, 0.0)?;
        ensure!(rate == 0 || rate == x.rate, "the voice {voice} changes its sample rate in the middle of the text");
        (rate, by) = (x.rate, who);
        // (what is silent before and behind it is not a part of it)
        let loud = |v: &f32| v.abs() > 0.003;
        let (from, to) = (x.samples.iter().position(loud).unwrap_or(0), x.samples.iter().rposition(loud).map_or(x.samples.len(), |k| k + 1));
        let edge = rate as usize / 25;
        let part = &x.samples[from.saturating_sub(edge)..(to + edge).min(x.samples.len())];
        let begin = samples.len() as f64 / rate as f64;
        samples.extend_from_slice(part);
        lines.push((begin, samples.len() as f64 / rate as f64));
        let quiet = if *ends { BREAK } else { PAUSE };
        samples.resize(samples.len() + (quiet * rate as f64) as usize, 0.0)
    }
    ensure!(samples.iter().any(|x| x.abs() > 0.003), "the voice {voice} has no sound for this text");
    let secs = samples.len() as f64 / rate as f64;
    let words: String = list[0].0.chars().take(24).collect();
    let name = a.str("name").map_or_else(|| words.trim_end_matches(['.', '。', ',', '，']).to_string(), String::from);
    let mut m = voices::recording(app, "Speech", &format!("Speech {words}"), rate, &samples)?;
    for (k, v) in voices::KEPT.iter().zip([text.to_string(), voice.clone(), format!("{speed}"), "0".into()]) {
        m.fields.insert(k.to_string(), v);
    }
    let file = m.path.clone();
    let mut notes: Vec<String> = vec![];
    let r = app.batch(a, "Film from text", || {
        let call = |tool: &str, v: Value| -> Result<Value> {
            ensure!(!(c.cancelled)(), "cancelled");
            Ok(app.call(c, tool, v)?.json)
        };
        let media = pn_model::by_ai::with(Some((&by, "speech")), || {
            app.mutate(&Args::new(json!({}))?, "Film from text", |p| {
                let b = super::super::produce::bin(p, "Speech");
                Ok(p.add_media(MediaItem { bin: b, ..m.clone() }))
            })
        })?.0;
        let id = mid(media);
        let items: Vec<Value> = list.iter().zip(&lines).map(|(s, t)| json!({"text": s.0, "start": t.0, "end": t.1})).collect();
        call("transcript", json!({"op": "import", "id": id, "language": language(text), "items": items}))?;
        (c.progress)(0.45, "making music");
        let music = match a.str("music") {
            Some("none") => Value::Null,
            Some(m) => json!(m),
            None => match call("sound_library", json!({"op": "compose", "style": a.str("style").unwrap_or("lofi"), "secs": (secs + 1.0).clamp(8.0, 600.0), "place": false})) {
                Ok(o) => o["media"].clone(),
                Err(e) => {
                    notes.push(format!("there is no music: {e:#}"));
                    Value::Null
                }
            },
        };
        let said: Vec<Value> = list.iter().zip(&lines).map(|(s, t)| json!({"media": id, "start": t.0, "end": t.1, "text": s.0})).collect();
        let ids: Vec<String> = std::iter::once(media).chain(pictures.iter().copied()).map(mid).collect();
        let mut v = json!({"op": "rough_cut", "ids": ids, "lines": said, "photos": true, "titles": false, "name": name, "images": false});
        for k in ["size", "rate", "seed"] {
            if let Some(x) = a.get(k) {
                v[k] = x.clone()
            }
        }
        if !music.is_null() {
            v["music"] = music
        }
        let cut = call("assemble", v)?;
        let of = cut["timeline"].as_str().context("no timeline was made")?.to_string();
        // (what is said is in the captions: marks of every sentence would be chapters)
        app.mutate(&Args::new(json!({}))?, "Film from text", |p| {
            let s = p.active_sequence;
            p.seq_mut(s)?.markers.clear();
            Ok(())
        })?;
        if a.bool("captions").unwrap_or(true)
            && let Err(e) = call("subtitle", json!({"op": "from_speech", "timeline": of}))
        {
            notes.push(format!("there are no captions: {e:#}"))
        }
        if let Err(e) = call("audio_process", json!({"op": "normalize", "target": "master", "level": LOUD, "timeline": of})) {
            notes.push(format!("the loudness is as it is: {e:#}"))
        }
        Ok(json!({"timeline": of, "speech": id, "voice": voice, "sentences": list.len(), "seconds": r3(secs), "cuts": cut["cuts"].as_array().map_or(0, Vec::len)}))
    });
    let (o, info) = r.map_err(|e| super::super::produce::unmade(&[file], e))?;
    let mut o = with(info, o);
    if !notes.is_empty() {
        o["warnings"] = json!(notes)
    }
    Ok(o.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_text_falls_into_sentences() {
        let of = |t: &str| sentences(t).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(of("It costs 3.50 euros. Really? Yes!\n\nA new one"), ["It costs 3.50 euros.", "Really?", "Yes!", "A new one"]);
        assert_eq!(of("今天去海边。天气很好！“你来吗？”她问。好。"), ["今天去海边。", "天气很好！", "“你来吗？”", "她问。好。"]);
        assert_eq!(sentences("One. Two two two.\nThree.").iter().map(|x| x.1).collect::<Vec<_>>(), [false, true, true]);
        assert!(of(" \n ").is_empty() && of("No end") == ["No end"]);
        for (t, want) in [("今天去海边", "zh"), ("Hello 世界", "en"), ("今日は海へ行きます", "ja"), ("안녕하세요 여러분", "ko"), ("42", "en")] {
            assert_eq!(language(t), want, "{t}");
        }
    }
}
