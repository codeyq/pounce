//! What is written in a project (title-font-tools): words that no dictionary has (`qc op=spelling`), fonts that may be used and those that people like
//! (`app_info topic=fonts`, `title op=font_set`), words that are right all the same (`title op=words`).
use super::*;
use pn_render::titles;
use pn_speech::spell as speller;
use std::collections::{BTreeMap, BTreeSet};

/// Texts of one check.
const MOST: usize = 20_000;
/// One text of a project.
struct Written {
    /// Of the timeline it is in; what it is of.
    address: String,
    at: Time,
    text: String,
    /// "" = not stated.
    language: String,
    font: String,
}
/// What is written in a timeline: titles, subtitles, texts of compositions, texts that clips have in the place of those of an animation.
fn written(p: &Project, seq: &Sequence, want: &dyn Fn(Id) -> bool) -> Vec<Written> {
    let mut out: Vec<Written> = vec![];
    let font = |set: &ParamSet, def: &str| match set.text("font") {
        "" => def.to_string(),
        f => f.to_string(),
    };
    for (t, c) in seq.video.iter().chain(&seq.subs).flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|x| want(x.1.id)) {
        let language = if t.kind == TrackKind::Subtitle { t.language.clone() } else { String::new() };
        let mut add = |address: String, text: &str, font: String| {
            if !text.trim().is_empty() && out.len() < MOST {
                out.push(Written { address, at: c.start, text: text.into(), language: language.clone(), font })
            }
        };
        match c.kind {
            ClipKind::Title => {
                add(format!("clip:{}", c.id), c.gen_params.text("text"), font(&c.gen_params, t.style.text("font")));
                for r in c.runs.iter().filter(|r| !r.font.is_empty()) {
                    add(format!("clip:{}", c.id), " \u{200b}", r.font.clone())
                }
            }
            ClipKind::Comp => {
                for x in c.gen_params.iter().filter(|v| v.text.is_some() && v.id.contains("text")) {
                    add(format!("generator:{}.{}", c.id, x.id), c.gen_params.text(&x.id), String::new())
                }
                for n in p.comp(c.comp).iter().flat_map(|g| g.all_nodes()).filter(|n| n.schema().is_some_and(|s| s.def("text").is_some()) && n.params.link("text").is_none()) {
                    add(format!("comp:{}/{}.text", c.comp, n.id), n.params.text("text"), n.params.text("font").to_string())
                }
            }
            _ => {}
        }
        for (k, v) in c.input.over.iter().filter(|x| x.0.starts_with("text:")) {
            add(format!("clip:{} {k}", c.id), v, String::new())
        }
    }
    // (a composition that several clips show says it once)
    let mut seen = BTreeSet::new();
    out.retain(|w| !w.address.starts_with("comp:") || seen.insert(w.address.clone()));
    out
}
/// Letters that no dictionary here is of: Han, kana, Hangul, Thai and the like have no spelling to check.
fn has_letters(c: char) -> bool {
    c.is_alphabetic() && !matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1100..=0x11FF | 0x1780..=0x17FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x3FFFF)
}
/// The text with spaces in the place of what is not looked at (as many characters): other scripts, addresses, words in braces, names with @ and #, what has digits.
fn checked(text: &str) -> (String, bool, bool) {
    let mut out = String::new();
    let (mut some, mut other) = (false, false);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let end = chars[i..].iter().position(|c| *c == '}').map_or(chars.len(), |k| i + k + 1);
            (i..end).for_each(|_| out.push(' '));
            i = end;
            continue;
        }
        if chars[i].is_whitespace() {
            out.push(if chars[i] == '\n' { '\n' } else { ' ' });
            i += 1;
            continue;
        }
        let end = chars[i..].iter().position(|c| c.is_whitespace() || *c == '{').map_or(chars.len(), |k| i + k);
        let word: String = chars[i..end].iter().collect();
        let skip = word.contains("://") || word.contains('@') || word.starts_with('#') || word.starts_with("www.") || word.chars().any(|c| c.is_numeric()) || word.contains('_');
        for c in word.chars() {
            let mine = has_letters(c);
            other |= c.is_alphabetic() && !mine;
            some |= mine && !skip;
            out.push(if skip || c.is_alphabetic() && !mine { ' ' } else { c })
        }
        i = end
    }
    (out, some, other)
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let some = a.get("clips").map(|_| a.need_clips("clips", app, &seq)).transpose()?;
    let want = |id: Id| some.as_ref().is_none_or(|l| l.contains(&id));
    let list = written(&p, &seq, &want);
    let asked: Vec<String> = a.strings("languages");
    let have = speller::speller().languages();
    ensure!(!have.is_empty(), "this Mac has no dictionaries");
    let mut known: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut dictionary = |l: &str| known.entry(l.to_string()).or_insert_with(|| speller::dictionary(l)).clone();
    let mut own: Vec<String> = vec![];
    for l in &asked {
        own.push(dictionary(l).with_context(|| format!("this Mac has no dictionary of '{l}'; it has {}", have.join(", ")))?)
    }
    if own.is_empty() {
        // what the person writes in, and English
        for l in speller::preferred().iter().map(String::as_str).chain(["en"]) {
            if let Some(d) = dictionary(l).filter(|d| !own.contains(d)) {
                own.push(d)
            }
        }
    }
    let guess = a.bool("guesses") != Some(false);
    let limit = a.u32("limit").unwrap_or(500) as usize;
    let (mut issues, mut not, mut fonts) = (vec![], vec![], vec![]);
    let mut more = 0;
    let mut guesses: BTreeMap<(String, String), Vec<speller::Miss>> = BTreeMap::new();
    let installed = titles::fonts();
    for (i, w) in list.iter().enumerate() {
        if i % 64 == 0 {
            super::produce::cancel(c)?;
            (c.progress)(i as f64 / list.len().max(1) as f64, "reading")
        }
        let here = || json!({"address": w.address, "at": time_json(&seq, w.at)});
        if !w.font.is_empty() {
            let there = installed.iter().any(|f| f.name.eq_ignore_ascii_case(&w.font) || f.local == w.font);
            let why = if !there { Some("not installed") } else if !p.writing.allows(&w.font) { Some("not one of the fonts that may be used") } else { None };
            if let Some(why) = why {
                fonts.push(with(here(), json!({"font": w.font, "why": why})))
            }
        }
        if w.text.trim_matches([' ', '\u{200b}']).is_empty() {
            continue;
        }
        let (text, some, other) = checked(&w.text);
        if other && !some {
            not.push(with(here(), json!({"why": "written without words of their own to look up"})));
            continue;
        }
        // in its own language, where it says so and there is a dictionary
        let dicts = match (asked.is_empty(), w.language.as_str()) {
            (true, l) if !l.is_empty() => match dictionary(l) {
                Some(d) => vec![d],
                None => {
                    not.push(with(here(), json!({"why": format!("this Mac has no dictionary of '{l}'")})));
                    continue;
                }
            },
            _ => own.clone(),
        };
        let key = (text.clone(), dicts.join(","));
        let found = match guesses.get(&key) {
            Some(f) => f.clone(),
            None => {
                let f = speller::check_all(&text, &dicts, &[]);
                guesses.insert(key, f.clone());
                f
            }
        };
        for u in found {
            if p.writing.knows(&u.word) {
                continue;
            }
            if issues.len() >= limit {
                more += 1;
                continue;
            }
            issues.push(with(here(), json!({"word": u.word, "from": u.from, "to": u.to, "text": w.text.chars().take(200).collect::<String>(), "guesses": if guess { json!(u.guesses) } else { json!([]) }, "languages": dicts})))
        }
    }
    let mut o = json!({"pass": issues.is_empty() && fonts.is_empty(), "issues": issues, "texts": list.len(), "languages": own, "fonts": fonts});
    if more > 0 {
        o["more"] = json!(more)
    }
    if !not.is_empty() {
        o["not_checked"] = json!(not)
    }
    Ok(o.into())
}

// ------------------------------------------------------------------ fonts
fn favourites_file() -> std::path::PathBuf {
    support_dir().join("fonts.json")
}
/// Fonts that the person at this Mac likes.
pub fn favourites() -> Vec<String> {
    let t = std::fs::read(favourites_file()).unwrap_or_default();
    let v: Value = serde_json::from_slice(&t).unwrap_or_default();
    v["favourites"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).take(1000).map(str::to_string).collect()
}
/// Families that the titles of the project name, and how often.
pub fn used(p: &Project) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for s in p.sequences.values() {
        for w in written(p, s, &|_| true).into_iter().filter(|w| !w.font.is_empty()) {
            *m.entry(w.font).or_default() += 1
        }
    }
    m
}
pub(super) fn info(app: &App) -> Value {
    let p = app.project();
    let (liked, used) = (favourites(), used(&p));
    let all = titles::fonts();
    let list: Vec<Value> = all
        .iter()
        .map(|f| {
            let mut o = json!({"font": f.name});
            if f.local != f.name {
                o["local"] = json!(f.local)
            }
            for (k, on) in [("cjk", f.cjk), ("monospaced", f.mono), ("favourite", liked.contains(&f.name)), ("not_allowed", !p.writing.allows(&f.name))] {
                if on {
                    o[k] = json!(true)
                }
            }
            if let Some(n) = used.get(&f.name) {
                o["used"] = json!(n)
            }
            o
        })
        .collect();
    let gone: Vec<&String> = used.keys().filter(|u| !all.iter().any(|f| f.name.eq_ignore_ascii_case(u) || f.local == **u)).collect();
    json!({"fonts": list, "allowed": p.writing.fonts, "favourites": liked, "not_installed": gone, "dictionaries": speller::speller().languages(), "words": p.writing.words})
}
/// `title op=font_set`: what people like, what may be used in the project.
pub(super) fn font_set(app: &App, a: &Args) -> Result<Out> {
    let names = a.strings("fonts");
    ensure!(!names.is_empty(), "fonts: names of families");
    let all = titles::fonts();
    let mut list: Vec<String> = vec![];
    for n in &names {
        let f = all.iter().find(|f| f.name.eq_ignore_ascii_case(n) || f.local == *n);
        // (one that is not there can be taken off a list)
        let off = a.bool("favourite") != Some(true) && a.bool("allowed") != Some(true);
        match f {
            Some(f) => list.push(f.name.clone()),
            None if off => list.push(n.clone()),
            None => bail!("the font '{n}' is not installed"),
        }
    }
    let (fav, allow) = (a.bool("favourite"), a.bool("allowed"));
    ensure!(fav.is_some() || allow.is_some(), "say favourite or allowed, true or false");
    let mut o = json!({});
    if let Some(on) = fav.filter(|_| a.bool("dry_run") != Some(true)) {
        let mut v = favourites();
        for n in &list {
            v.retain(|x| x != n);
            if on {
                v.push(n.clone())
            }
        }
        v.sort_by_key(|x| x.to_lowercase());
        std::fs::create_dir_all(support_dir())?;
        write_atomic(&favourites_file(), serde_json::to_string_pretty(&json!({"favourites": v}))?.as_bytes())?;
        o["favourites"] = json!(v)
    }
    if let Some(on) = allow {
        let ((), info) = app.mutate(a, "Fonts that may be used", |p| {
            for n in &list {
                p.writing.fonts.retain(|x| !x.eq_ignore_ascii_case(n));
                if on {
                    p.writing.fonts.push(n.clone())
                }
            }
            p.writing.fonts.sort_by_key(|x| x.to_lowercase());
            Ok(())
        })?;
        o = with(info, o);
        o["allowed"] = json!(app.project().writing.fonts)
    }
    Ok(o.into())
}
/// `title op=words`: words that are right in this project.
pub(super) fn words(app: &App, a: &Args) -> Result<Out> {
    let list = a.strings("words");
    if list.is_empty() {
        return Ok(json!({"words": app.project().writing.words}).into());
    }
    let on = a.bool("remove") != Some(true);
    let ((), info) = app.mutate(a, if on { "Words that are right" } else { "Forget words" }, |p| {
        let mut n = 0;
        for w in &list {
            n += p.writing.teach(w, on) as usize
        }
        ensure!(n > 0, "{}", if on { "these words are right already" } else { "none of these words is on the list" });
        Ok(())
    })?;
    Ok(with(info, json!({"words": app.project().writing.words})).into())
}
