//! `media_search`: footage by what it shows, by an example, or by what is said in it. Everything is looked up in what was measured on this Mac.
use super::*;
use pn_media::Image as Img;
use pn_render::RenderOpts;
use pn_story::facts::Print;
use pn_story::find::{self, Query};
use pn_story::{lexicon, rough};
use pn_vision::frames::Picture;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_search", title: "Find footage", zh: "素材搜索", core: false, ro: true, destr: false, idem: true, ops: &[],
            desc: "Finds stretches of footage. mode=visual (default): query in plain words, English or Chinese (things: \"mountain lake\", 沙漠; light and colour: night, golden, blue; people, close-up, wide; camera: pan, push-in, handheld; lively, calm), and/or like: an example (\"media:7@3.2\" source seconds, \"timeline@12.5\", or a picture file). mode=transcript: words that are said, exact or similar (fuzzy=true), in media and, with timeline=, where they are on it. mode=seen: text that can be read in pictures and things in them, of footage that media_analyze(op=ocr or objects, write=true) has looked at: from, to, text and where it is (bounds: x, y, w, h in shares of the picture); without query everything that is seen in ids. Hits carry media, from/to and best in source seconds (ready for place: source {media, in, out}), a score 0..1 and why. Words that nothing here shows are named in unknown_words instead of guessed. Footage that was not looked at yet is named in not_measured; measure=true looks at it now (about real time), assemble(op=shots) does too.",
            schema: || obj(json!({"query": st("Plain words."), "like": st("media:7@3.2, timeline@12.5 or a picture file."), "mode": en(&["visual", "transcript", "seen"], "What is searched."), "ids": strs("Only these media."), "count": int("Hits (default 12)."), "least": num("Smallest score (default 0.3)."), "fuzzy": boolean("transcript: similar words as well."), "measure": boolean("Look at footage that was not looked at yet."), "images": boolean("A numbered sheet of the best moments (default true for visual)."), "timeline": tl_s()})), run }.into(),
    ]
}
/// A rendered picture as the detectors take it.
fn picture(img: &Img) -> Picture {
    let rgb: Vec<u8> = img.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    Picture::from_rgb(img.w, img.h, &rgb)
}
fn example(app: &App, a: &Args, s: &str) -> Result<Print> {
    let p = app.project();
    let img = if let Some(rest) = s.strip_prefix("media:") {
        let (id, t) = rest.split_once('@').unwrap_or((rest, ""));
        let m = parse_id(id).and_then(|i| p.media.get(&i)).with_context(|| format!("like: there is no media:{id}"))?;
        let v = m.info.video.first().with_context(|| format!("like: '{}' has no picture", m.name))?;
        let t = if t.is_empty() { m.info.duration / 2 } else { parse_dur(&json!(t), v.rate).with_context(|| format!("like: '{t}' is no source time"))? };
        ensure!(t.0 >= 0 && (t < m.info.duration || m.info.is_still()), "like: {} s is outside of '{}' ({:.2} s)", t.secs(), m.name, m.info.duration.secs());
        let (w, h) = super::super::view::within((768, 768), v.width.max(1) as f64 / v.height.max(1) as f64);
        super::super::view::real(super::super::view::media_frame(app, &p, m, t, &RenderOpts::new(w, h))?)?
    } else if let Some(t) = s.strip_prefix("timeline@") {
        let seq = app.seq(a)?;
        let t = parse_time(&json!(t), app, &seq)?;
        ensure!(t <= seq.duration(), "like: {} is beyond the end of '{}'", tc(&seq, t), seq.name);
        let (w, h) = pn_engine::Engine::fit_size(&seq, 768, 768);
        super::super::view::real(super::super::view::shot(app, &seq, t, &RenderOpts::new(w, h))?)?
    } else {
        let f = abs_path(s);
        ensure!(f.is_file(), "like: '{s}' is neither media:7@3.2, timeline@12.5 nor a picture file");
        pn_media::load_image(&f)?
    };
    let e = pn_vision::search::describe(0, 0, &picture(&img), false)?;
    Ok(Print::new(&e.print))
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids = media_ids(&p, a)?;
    let count = a.i64("count").unwrap_or(12) as usize;
    if a.str("mode") == Some("transcript") {
        let mut o = said(app, a, &ids, count)?;
        let of: Vec<Id> = if a.get("ids").is_some() { ids } else { p.media.keys().copied().collect() };
        crate::foreign_facts::told(&p, of, &mut o.json);
        return Ok(o);
    }
    if a.str("mode") == Some("seen") {
        return seen(app, a, &ids, count);
    }
    let words = lexicon::words(a.str("query").unwrap_or(""));
    let like = a.str("like").map(|s| example(app, a, s)).transpose()?;
    ensure!(!words.is_empty() || like.is_some(), "give query (words) or like (an example){}", a.str("query").map_or(String::new(), |q| format!("; '{q}' holds no word that can be searched for")));
    let (mut src, mut missing) = (vec![], vec![]);
    if a.bool("measure") == Some(true) {
        let (s, skipped) = footage(app, c, &ids, true, 0.0, 0.95)?;
        (src, missing) = (s, skipped);
    } else {
        for id in &ids {
            let m = &p.media[id];
            match known(&p, *id) {
                Some(f) => src.push(source(m, f)),
                None if m.info.has_video() && !m.info.is_still() => missing.push(format!("{} {}", mid(*id), m.name)),
                None => {}
            }
        }
    }
    let q = Query { words: words.clone(), like, any: false };
    let hits = find::search(&src, &q, count, a.f64("least").unwrap_or(0.3) as f32);
    let list: Vec<Value> = hits.iter().enumerate().map(|(i, h)| json!({"n": i + 1, "media": mid(h.media), "name": h.name, "from": r3(h.from), "to": r3(h.to), "best": r3(h.best), "score": h.score, "why": h.why})).collect();
    let mut o = json!({"hits": list, "searched": src.len(), "words": words});
    let unknown = q.unknown(&src);
    if !unknown.is_empty() {
        o["unknown_words"] = json!(unknown);
    }
    if !missing.is_empty() {
        let n = missing.len();
        o["not_measured"] = json!(missing.into_iter().take(10).chain((n > 10).then(|| format!("{} more", n - 10))).collect::<Vec<_>>());
    }
    let images = if a.bool("images").unwrap_or(true) && !hits.is_empty() { sheet(app, &hits)? } else { vec![] };
    Ok(Out { json: o, images })
}
fn sheet(app: &App, hits: &[find::Hit]) -> Result<Vec<Image>> {
    use super::super::view;
    let p = app.project();
    let cell = (320u32, 180u32);
    let mut tiles = vec![];
    for (i, h) in hits.iter().enumerate().take(16) {
        let m = p.media.get(&h.media).context("media")?;
        let v = m.info.video.first().context("no video")?;
        let (w, hh) = view::within(cell, v.width.max(1) as f64 / v.height.max(1) as f64);
        let pic = view::media_frame(app, &p, m, Time::from_secs(h.best), &RenderOpts::new(w, hh))?;
        let there = if pic.whole().is_ok() { "" } else { " NO PICTURE" };
        let mut img = view::centred(pic.image, cell);
        glyphs::draw(&mut img, &format!("{} {:.2}{there}", i + 1, h.score), 0, 0, 1);
        tiles.push(img);
    }
    let img = view::tile(&tiles, if tiles.len() <= 4 { 2 } else { 4 }, 4);
    Ok(vec![view::pack(&img, &Args::new(json!({}))?, "hits by number, with their score".into())?])
}
/// Where an item is on a timeline at a time of its source.
fn on_timeline(s: &Sequence, id: Id, at: Time) -> Vec<Value> {
    s.tracks()
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.media == id && c.remap.len() < 2 && !c.reverse)
        .filter_map(|c| {
            let at = c.start + Time::from_secs((at - c.src_in).secs() / c.speed.abs().max(1e-6));
            (at >= c.start && at < c.end()).then(|| json!({"clip": cid(c.id), "at": time_json(s, at)}))
        })
        .collect()
}
/// Text in pictures and things in them.
fn seen(app: &App, a: &Args, ids: &[Id], count: usize) -> Result<Out> {
    use rayon::prelude::*;
    let p = app.project();
    let words: Vec<String> = a.str("query").unwrap_or("").split_whitespace().map(pn_base::sys::folded).collect();
    ensure!(!words.is_empty() || a.get("ids").is_some(), "give query (words of a sign, or a thing), or ids for everything that is seen in them");
    let all: Vec<&Arc<MediaItem>> = if a.get("ids").is_some() {
        ids.iter().filter_map(|i| p.media.get(i)).collect()
    } else {
        let quiet = p.quiet_bins();
        p.media.values().filter(|m| m.info.has_video() && !quiet.contains(&m.bin)).collect()
    };
    let seq = if a.get("timeline").is_some() { Some(app.seq(a)?) } else { None };
    // (a word that is all of a text comes before one that is a part of it)
    let mut hits: Vec<(f32, &Arc<MediaItem>, pn_model::seen::What, &pn_model::seen::Sight)> = all
        .par_iter()
        .flat_map_iter(|m| {
            m.sights().filter_map(|(kind, s)| {
                let t = pn_engine::query::sight_text(kind, s);
                let whole = t.split(|c: char| !c.is_alphanumeric()).filter(|w| words.iter().any(|q| q == w)).count();
                words.iter().all(|w| t.contains(w.as_str())).then_some((whole.min(1) as f32 + s.sure, *m, kind, s))
            })
        })
        .collect();
    let found = hits.len();
    if words.is_empty() {
        hits.sort_by_key(|h| (h.1.id, h.3.from));
    } else {
        hits.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1.id, x.3.from).cmp(&(y.1.id, y.3.from))));
    }
    let list: Vec<Value> = hits
        .into_iter()
        .take(count)
        .map(|(_, m, kind, s)| {
            let [x, y, w, h] = s.at(s.from).map(|v| r3(v as f64));
            let mut o = json!({"media": mid(m.id), "name": m.name, "kind": kind, "text": s.text, "from": r3(s.from.secs()), "to": r3(s.to.secs()), "sure": r3(s.sure as f64)});
            if !s.everywhere() {
                o["bounds"] = json!({"x": x, "y": y, "w": w, "h": h})
            }
            if let Some(q) = &seq {
                o["on_timeline"] = json!(on_timeline(q, m.id, s.from))
            }
            o
        })
        .collect();
    let blind: Vec<String> = all.iter().filter(|m| !m.seen.iter().any(|s| s.is_of(m)) && !m.info.is_still()).map(|m| format!("{} {}", mid(m.id), m.name)).collect();
    let mut o = json!({"hits": list, "found": found, "searched": all.len() - blind.len()});
    if !blind.is_empty() {
        let n = blind.len();
        o["not_looked_at"] = json!(blind.into_iter().take(10).chain((n > 10).then(|| format!("{} more", n - 10))).collect::<Vec<_>>());
        o["hint"] = json!("media_analyze(op=ocr or objects, ids, write=true) looks at them");
    }
    Ok(o.into())
}
/// Words in transcripts: the hook for what another part of the program hears.
fn said(app: &App, a: &Args, ids: &[Id], count: usize) -> Result<Out> {
    let q = a.need("query")?.trim().to_lowercase();
    ensure!(!q.is_empty(), "query is empty");
    let p = app.project();
    let all: Vec<Id> = if a.get("ids").is_some() { ids.to_vec() } else { p.media.values().filter(|m| m.info.has_audio() && !p.quiet_bins().contains(&m.bin)).map(|m| m.id).collect() };
    let fuzzy = a.bool("fuzzy") == Some(true);
    let seq = if a.get("timeline").is_some() { Some(app.seq(a)?) } else { None };
    let (mut hits, mut without): (Vec<(f32, Value)>, usize) = (vec![], 0);
    for id in all {
        let lines = assemble::spoken(app, id);
        without += lines.is_empty() as usize;
        for l in lines {
            let t = l.text.to_lowercase();
            let n = q.chars().count();
            let score = if t.contains(&q) {
                1.0
            } else if fuzzy {
                // the most alike stretch of as many letters
                let v: Vec<char> = t.chars().collect();
                (0..v.len().saturating_sub(n.saturating_sub(1)).max(1)).map(|i| rough::likeness(&v[i..(i + n).min(v.len())].iter().collect::<String>(), &q)).fold(0.0, f32::max)
            } else {
                0.0
            };
            if score < if fuzzy { 0.7 } else { 1.0 } {
                continue;
            }
            let mut o = json!({"media": mid(id), "name": p.media[&id].name, "from": r3(l.start), "to": r3(l.end), "text": l.text, "speaker": l.speaker, "score": r3(score as f64)});
            if let Some(s) = &seq {
                o["on_timeline"] = json!(on_timeline(s, id, Time::from_secs(l.start)));
            }
            hits.push((score, o));
        }
    }
    hits.sort_by(|x, y| y.0.total_cmp(&x.0));
    Ok(json!({"hits": hits.into_iter().take(count).map(|h| h.1).collect::<Vec<_>>(), "without_transcript": without}).into())
}
