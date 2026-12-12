//! Captions: made from speech, edited, styled, paired in two languages, checked against rules. The plain operations (add, set, list, clear) are
//! in `params.rs`; reading and writing of files is `pn_interchange`.
use super::*;
use pn_interchange as ix;
use pn_model::edit as ed;
use pn_speech::captions::{self, Caption, Rules};
use pn_speech::rules::{self, Cap, Kind};
use pn_speech::timeline::{self, Said};
use pn_speech::{breaks, search};
use std::sync::Arc;

mod convert;
mod edit;
mod make;

const OPS: &[&str] = &[
    "add",
    "add_many",
    "set",
    "list",
    "import_srt",
    "export_srt",
    "style",
    "clear",
    "from_speech",
    "split",
    "merge",
    "shift",
    "snap",
    "words",
    "clip_style",
    "pair",
    "translate",
    "dub",
    "unpair",
    "link",
    "unlink",
    "convert",
    "check",
    "fix",
    "spell",
    "export",
    "language",
    "replace",
];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "subtitle", title: "Subtitles", zh: "字幕", core: false, ro: false, destr: true, idem: false, ops: OPS,
            desc: "Subtitles live on subtitle tracks (S1). op=add(text, at, dur) ; add_many(items:[{text, start, end}]) ; set(clips, text?, start?, end?) ; list(track?, query?) ; clear(track?) ; import_srt(path, offset?, encoding?) (any subtitle format; encoding is detected, the answer says which, how sure that is and what else it can be: give that as encoding when the text is wrong) ; export_srt(path) ; export(path, tracks?, merged?) in the format of the file name, merged=true writes two tracks of a pair as one, speakers=name says who speaks, as the format does (<v Anna> in vtt, Anna: in srt) ; style(preset? = plain|highlight|karaoke|field|pop|build|boxed, region? = bottom|bottom_left|bottom_right|top|top_left|top_right|middle inside of the safe area of the frame, values: title parameters applied to the whole track, e.g. line_balance auto|even|fill, max_width a share of the frame) ; clip_style(clips, values?, region?, reset?) for single subtitles, over the track's ; language(track, language). From speech: from_speech(language?, from?, to?, clips?, track?, rules?, values?, speakers=none|name|color, replace=true) makes captions of what the timeline says (needs transcripts: transcribe), broken into lines, long enough to be read, at home with the shots. Editing: split(clip, at? | index?) ; merge(clips) ; shift(clips | track, by, ripple?) ; snap(clips | track, to=edits|speech, within=0.3) ; replace(find, with, regex?, case?, whole?, clips? | track?) changes texts (with=$1 is a group of a regex; all subtitle tracks when none is named) ; spell(clips? | track?, language?, known?:[names]) words that are in no dictionary of the language, with what may be meant ; words(clips | track) gives each word its time, for values {word_anim: highlight|karaoke|field|pop|build, word_color}. Two languages: pair(track, with | texts:[..], language?) stacks them with linked times ; unpair(track) ; dub(track? (default the last that has subtitles: a translation), voice? (default the best of this Mac for their language), fastest? (100 to 200 %, default 140), duck? (dB that the other tracks go down while it speaks, 0 to 40, default 15)) says the subtitles of a track with a voice of this Mac, each when it is shown, as one recording on a new audio track; what does not fit is said faster, at most fastest, else it ends where the next begins ; translate(language, track? | clips?, glossary?:{term: translation}) lists what is to be translated, the same with texts:[..] (by you, in that order) writes the other track of a pair with the times of the first; a term of the glossary that is not translated as it says is refused; provider=apple translates them itself, on this Mac, where macOS has the languages installed (nothing is loaded or sent). Clips: link(clips | track) ties each to the clip that says it, else to the one under it: they move together, and one ends where most of it lies when that clip is divided ; unlink(clips | track) ; convert(clips | track, into=titles) makes titles of them above everything that look the same ; convert(clips, into=captions, track?) makes subtitles of titles. Rules: check(track?, rules?, profanity?:[..]) finds what is too fast, too long, too short, too close, over a shot change, outside of the safe area ; fix(track?, rules?, mask?, profanity?) puts right what can be: lines, times, what stands outside of the safe area; mask=true leaves the first letter of words that are not wanted. rules: {max_chars, max_lines, max_cps, min_dur, max_dur, min_gap, close_gap, pause, linger, snap, punctuation: keep|caption}; what is left out is usual for the language.",
            schema: || obj(with(json!({"text": st("Text."), "at": time_s(), "dur": dur_s("Length."), "items": objs("Subtitles {text,start,end}, times."), "clips": clips_s(), "clip": st("One subtitle."), "path": st("File."), "offset": num("Seconds added on import."), "encoding": st("Text encoding of the file (default: detected)."), "track": st("Subtitle track (default S1)."), "tracks": strs("Subtitle tracks."), "values": free("Style: title parameters."), "preset": st("Look of a whole track: plain, highlight, karaoke, field, pop, build, boxed, or one of one's own (own:3, of library). Those with words need word times (from_speech makes them)."), "region": en(&REGIONS, "Place inside of the safe area."), "reset": boolean("Back to the track's style first."), "timeline": tl_s(), "query": st("Only those that say this."), "language": st("Language: zh-Hans, en, …"), "from": time_s(), "to": time_s(), "start": time_s(), "end": time_s(), "rules": free("Caption rules."), "speakers": en(&["none", "name", "color"], "How speakers are shown (default none)."), "replace": boolean("Replace subtitles that are in the way (default true)."), "index": int("Character in front of which the text is divided."), "by": dur_s("How far; negative is earlier."), "ripple": boolean("Also everything behind it on the track."), "within": num("Seconds."), "with": st("pair: the other subtitle track. replace: the text in its place."), "texts": strs("The other language, one text per subtitle of the track."), "merged": boolean("Both languages in one file."), "into": en(&["titles", "captions"], "convert: what they become."), "overwrite": boolean("Replace an existing file."), "profanity": strs("Words of your own that are not wanted."), "find": st("Text to look for."), "regex": boolean("find is a regular expression."), "case": boolean("Upper and lower case differ (default false)."), "whole": boolean("Not inside of a longer word.")}), json!({"voice": st("dub: the voice (audio_process op=voices lists them)."), "fastest": num("dub: the fastest a voice is made, 100 to 200 %."), "duck": num("dub: dB that the other tracks go down while it speaks."), "glossary": free("translate: terms and their translations."), "provider": st("translate: caller (default): whoever calls translates; apple: macOS, on this Mac."), "mask": boolean("fix: * for the other letters of such words."), "known": strs("spell: names and words that are right.")}))), run }.into(),
    ]
}
/// What `check` finds in all subtitles of a timeline with the rules of their tracks: clip, from, to, rule, value, limit.
pub(super) fn faults(q: &Sequence) -> Vec<(Id, Time, Time, &'static str, f64, f64)> {
    make::faults(q)
}
/// The same of texts with their times, by the rules of a language: from, to, rule, value, limit.
pub(super) fn faults_of(cues: &[(Time, Time, String)], language: &str, rate: FrameRate) -> Vec<(Time, Time, &'static str, f64, f64)> {
    let caps: Vec<Cap> = cues.iter().enumerate().map(|(i, c)| Cap { id: i as Id, start: c.0, end: c.1, text: c.2.clone() }).collect();
    let all: String = cues.iter().take(40).map(|c| c.2.as_str()).collect();
    let of = |x: &str| captions::rules_for(language, if x.is_empty() { &all } else { x });
    rules::check(&caps, &[], rate, &of, &[]).iter().map(|f| (caps[f.at].start, caps[f.at].end, f.kind.id(), f.value, f.limit)).collect()
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "from_speech" => make::from_speech(app, a),
        "words" => make::words(app, a),
        "pair" | "unpair" => make::pair(app, a),
        "translate" => make::translate(app, c, a),
        "dub" => make::dub(app, c, a),
        "link" | "unlink" => convert::link(app, a),
        "convert" => convert::convert(app, a),
        "check" => make::check(app, a),
        "fix" => make::fix(app, a),
        "spell" => edit::spell(app, a),
        "split" | "merge" | "shift" | "snap" | "set" | "clip_style" | "style" | "language" => edit::run(app, a),
        "list" if a.get("query").is_some() => edit::find(app, a),
        "import_srt" => edit::import(app, a),
        "export" => edit::export(app, a),
        "replace" => titles::replace(app, a, true),
        _ => params::subtitle(app, c, a),
    }
}

/// Named places of subtitles.
const REGIONS: [&str; 7] = ["bottom", "bottom_left", "bottom_right", "top", "top_left", "top_right", "middle"];
/// Looks of a track. All of them keep the size and the place of the subtitles.
const LOOKS: [(&str, &str); 7] = [
    ("plain", r#"{"word_anim": "none", "weight": 500, "stroke_width": 2.5, "box": false, "shadow": true}"#),
    (
        "highlight",
        r##"{"word_anim": "highlight", "word_color": "#ffd133", "weight": 700, "stroke_width": 3, "box": false, "shadow": true}"##,
    ),
    ("karaoke", r##"{"word_anim": "karaoke", "word_color": "#53d8ff", "weight": 700, "stroke_width": 3, "box": false, "shadow": true}"##),
    ("field", r##"{"word_anim": "field", "word_color": "#2f6bff", "weight": 700, "stroke_width": 0, "box": false, "shadow": true}"##),
    ("pop", r##"{"word_anim": "pop", "word_color": "#ffe94a", "weight": 800, "stroke_width": 4, "box": false, "shadow": true}"##),
    ("build", r#"{"word_anim": "build", "weight": 700, "stroke_width": 3, "box": false, "shadow": true}"#),
    ("boxed", r#"{"word_anim": "none", "weight": 500, "stroke_width": 0, "box": true, "shadow": false}"#),
];

/// Looks of subtitle tracks (`preset` of op=style), in their order.
pub fn looks() -> impl Iterator<Item = &'static str> {
    LOOKS.iter().map(|l| l.0)
}
/// Where captions stand and what they say is not their look.
const PLACE: [&str; 6] = ["text", "position", "align", "valign", "max_width", "direction"];
/// What a look of one's own keeps of the style of a track: what is set on it, and everything that the looks set.
pub(crate) fn look_values(style: &ParamSet) -> serde_json::Map<String, Value> {
    let s = schemas::title();
    let mut v: serde_json::Map<String, Value> = style.to_view(s, None).as_object().cloned().unwrap_or_default();
    v.retain(|k, x| !PLACE.contains(&k.as_str()) && x.get("keys").is_none() && x.get("axes").is_none() && !x.is_null());
    for (_, look) in LOOKS {
        let x: Value = serde_json::from_str(look).unwrap_or_default();
        for k in x.as_object().into_iter().flatten().map(|x| x.0) {
            if let Some(d) = s.def(k).filter(|_| !v.contains_key(k)) {
                v.insert(k.clone(), pn_model::params::value_json(d, &d.def));
            }
        }
    }
    v
}
/// The values of a look that Pounce has.
pub(crate) fn look_map(id: &str) -> Result<serde_json::Map<String, Value>> {
    let l = LOOKS.iter().find(|l| l.0 == id).with_context(|| format!("there is no look of captions '{id}'"))?;
    Ok(serde_json::from_str(l.1)?)
}
/// A look of one's own (`values` of a preset of the library) over the style of a track: exactly it, but for the place and, where it has none, the size.
pub(crate) fn wear(s: &mut ParamSet, look: &serde_json::Map<String, Value>) -> Result<()> {
    let stays = |id: &str| PLACE.contains(&id) || id == "size" && !look.contains_key("size");
    let worn: Vec<String> = s.iter().map(|v| v.id.to_string()).filter(|id| !stays(id)).collect();
    worn.iter().for_each(|id| s.reset(id));
    put_all(s, &Value::Object(look.clone()))
}
/// Look of one's own that a track has: its key.
pub fn own_look_of(style: &ParamSet) -> Option<String> {
    let shelf = pn_engine::library::shelf();
    shelf.own.iter().filter(|o| o.kind == "caption").find(|o| { let mut x = style.clone(); wear(&mut x, &o.values).is_ok() && x == *style }).map(|o| o.key())
}
/// Looks of one's own: key and name, in their order.
pub fn own_looks() -> Vec<(String, String)> {
    let shelf = pn_engine::library::shelf();
    let mut v: Vec<(u32, String, String)> = shelf.own.iter().filter(|o| o.kind == "caption" && !shelf.hidden(&o.key())).map(|o| (shelf.place(&o.key()), o.key(), o.name.clone())).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| (x.1, x.2)).collect()
}
/// The look that a track has: the one that would change nothing.
pub fn look_of(style: &ParamSet) -> Option<&'static str> {
    let same = |look: &str| {
        let mut x = style.clone();
        serde_json::from_str(look).is_ok_and(|v| put_all(&mut x, &v).is_ok()) && x == *style
    };
    LOOKS.iter().find(|l| same(l.1)).map(|l| l.0)
}

/// A pair of languages whose look was changed stands on each other again.
pub(crate) fn restack(p: &mut Project, seq: Id, changed: &[Id]) -> Result<()> {
    make::restack(p, seq, changed)
}

// ------------------------------------------------------------------ shared
/// Subtitle tracks that are meant: `track`, else all of them.
fn tracks(a: &Args, seq: &Sequence) -> Result<Vec<TrackRef>> {
    let named = a.track("track", seq)?;
    let v: Vec<TrackRef> = seq.subs.iter().filter(|t| named.is_none_or(|x| x == t.id)).cloned().collect();
    let all = || seq.subs.iter().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", ");
    ensure!(!v.is_empty(), "{}", named.map_or("there is no subtitle track".into(), |t| format!("track: {} is not a subtitle track. Subtitle tracks: {}", seq.track_label(t), all())));
    Ok(v)
}
/// The tracks, where one is meant that may have to be named: of several none is taken for all of them.
fn named_tracks(a: &Args, seq: &Sequence) -> Result<Vec<TrackRef>> {
    if pn_model::actor() != "person" && a.get("track").is_none() && seq.subs.len() > 1 {
        let all: Vec<String> = seq.subs.iter().map(|t| format!("{} ({}{} subtitles)", seq.track_label(t.id), if t.language.is_empty() { String::new() } else { format!("{}, ", t.language) }, t.clips.len())).collect();
        bail!("there are several subtitle tracks: give track. {}", all.join(", "))
    }
    tracks(a, seq)
}
/// The tracks whose look is meant: of several the only one that has any subtitles.
fn styled_tracks(a: &Args, seq: &Sequence) -> Result<Vec<TrackRef>> {
    let mut with = seq.subs.iter().filter(|t| !t.clips.is_empty());
    match (with.next(), with.next()) {
        (Some(one), None) if pn_model::actor() != "person" && a.get("track").is_none() => Ok(vec![one.clone()]),
        _ => named_tracks(a, seq),
    }
}
/// What changes subtitles says which; all of a timeline are meant only where they are of one track.
fn needs_names(a: &Args, seq: &Sequence) -> Result<()> {
    let named = ["clips", "clip", "track"].iter().any(|k| a.get(k).is_some());
    let all = || seq.subs.iter().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", ");
    ensure!(pn_model::actor() == "person" || named || seq.subs.len() < 2, "clips or track: which subtitles are meant? There are {}", all());
    Ok(())
}
/// Subtitles that are meant: `clips`, else those of the track.
/// What is the same caption in other languages on other tracks: it is linked to it, and where a clip links more than them, shown at the same time.
fn twins(seq: &Sequence, track: Id, c: &Clip) -> Vec<(Id, Id)> {
    if c.link == 0 {
        return vec![];
    }
    let many = seq.links_clips(c.link);
    let together = |k: &Clip| !many || (k.end().min(c.end()) - k.start.max(c.start)) * 2 > k.dur.min(c.dur);
    let on = |t: &TrackRef| t.clips.iter().filter(|k| k.link == c.link && together(k)).max_by_key(|k| k.end().min(c.end()) - k.start.max(c.start)).map(|k| (t.id, k.id));
    seq.subs.iter().filter(|t| t.id != track).filter_map(on).collect()
}
fn captions_of(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<(Id, Id)>> {
    let of = |c: Id| seq.subs.iter().find(|t| t.clips.iter().any(|x| x.id == c)).map(|t| t.id);
    if a.get("clips").is_some() || a.get("clip").is_some() {
        let mut ids = a.clips("clips", app, seq)?;
        ids.extend(a.clips("clip", app, seq)?);
        let v: Vec<(Id, Id)> = ids.iter().filter_map(|c| Some((of(*c)?, *c))).collect();
        ensure!(!v.is_empty(), "clips: none of them is a subtitle");
        let left: Vec<String> = ids.iter().filter(|c| of(**c).is_none()).map(|c| cid(*c)).collect();
        if !left.is_empty() && pn_model::actor() != "person" {
            value::warn(format!("{} {} no subtitle and left out", left.join(", "), if left.len() == 1 { "is" } else { "are" }))
        }
        return Ok(v);
    }
    Ok(tracks(a, seq)?.iter().flat_map(|t| t.clips.iter().map(|c| (t.id, c.id))).collect())
}
fn text_of(c: &Clip) -> &str {
    c.gen_params.text("text")
}
fn set_text(c: &mut Clip, text: &str) {
    pn_model::rich::set_text(c, text);
    c.name = text.lines().next().unwrap_or("").chars().take(40).collect()
}
/// Shot changes: where clips of visible picture tracks begin and end.
fn cuts(seq: &Sequence) -> Vec<Time> {
    let mut v: Vec<Time> = seq
        .video
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
        .filter(|c| c.enabled && !matches!(c.kind, ClipKind::Title | ClipKind::Adjustment))
        .flat_map(|c| [c.start, c.end()])
        .collect();
    v.sort_unstable();
    v.dedup();
    v.retain(|t| t.0 > 0);
    v
}
/// Rules for a language with what the caller wants otherwise.
fn rules_of(a: &Args, language: &str, text: &str) -> Result<Rules> {
    let d = captions::rules_for(language, text);
    let Some(v) = a.get("rules") else { return Ok(d) };
    let mut base = serde_json::to_value(&d)?;
    for (k, v) in v.as_object().context("rules: an object, e.g. {\"max_chars\": 16}")? {
        ensure!(
            base.get(k).is_some(),
            "rules: there is no rule '{k}'. Rules: {}",
            base.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default()
        );
        base[k] = v.clone()
    }
    let r: Rules = serde_json::from_value(base).context("rules")?;
    r.check().context("rules")?;
    Ok(r)
}
/// The rules for a text on a track: those of its language, unless it is plainly written in another script.
fn rules_for<'a>(a: &'a Args, t: &Track) -> Result<impl Fn(&str) -> Rules + 'a> {
    let l = language_of(t);
    let own = rules_of(a, &l, "")?;
    let other = rules_of(a, if own.wide { "en" } else { "zh" }, "")?;
    Ok(move |x: &str| if x.is_empty() || pn_speech::language::looks_wide(x) == own.wide { own.clone() } else { other.clone() })
}
/// What `burn_track` of a render takes: all that show, or a subtitle track however it is named, as it is kept: "", "track:12".
pub fn burn_track(q: &Sequence, v: &Value) -> Result<String> {
    let names = || q.subs.iter().map(|t| q.track_label(t.id)).collect::<Vec<_>>().join(", ");
    let none = || if q.subs.is_empty() { anyhow!("burn_track: '{}' has no subtitle track", q.name) } else { anyhow!("burn_track: {v} is not a subtitle track of '{}'; use all (those that show), {}", q.name, names()) };
    let t = v.as_str().with_context(none)?.trim();
    if t.is_empty() || t == "all" {
        return Ok(String::new());
    }
    crate::track_of(v, q).ok().filter(|id| q.subs.iter().any(|t| t.id == *id)).map(|id| format!("track:{id}")).with_context(none)
}
/// As it is told.
pub fn burnt(q: &Sequence, v: &str) -> String {
    match pn_engine::subtitles::burnt(q, v) {
        Ok(None) => "all".into(),
        Ok(Some(t)) => q.track_label(t),
        Err(_) => format!("{v} (gone)"),
    }
}
/// What a track is written in: what it says, else what its text looks like.
fn language_of(t: &Track) -> String {
    if !t.language.is_empty() {
        return t.language.clone();
    }
    let text: String = t.clips.iter().take(40).map(|c| text_of(c)).collect();
    if pn_speech::language::looks_wide(&text) { "zh".into() } else { String::new() }
}
/// Sets a title parameter so that it counts: a value that is the schema's default over a style that differs is written down too.
fn put(ps: &mut ParamSet, id: &str, v: &Value) -> Result<()> {
    let s = schemas::title();
    value::set(ps, s, id, v, None, None)?;
    // (null: what lies under it)
    if v.is_null() {
        return Ok(());
    }
    if ps.is_default(id)
        && let Some(d) = s.def(id).filter(|_| id != "text")
    {
        let n = d.ty.comps();
        let x = if n == 1 { json!(d.def[0]) } else { json!(d.def[..n]) };
        if let Ok(one) = serde_json::from_value::<ParamSet>(json!({ id: x })) {
            ps.merge(&one)
        }
    }
    Ok(())
}
fn put_all(ps: &mut ParamSet, v: &Value) -> Result<()> {
    for (k, v) in v.as_object().context("values: an object of title parameters, e.g. {\"size\": 46}")? {
        put(ps, k, v)?
    }
    Ok(())
}
/// A caption as a clip.
fn clip_of(p: &mut Project, c: &Caption) -> Clip {
    let words = c.words.iter().map(|w| CaptionWord { t: w.t - c.start, ..w.clone() }).collect();
    let mut k = Clip { id: p.new_id(), kind: ClipKind::Title, start: c.start, dur: c.end - c.start, words, ..Default::default() };
    set_text(&mut k, &c.text);
    k
}
/// Puts the clips of a track in order; they must not overlap.
fn settle(t: &mut Track, seq: &Sequence) -> Result<()> {
    t.clips.sort_by_key(|c| c.start);
    if let Some(w) = t.clips.windows(2).find(|w| w[0].end() > w[1].start) {
        bail!("'{}' at {} would lie over '{}' at {}", w[0].name, tc(seq, w[0].start), w[1].name, tc(seq, w[1].start))
    }
    ensure!(t.clips.iter().all(|c| c.start.0 >= 0), "that would begin before the timeline");
    Ok(())
}
fn named(seq: &Sequence, v: &[Id]) -> Value {
    json!(
        v.iter()
            .take(200)
            .filter_map(|id| seq.clip(*id))
            .map(|c| json!({"clip": cid(c.id), "start": time_json(seq, c.start), "end": time_json(seq, c.end()), "text": text_of(c)}))
            .collect::<Vec<_>>()
    )
}
