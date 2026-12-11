//! What titles can do beside being placed: characters that look different, readings, animations, finding and replacing, checks, watermarks. Placing
//! and setting are in `params.rs`.
use super::*;
use crate::pattern::Pattern;
use pn_model::edit as ed;
use pn_model::rich::{self, TextRun};
use pn_render::titles;

/// Ops of the title tool that are here.
pub(super) const OPS: [&str; 9] = ["get", "style", "ruby", "replace", "check", "fit", "animations", "watermark", "burnin"];
pub(super) const DESC: &str = "op=add(text, preset?, type=text3d? letters as bodies in space, at?, dur?, track?, values?, runs?) places a title on the first free video track above (or on track); add(template, fields?, actions?, at?, dur?, track?) places a graphic of an OGraf template (HTML), whose fields are parameters of the clip (param_set target=generator:N) ; set(clips, fields?, actions?) of such graphics ; set(clips, text?, preset? the whole look of a preset with the words it has, values?, runs?) ; get(clips) text, characters that look different, lines as they break, place and warnings ; presets(category?) lists presets and parameters ; fonts(query?, cjk?) installed families with weights and axes ; animations names for anim_in/anim_out and anim_hold. values use title parameters: font, weight 100..900, size in points of a frame whose shorter side is 1080, color \"#ff9d33\", position [0..1 of the frame], max_width (share of the frame), frame_height (share of the frame; with max_width a box that the text is aligned in, position its middle; frame_fit=shrink makes what does not fit smaller), tracking (1/1000 em), direction horizontal|vertical, line_breaking, fill solid|linear|radial with color, color2, fill_angle, fill_stops \"#ffe9a8 0, #8a5a12 1\", fill_scope, stroke_width .. stroke3_width (pt), shadow, inner, glow, bevel, box with box_scope title|line, anim_in/anim_out with anim_unit, anim_order, anim_ease, anim_spread, anim_amount, anim_hold with hold_period (s), unit_offset/unit_scale/unit_rotation/unit_opacity/unit_delay (keyframable, letter by letter), write_on, roll, roll_hold [s at the start, s at the end], roll_snap. A title at the bottom that is where its preset put it keeps inside the safe area of the frame and clear of subtitles (it moves up); a position you set is kept. Parts of a text: style(clips, where, values {font, weight, italic, size (factor), color, stroke_color, highlight, tracking, baseline (em), features, underline, strike, emphasis (dots), combine (side by side in vertical text), ruby, image (path of a picture that stands for the characters)}; null takes a value away, reset=true all of them), where is one of find (each place it stands, or nth=2), chars [from, to] counted from 0, line or word counted from 1; nothing = the whole text ; ruby(clips, kind=pinyin|pinyin_plain|furigana|none, find?) writes readings over the characters: proofread them. Text changes keep the looks of the characters that stay. replace(find, with, regex?, case?, whole?, clips? | track?) in titles and subtitles; with=$1 is a group of a regex. check(clips?) finds what is outside of the frame or the safe area, too fast to read, in a missing font or one that may not be used in the project, without a glyph, rolling too fast. fit(clips, lines?, width? share of the frame) sets the largest size that fits. behind(text, clip?, at?, dur?, values?) puts large words behind whoever or whatever is in a clip: a copy of the clip over them shows the subject alone ; introduce(text, at?, clip?, dur?, sound?) stops the picture for dur (default 2.5 s) and introduces who is in it: all else loses its colour, the picture comes slowly closer, and text (a second line is smaller) stands beside them. watermark(text | media, position?, size? (a picture: % of the frame's width, a text: 5 pt each), opacity? %, margin? % of the shorter side, from?, to?, remove?) puts a bug over a range on a track of its own (the render setting without_watermark leaves it out); it is told apart from a render's own watermark. burnin(values? {top_left, top, top_right, bottom_left, bottom, bottom_right: texts with words in braces ({timecode} {frame} {clip} {date} ...), size, watermark, watermark_position, watermark_size, watermark_opacity; null takes one away}, preset? (a render preset that has some), reset?, clips?) is what the project, or a clip, writes over its pictures in renders with burn_project; without anything it is told. Templates: template_save(clip, name | path, intro?, outro?) keeps a title or a composition as a file: published parameters, loaders to fill, beginning and end that stay as they are when it is made longer ; saving over one makes its next version, the library keeps those before ; template_apply(name | path, version?, at?, dur?, track?, values?, media? {loader: media:7}) ; template_list with their versions and the clips that were made of them ; template_update(clips?, version?) brings what was made of a template to its newest version (or another one), with its values and media ; template_import(path, name?) puts a template that somebody sent into the library. ; from_csv(path, mapping: {field: column, or a text with words: \"{Name}, {Role}\"; at, dur and name are the place, the length and the name of the clip}, preset? or template?, values?, at?, dur?, gap?, track?, rows? [numbers from 1], key? a column that names the rows, encoding? of a table whose guess is wrong) a title for every row of a table (CSV, TSV), one after the other or where its column at says, each where there is room (a track that is named and has not room for all of them is refused) ; from_clips(clips, mapping with words of the footage: {scene} {take} {camera} {clip} ..., preset? or template?, dur?) a title over each of these clips ; data(clips? | path, encoding?) what titles are filled with, or what a table has ; data_update(clips?, path? where the table lies now, encoding?) fills them again ; data_release(clips?) lets them be as they are ; slots(clips) texts and colours of an animation (a Lottie file that was imported: .json, .lottie) ; override(clips, values: {its id or name: text or colour, null}) others in their place, for these clips ; font_set(fonts, favourite? | allowed? true or false) fonts that this person likes, fonts that may be used in the project (others are told by check and by qc op=spelling; none = all) ; words(words?, remove?) words that are right in this project though no dictionary has them";
pub(super) fn schema() -> Value {
    obj(with(json!({"sound": boolean("introduce: with the sound of a shutter (default true)."), "fonts": strs("font_set: names of families."), "favourite": boolean("font_set."), "allowed": boolean("font_set."), "words": strs("words."), "mapping": free("from_csv, from_clips: field -> column, or text with words in braces."), "template": st("from_csv, from_clips: template of the library, in place of preset. add: an OGraf template of HTML (its folder or .ograf.json)."), "fields": free("add, set: fields of an OGraf graphic, {name: value}; colours as #rrggbb."), "actions": objs("add, set: what an OGraf graphic does when, [{at: seconds from its start, type: play|stop|update|custom, id? of a custom action, payload?, data? of update, step? of play, skip?}]; without: in at the start, out at the end."), "gap": dur_s("from_csv: between two titles."), "rows": json!({"type": "array", "items": {"type": "integer"}, "description": "from_csv: only these rows, counted from 1."}), "key": st("from_csv: column that names the rows: by it a row is found again."), "encoding": en(super::title_data::ENCODINGS, "from_csv, data, data_update: text encoding of the table (auto: it is found, and said); the title keeps it.")}), json!({
        "text": st("Text, \\n for lines."), "preset": st("Preset id."), "type": en(&["text", "text3d"], "add: text3d makes bodies of the letters (parameters d3...)."), "at": time_s(), "dur": dur_s("Length (default 5 s)."), "track": st("Video track."),
        "clips": clips_s(), "values": free("Title parameters; op=style: the look of the characters."), "runs": objs("Characters that look different: {from, to, font?, weight?, italic?, size? a factor, color? [r,g,b,a], image? path of a picture in their place, ...}, positions counted from 0. Replaces all of them."),
        "find": st("Text to look for."), "with": st("Text in its place."), "regex": boolean("find is a regular expression."), "case": boolean("Upper and lower case differ (default false)."), "whole": boolean("Not inside of a longer word."),
        "nth": int("Only this one of the places, counted from 1."), "chars": nums("[from, to] characters, counted from 0."), "line": int("Line of the text, counted from 1."), "word": int("Word of the text, counted from 1."), "reset": boolean("Back to the look of the title first."),
        "kind": en(&["pinyin", "pinyin_plain", "furigana", "none"], "Readings."), "category": st("Presets: title, lower, caption, social, credits, chapter, info."), "query": st("Part of a font name."), "cjk": boolean("Only fonts with Chinese, Japanese or Korean."),
        "lines": int("fit: most lines (default: as many as the text has)."), "width": num("fit: share of the frame's width (default max_width)."),
        "media": json!({"type": ["string", "object"], "description": "watermark: picture in the media pool (media:7). template_apply: loader (node id or name) -> media."}), "clip": st("template_save, introduce, behind: clip."), "name": st("Template."), "version": int("Version of the template, counted from 1 (default: the newest)."), "path": st("Template file."), "overwrite": boolean("Replace an existing template."), "intro": dur_s("Beginning that is not stretched."), "outro": dur_s("End that is not stretched."), "position": en(&pn_engine::burnin::PLACES.iter().map(|s| &**s).collect::<Vec<_>>(), "watermark: where (default bottom_right)."), "size": num("watermark: width of a picture in % of the frame's, of a text 5 pt each (default 12)."), "opacity": num("watermark: % (default 60)."), "margin": num("watermark: distance from the edges, % of the shorter side (default 4)."), "from": time_s(), "to": time_s(), "remove": boolean("watermark: take away what op=watermark made."),
        "timeline": tl_s()
    })))
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    match a.op() {
        "get" => get(app, a),
        "style" => style(app, a),
        "ruby" => ruby(app, a),
        "replace" => replace(app, a, false),
        "check" => check(app, a),
        "fit" => fit(app, a),
        "animations" => Ok(animations().into()),
        "watermark" => watermark(app, a),
        "burnin" => super::burnins::burnin(app, a),
        o => bail!("unknown op '{o}'"),
    }
}

// ------------------------------------------------------------------ what a title is
/// Text of a title after a change; its looks follow.
pub(super) fn set_text(c: &mut Clip, text: &str) {
    rich::set_text(c, text);
    c.name = text.lines().next().unwrap_or("").chars().take(40).collect()
}
/// Runs as a command gives them.
pub(crate) fn runs(v: &Value) -> Result<Vec<TextRun>> {
    const KNOWN: [&str; 18] = [
        "from",
        "to",
        "font",
        "weight",
        "italic",
        "size",
        "color",
        "stroke_color",
        "highlight",
        "tracking",
        "baseline",
        "features",
        "underline",
        "strike",
        "emphasis",
        "combine",
        "ruby",
        "image",
    ];
    let mut out = vec![];
    for (i, r) in v.as_array().context("runs: a list of {from, to, font?, weight?, italic?, size?, color?, ...}")?.iter().enumerate() {
        let mut r = r.as_object().with_context(|| format!("runs[{i}]: an object {{from, to, ...}}"))?.clone();
        for k in r.keys() {
            ensure!(KNOWN.contains(&k.as_str()), "runs[{i}]: there is no '{k}'; a run has {}", KNOWN.join(", "));
        }
        for k in ["color", "stroke_color", "highlight"] {
            if let Some(Value::String(s)) = r.get(k) {
                let c = colour(k, &json!(s))?;
                r.insert(k.into(), json!(c));
            }
        }
        if let Some(p) = r.get("image").and_then(Value::as_str).filter(|p| !p.is_empty()) {
            let path = picture(p).map_err(|e| anyhow!("runs[{i}]: {e:#}"))?;
            r.insert("image".into(), json!(path));
        }
        let run: TextRun = serde_json::from_value(Value::Object(r)).map_err(|e| anyhow!("runs[{i}]: {e}"))?;
        if let Some(p) = run.problem() {
            bail!("runs[{i}]: {p}")
        }
        out.push(run)
    }
    if let Some(p) = rich::problem(&out) {
        bail!("{p}")
    }
    Ok(out)
}
/// The file of a picture between letters, by its full path.
fn picture(p: &str) -> Result<String> {
    let path = abs_path(p).to_string_lossy().into_owned();
    ensure!(titles::picture_aspect(&path).is_some(), "image: no picture can be read from {path}");
    Ok(path)
}
fn colour(k: &str, v: &Value) -> Result<[f32; 4]> {
    let d = schemas::title().def("color").context("color")?;
    pn_model::params::parse_value(d, v).map_err(|e| anyhow!("{k}: {}", e.to_string().trim_start_matches("color: ")))
}
/// Values of titles that are written in words: features, axes, stops.
pub(super) fn check_words(values: &serde_json::Map<String, Value>) -> Result<()> {
    for (k, v) in values {
        let Some(s) = v.as_str() else { continue };
        let wrong = match k.as_str() {
            "features" => rich::feature_problem(s),
            "axes" => rich::axes_problem(s),
            "fill_stops" => rich::stops(s).err(),
            _ => None,
        };
        if let Some(w) = wrong {
            bail!("{k}: {w}")
        }
    }
    Ok(())
}
fn round(v: f32, n: i32) -> f64 {
    let k = 10f64.powi(n);
    (v as f64 * k).round() / k
}
/// Frame the timeline has, not larger than needed to measure.
fn frame(seq: &Sequence) -> (u32, u32) {
    (seq.width.max(16), seq.height.max(16))
}
/// Something about a title that its maker should know. `kind` is stable, `text` is for reading.
pub(crate) struct Note {
    pub kind: &'static str,
    pub text: String,
}
/// Where a box of the title's own picture lies in the frame at `t`: the clip is moved, sized and turned as any clip.
fn placed(seq: &Sequence, c: &Clip, t: Time, r: Rect) -> Rect {
    use pn_vision::geom;
    let (w, h) = frame(seq);
    let g = pn_render::geometry(c, c.local_time(t), w as f64, h as f64, seq, w, h);
    let m = geom::inverse(&g.inv.mul(&geom::scaling(w as f64, h as f64)));
    let q = [(r.x, r.y), (r.r(), r.y), (r.r(), r.b()), (r.x, r.b())].map(|p| geom::apply(&m, [p.0 as f64 / w as f64, p.1 as f64 / h as f64]));
    let b = geom::bounds(&q);
    rect((b[0] * w as f64) as f32, (b[1] * h as f64) as f32, ((b[2] - b[0]) * w as f64) as f32, ((b[3] - b[1]) * h as f64) as f32)
}
/// What is worth knowing about a title as it stands, in its middle.
pub(crate) fn notes(seq: &Sequence, c: &Clip) -> Vec<Note> {
    notes_at(seq, c, c.start + c.dur / 2)
}
/// The same in one moment.
fn notes_at(seq: &Sequence, c: &Clip, t: Time) -> Vec<Note> {
    let mut out = vec![];
    let mut note = |kind, text: String| out.push(Note { kind, text });
    let (w, h) = frame(seq);
    let (fw, fh) = (w as f32, h as f32);
    let p = titles::params(seq, c);
    if p.text("text").trim().is_empty() {
        note("empty", "there is no text: nothing is drawn".into());
        return out;
    }
    let b = titles::measure(seq, c, t, w, h);
    if b.missing_font {
        let want = p.text("font");
        let all = titles::fonts();
        let like = nearest(want, all.iter().map(|f| f.name.as_str()));
        note("missing_font", format!("the font '{want}' is not installed, the system font stands in; similar: {}", like.join(", ")));
    }
    for f in &b.fallback {
        match &f.font {
            Some(font) => note("fallback", format!("'{}' has no {}: {font} stands in", p.text("font"), f.text)),
            None => note("missing_glyph", format!("no installed font has {}", f.text)),
        }
    }
    let sc = schemas::title();
    let path = p.i(sc, schemas::tt::PATH, Time::ZERO);
    if path == 2 && titles::path_points(&p.text("path_points")).is_none() {
        note("path_points", "path=points needs two points or more: \"0.1,0.5 0.5,0.3 0.9,0.5\", or with handles \"x,y,in x,in y,out x,out y\"; until then the text is straight".into())
    } else if path > 0 {
        let without: Vec<&str> = [(schemas::tt::BOX, "its box"), (schemas::tt::LINE, "its accent line")].iter().filter(|x| p.b(sc, x.0, Time::ZERO)).map(|x| x.1).collect();
        if !without.is_empty() {
            note("path", format!("letters on a path stand without {}", without.join(" and ")))
        }
        if p.i(sc, schemas::tt::DIRECTION, Time::ZERO) == 1 {
            note("path", "a vertical text does not follow a path".into())
        }
    }
    let roll = p.i(schemas::title(), schemas::tt::ROLL, Time::ZERO);
    if roll == 0 {
        let o = placed(seq, c, t, b.outer);
        let far = [-o.x, -o.y, o.r() - fw, o.b() - fh];
        for (i, side) in ["left", "top", "right", "bottom"].iter().enumerate() {
            if far[i] > 1.0 && path == 0 {
                let of = if i % 2 == 0 { fw } else { fh };
                note("outside_frame", format!("reaches {:.1} % of the frame beyond its {side} edge", far[i] / of * 100.0))
            }
        }
        let s = titles::title_safe(fw / fh);
        let t = placed(seq, c, t, b.text);
        let out = (s[0] - t.x / fw).max(s[1] - t.y / fh).max(t.r() / fw - s[2]).max(t.b() / fh - s[3]);
        if path == 0 && out > 0.002 && far.iter().all(|f| *f <= 1.0) && !matches!(c.generator.as_str(), WATERMARK) {
            note(
                "outside_safe_area",
                format!(
                    "reaches {:.1} % beyond the safe area ({:.0} to {:.0} % of the width, {:.0} to {:.0} % of the height)",
                    out * 100.0,
                    s[0] * 100.0,
                    s[2] * 100.0,
                    s[1] * 100.0,
                    s[3] * 100.0
                ),
            )
        }
        if let Some(f) = b.frame.filter(|f| b.text.w > f.w + 1.0 || b.text.h > f.h + 1.0) {
            let (over, of) = if b.text.h - f.h > b.text.w - f.w { (b.text.h / f.h, "high") } else { (b.text.w / f.w, "wide") };
            note("beyond_frame", format!("the text is {:.0} % as {of} as its frame: frame_fit=shrink makes it fit", over * 100.0))
        }
        let wide = p.text("text").chars().filter(|c| (*c as u32) >= 0x2E80).count();
        let letters = p.text("text").chars().filter(|c| c.is_alphanumeric()).count();
        let need = wide as f64 / 12.0 + (letters - wide.min(letters)) as f64 / 25.0;
        if c.dur.secs() + 1e-6 < need && subtitles_do_not_say(seq, c) {
            note("too_fast", format!("{letters} characters in {:.1} s cannot be read; {need:.1} s is the least", c.dur.secs()))
        }
        let sc = schemas::title();
        let of = |a: usize, d: usize| if p.i(sc, a, Time::ZERO) == 0 { 0.0 } else { p.f(sc, d, Time::ZERO) as f64 };
        let (i, o) = (of(schemas::tt::ANIM_IN, schemas::tt::ANIM_IN_DUR), of(schemas::tt::ANIM_OUT, schemas::tt::ANIM_OUT_DUR));
        if i + o > c.dur.secs() + 1e-6 {
            note(
                "animation_too_long",
                format!("the animations take {:.1} s, the clip {:.1} s: they are shortened together", i + o, c.dur.secs()),
            )
        }
    } else if let Some(r) = titles::roll_speed(&p, c.dur, seq.rate.frame_dur(), w, h) {
        let snapped = p.b(schemas::title(), schemas::tt::ROLL_SNAP, Time::ZERO);
        let fps = 1.0 / seq.rate.frame_dur().secs();
        if r.seconds_on_screen < 5.0 {
            let dur = c.dur.secs() * 5.0 / r.seconds_on_screen as f64;
            note(
                "roll_too_fast",
                format!(
                    "a line is on the screen for {:.1} s ({:.1} pixels per frame): hard to read; a length of {dur:.1} s gives 5 s",
                    r.seconds_on_screen, r.pixels_per_frame
                ),
            )
        }
        if !snapped && fps < 50.0 && (r.pixels_per_frame - r.pixels_per_frame.round()).abs() > 0.02 {
            note(
                "roll_uneven",
                format!("{:.2} pixels per frame: roll_snap=true makes whole pixels, which look steadier", r.pixels_per_frame),
            )
        }
    }
    out
}
fn subtitles_do_not_say(seq: &Sequence, c: &Clip) -> bool {
    !seq.subs.iter().any(|t| t.clips.iter().any(|x| x.id == c.id))
}
/// Notes of titles that a command has just made or changed, as warnings.
pub(super) fn warn(seq: &Sequence, ids: &[Id]) {
    for c in ids.iter().filter_map(|i| seq.clip(*i)).filter(|c| c.kind == ClipKind::Title).take(20) {
        for n in notes(seq, c).into_iter().filter(|n| n.kind != "fallback" && n.kind != "roll_uneven") {
            value::warn(format!("clip:{}: {}", c.id, n.text))
        }
    }
}
fn titles_of(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    let v: Vec<Id> = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, seq)?,
        None => seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Title).map(|c| c.id).collect(),
    };
    for id in &v {
        let c = seq.clip(*id).with_context(|| format!("no clip:{id}"))?;
        ensure!(c.kind == ClipKind::Title, "clip:{id} is not a title");
    }
    Ok(v)
}
fn get(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (w, h) = frame(&seq);
    let ids = titles_of(app, a, &seq)?;
    let list: Vec<Value> = ids
        .iter()
        .take(100)
        .filter_map(|id| seq.clip(*id))
        .map(|c| {
            let b = titles::measure(&seq, c, c.start + c.dur / 2, w, h);
            let text = c.gen_params.text("text");
            let at = |r: Rect| json!([round(r.x / w as f32, 4), round(r.y / h as f32, 4), round(r.w / w as f32, 4), round(r.h / h as f32, 4)]);
            let mut o = json!({
                "clip": cid(c.id), "text": text, "characters": text.chars().count(), "start": time_json(&seq, c.start), "duration_s": c.dur.secs(),
                "lines": b.lines.iter().map(|l| text.get(l.start..l.end).unwrap_or("")).collect::<Vec<_>>(),
                "box": at(b.text), "box_unit": "x, y, width, height as shares of the frame",
                "values": c.gen_params.to_view(schemas::title(), None),
            });
            if !c.runs.is_empty() {
                o["runs"] = json!(c.runs)
            }
            if let Some(r) = titles::roll_speed(&titles::params(&seq, c), c.dur, seq.rate.frame_dur(), w, h) {
                o["roll"] = json!({"pixels_per_frame": round(r.pixels_per_frame, 3), "seconds_on_screen": round(r.seconds_on_screen, 2), "pixels": round(r.way, 0)})
            }
            let n = notes(&seq, c);
            if !n.is_empty() {
                o["notes"] = json!(n.iter().map(|n| json!({"kind": n.kind, "text": n.text})).collect::<Vec<_>>())
            }
            o
        })
        .collect();
    Ok(json!({"titles": list, "count": ids.len()}).into())
}
fn check(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = titles_of(app, a, &seq)?;
    let p = app.project();
    let app_fonts = &p.writing;
    let (mut found, mut moments) = (vec![], 0);
    for c in ids.iter().filter_map(|i| seq.clip(*i)) {
        // one that moves by keys is looked at in every frame: where it begins and ends is not where it is in its middle
        let moves = schemas::title().defs.iter().any(|d| c.gen_params.animated(d.id)) || schemas::clip_video().defs.iter().any(|d| c.video.animated(d.id));
        let n = if moves { seq.rate.to_frame_round(c.dur).max(1) } else { 1 };
        moments += n;
        // of every kind the first, in how many frames, and the last of them (a frame counts once, also when two edges are passed in it)
        let mut kinds: Vec<(&'static str, String, Time, i64, i64)> = vec![];
        for f in 0..n {
            let t = if moves { c.start + seq.rate.from_frame(f) } else { c.start + c.dur / 2 };
            for x in notes_at(&seq, c, t) {
                match kinds.iter_mut().find(|k| k.0 == x.kind) {
                    Some(k) if moves => {
                        k.3 += (k.4 != f) as i64;
                        k.4 = f
                    }
                    _ => kinds.push((x.kind, x.text, if moves { t } else { c.start }, 1, f)),
                }
            }
        }
        // (fonts that may be used in the project: of the title and of its parts)
        let style = seq.subs.iter().find(|t| t.index_of(c.id).is_some()).map_or("", |t| t.style.text("font"));
        let own = c.gen_params.text("font");
        let mut fonts: Vec<&str> = [if own.is_empty() { style } else { own }].into_iter().chain(c.runs.iter().map(|r| r.font.as_str())).filter(|f| !app_fonts.allows(f)).collect();
        fonts.sort_unstable();
        fonts.dedup();
        for f in fonts {
            kinds.push(("font_not_allowed", format!("the font '{f}' is not one of the fonts that may be used in this project"), c.start, 1, 0))
        }
        for (kind, text, at, frames, _) in kinds {
            let mut o = json!({"clip": cid(c.id), "kind": kind, "text": text, "at": time_json(&seq, at)});
            if moves {
                o["frames"] = json!(frames)
            }
            found.push(o)
        }
    }
    let looked = json!({"titles": ids.len(), "moments": moments, "how": "every frame of a title that moves by keys, the middle of any other; its animations in and out are not looked at"});
    Ok(json!({"checked": ids.len(), "looked_at": looked, "count": found.len(), "problems": found.into_iter().take(500).collect::<Vec<_>>()}).into())
}
fn animations() -> Value {
    let list = |v: &[schemas::TitleAnim]| {
        v.iter().map(|t| json!({"id": t.id, "name": t.en, "name_zh": t.zh, "moves": t.unit})).collect::<Vec<_>>()
    };
    json!({
        "anim_in and anim_out": list(schemas::TITLE_ANIMS), "anim_hold": list(schemas::TITLE_HOLDS),
        "note": "anim_unit changes what moves (title, line, word, character), anim_order the order, anim_spread (%) how far apart the parts begin, anim_ease the movement, anim_amount (%) its size; anim_in_dur and anim_out_dur are seconds. Movements of your own: keyframes on unit_offset (em), unit_scale, unit_rotation, unit_opacity (%), unit_blur (em), write_on, with unit_delay (s) from one part to the next."
    })
}
pub(super) fn presets(a: &Args) -> Result<Out> {
    let cat = a.str("category");
    let cats: std::collections::BTreeSet<&str> = schemas::TITLE_PRESETS.iter().map(|p| p.cat).collect();
    if let Some(c) = cat {
        ensure!(cats.contains(c), "there is no category '{c}'; categories: {}", cats.iter().copied().collect::<Vec<_>>().join(", "));
    }
    let list: Vec<Value> = schemas::TITLE_PRESETS
        .iter()
        .filter(|p| cat.is_none_or(|c| c == p.cat))
        .map(|p| json!({"id": p.id, "name": p.en, "name_zh": p.zh, "category": p.cat}))
        .collect();
    let mut o = json!({"presets": list, "categories": cats});
    if cat.is_none() {
        o["params"] = json!(schemas::title().defs.iter().map(|d| params::describe(schemas::title(), d)).collect::<Vec<_>>())
    }
    Ok(o.into())
}
pub(super) fn fonts(a: &Args) -> Result<Out> {
    let q = a.str("query").unwrap_or("").to_lowercase();
    let cjk = a.bool("cjk") == Some(true);
    let all = titles::fonts();
    let hit: Vec<_> = all
        .iter()
        .filter(|f| !cjk || f.cjk)
        .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q) || f.local.to_lowercase().contains(&q))
        .collect();
    let list: Vec<Value> = hit
        .iter()
        .take(60)
        .map(|f| {
            let mut o = json!({"font": f.name, "weights": f.weights(), "cjk": f.cjk});
            if f.local != f.name {
                o["local"] = json!(f.local)
            }
            if f.mono {
                o["monospaced"] = json!(true)
            }
            // looking into a font costs: only when a few are asked for
            if hit.len() <= 8 {
                let axes = titles::font_axes(&f.name);
                if !axes.is_empty() {
                    o["axes"] =
                        json!(axes.iter().map(|x| json!({"tag": x.tag, "from": x.min, "to": x.max, "default": x.def})).collect::<Vec<_>>())
                }
            }
            o
        })
        .collect();
    Ok(json!({"fonts": list, "count": hit.len(), "note": "font takes the family name; weight picks the face, variable fonts have every weight in between. An empty name is the system font with PingFang for Chinese."}).into())
}

// ------------------------------------------------------------------ parts of a text
/// Parts of a text that are meant, as characters.
fn parts(a: &Args, text: &str) -> Result<Vec<(u32, u32)>> {
    let len = text.chars().count() as u32;
    let at = |b: usize| text[..b].chars().count() as u32;
    let given = ["find", "chars", "line", "word"].iter().filter(|k| a.get(k).is_some()).count();
    ensure!(given <= 1, "say where with one of find, chars, line, word");
    let count = |k: &str| -> Result<Option<u32>> {
        match a.i64(k) {
            Some(n) if n < 1 => bail!("{k}: {n} is no place, it is counted from 1"),
            n => Ok(n.map(|n| n.min(u32::MAX as i64) as u32)),
        }
    };
    if let Some(f) = a.str("find") {
        let p = Pattern::new(f, a.bool("regex") == Some(true), a.bool("case") == Some(true), a.bool("whole") == Some(true))?;
        let mut v: Vec<(u32, u32)> =
            p.find_all(text).iter().filter_map(|m| m[0]).filter(|m| m.1 > m.0).map(|m| (at(m.0), at(m.1))).collect();
        if let Some(n) = count("nth")? {
            ensure!((n as usize) <= v.len() || v.is_empty(), "nth: '{f}' stands {} times in the text", v.len());
            v = v.into_iter().skip(n as usize - 1).take(1).collect()
        }
        return Ok(v);
    }
    if a.get("chars").is_some() {
        let v = a.list("chars");
        let n = |i: usize| v.get(i).and_then(Value::as_u64).map(|n| n as u32);
        let (Some(x), Some(y), 2) = (n(0), n(1), v.len()) else { bail!("chars: [from, to], counted from 0") };
        ensure!(x < y && y <= len, "chars: from {x} to {y} is not a part of a text of {len} characters");
        return Ok(vec![(x, y)]);
    }
    if let Some(n) = count("line")? {
        let mut b = 0;
        let mut v = vec![];
        for l in text.split('\n') {
            v.push((at(b), at(b + l.len())));
            b += l.len() + 1
        }
        ensure!(n >= 1 && (n as usize) <= v.len(), "line: the text has {} lines, counted from 1", v.len());
        let r = v[n as usize - 1];
        ensure!(r.0 < r.1, "line {n} is empty");
        return Ok(vec![r]);
    }
    if let Some(n) = count("word")? {
        let v = titles::words_of(text);
        ensure!(
            n >= 1 && (n as usize) <= v.len(),
            "word: the text has {} words, counted from 1: {}",
            v.len(),
            v.iter().take(40).map(|r| &text[r.clone()]).collect::<Vec<_>>().join(" | ")
        );
        let r = &v[n as usize - 1];
        return Ok(vec![(at(r.start), at(r.end))]);
    }
    Ok(if len > 0 { vec![(0, len)] } else { vec![] })
}
/// One change of a look: the field and its value; null takes it away.
fn patch(values: &serde_json::Map<String, Value>) -> Result<Vec<(String, Value)>> {
    const KNOWN: [&str; 16] = [
        "font",
        "weight",
        "italic",
        "size",
        "color",
        "stroke_color",
        "highlight",
        "tracking",
        "baseline",
        "features",
        "underline",
        "strike",
        "emphasis",
        "combine",
        "ruby",
        "image",
    ];
    let mut out = vec![];
    for (k, v) in values {
        ensure!(
            KNOWN.contains(&k.as_str()),
            "characters have no '{k}'; they have {}. Other values belong to the whole title: op=set",
            KNOWN.join(", ")
        );
        let v = match (k.as_str(), v) {
            (_, Value::Null) => Value::Null,
            ("color" | "stroke_color" | "highlight", v) => json!(colour(k, v)?),
            ("size", Value::Number(_)) | ("weight" | "tracking" | "baseline", Value::Number(_)) => v.clone(),
            ("size", Value::String(s)) if s.trim().ends_with('%') => {
                let n: f64 =
                    s.trim().trim_end_matches('%').trim().parse().map_err(|_| anyhow!("size: '{s}' is not a factor: 1.5 or \"150%\""))?;
                json!(n / 100.0)
            }
            ("italic" | "underline" | "strike" | "emphasis" | "combine", Value::Bool(_)) => v.clone(),
            ("font" | "features" | "ruby" | "image", Value::String(_)) => v.clone(),
            _ => bail!("{k}: cannot use {v}"),
        };
        out.push((k.clone(), v))
    }
    Ok(out)
}
fn apply(r: &mut TextRun, p: &[(String, Value)]) -> Result<()> {
    let f = |v: &Value| v.as_f64().map(|v| v as f32);
    let c = |v: &Value| serde_json::from_value::<[f32; 4]>(v.clone()).ok();
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    for (k, v) in p {
        match k.as_str() {
            "font" => r.font = s(v),
            "features" => r.features = s(v),
            "ruby" => r.ruby = s(v),
            "image" => r.image = if s(v).is_empty() { String::new() } else { picture(&s(v))? },
            "weight" => r.weight = f(v),
            "size" => r.size = f(v),
            "tracking" => r.tracking = f(v),
            "baseline" => r.baseline = f(v),
            "italic" => r.italic = v.as_bool(),
            "underline" => r.underline = v.as_bool(),
            "strike" => r.strike = v.as_bool(),
            "emphasis" => r.emphasis = v.as_bool(),
            "combine" => r.combine = v.as_bool(),
            "color" => r.color = c(v),
            "stroke_color" => r.stroke_color = c(v),
            "highlight" => r.highlight = c(v),
            _ => {}
        }
    }
    if let Some(p) = (TextRun { from: 0, to: 1, ..r.clone() }).problem() {
        bail!("{p}")
    }
    Ok(())
}
fn style(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("clips").is_some(), "clips: which titles");
    let ids = titles_of(app, a, &seq)?;
    let empty = serde_json::Map::new();
    let values = a.get("values").map(|v| v.as_object().context("values: an object {color, weight, ...}")).transpose()?.unwrap_or(&empty);
    let reset = a.bool("reset") == Some(true);
    ensure!(reset || !values.is_empty(), "values: what is different about the characters, or reset=true");
    let p = patch(values)?;
    apply(&mut TextRun::over(0, 1), &p)?;
    if let Some(f) = values.get("font").and_then(Value::as_str).filter(|f| !f.is_empty()) {
        let (_, found) = pn_render::text_ffi::Face::resolve(f, 400, false, 72.0);
        if !found {
            value::warn(format!(
                "the font '{f}' is not installed, the characters stay in that of the title; similar: {}",
                nearest(f, titles::fonts().iter().map(|f| f.name.as_str())).join(", ")
            ))
        }
    }
    let mut places = 0;
    let mut where_ = vec![];
    for id in &ids {
        let c = seq.clip(*id).context("clip")?;
        let v = parts(a, c.gen_params.text("text"))?;
        places += v.len();
        where_.push((*id, v))
    }
    ensure!(
        places > 0,
        "{}",
        match a.str("find") {
            Some(f) => format!("'{f}' is in none of the {} titles", ids.len()),
            None => "there is no text".into(),
        }
    );
    let (out, info) = app.mutate(a, "Characters", |pr| {
        let mut out = vec![];
        for (id, v) in &where_ {
            if v.is_empty() {
                continue;
            }
            let c = pr.clip_mut(seq.id, *id)?;
            let len = c.gen_params.text("text").chars().count() as u32;
            for (x, y) in v {
                c.runs = rich::edit(&c.runs, len, *x, *y, |r| {
                    if reset {
                        *r = TextRun::over(r.from, r.to)
                    }
                    let _ = apply(r, &p);
                });
            }
            ensure!(c.runs.len() <= rich::MOST_RUNS, "clip:{id}: a text has at most {} differently looking parts", rich::MOST_RUNS);
            out.push(json!({"clip": cid(*id), "parts": v.iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>(), "runs": c.runs}));
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"count": places, "titles": out})).into())
}
fn ruby(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("clips").is_some(), "clips: which titles");
    let ids = titles_of(app, a, &seq)?;
    let kind = a.str("kind").unwrap_or("pinyin");
    let mut made = vec![];
    for id in &ids {
        let c = seq.clip(*id).context("clip")?;
        let text = c.gen_params.text("text");
        let within = parts(a, text)?;
        let r: Vec<(u32, u32, String)> = match kind {
            "none" => vec![],
            _ => titles::readings(text, kind).into_iter().filter(|r| within.iter().any(|w| w.0 <= r.0 && r.1 <= w.1)).collect(),
        };
        made.push((*id, within, r))
    }
    let n: usize = made.iter().map(|m| m.2.len()).sum();
    ensure!(kind == "none" || n > 0, "there are no characters that could have a {kind} reading");
    let (out, info) = app.mutate(a, "Readings", |p| {
        let mut out = vec![];
        for (id, within, r) in &made {
            let c = p.clip_mut(seq.id, *id)?;
            let len = c.gen_params.text("text").chars().count() as u32;
            c.runs.retain(|x| x.ruby.is_empty() || !within.iter().any(|w| w.0 < x.to && x.from < w.1) || !TextRun { ruby: String::new(), ..x.clone() }.is_plain());
            for x in c.runs.iter_mut().filter(|x| within.iter().any(|w| w.0 < x.to && x.from < w.1)) {
                x.ruby.clear()
            }
            c.runs.extend(r.iter().map(|(x, y, t)| TextRun { ruby: t.clone(), ..TextRun::over(*x, *y) }));
            c.runs = rich::normal(&c.runs, len);
            ensure!(c.runs.len() <= rich::MOST_RUNS, "clip:{id}: the text is too long for readings over all of it");
            out.push(json!({"clip": cid(*id), "readings": r.iter().map(|(x, y, t)| json!({"chars": [x, y], "over": c.gen_params.text("text").chars().skip(*x as usize).take((y - x) as usize).collect::<String>(), "ruby": t})).collect::<Vec<_>>()}));
        }
        Ok(out)
    })?;
    let mut o = json!({"count": n, "titles": out});
    if n > 0 {
        o["note"] = json!("the readings come from a dictionary: characters with several readings need proofreading (style values {ruby})")
    }
    Ok(with(info, o).into())
}

// ------------------------------------------------------------------ find and replace
/// In subtitles alone (`subtitle op=replace`), or in titles and subtitles.
pub(super) fn replace(app: &App, a: &Args, subtitles_only: bool) -> Result<Out> {
    let seq = app.seq(a)?;
    let find = a.need("find")?;
    let with_ = a.str("with").context("with: the text in its place (\"\" takes it away)")?;
    let regex = a.bool("regex") == Some(true);
    let p = Pattern::new(find, regex, a.bool("case") == Some(true), a.bool("whole") == Some(true))?;
    let track = a.track("track", &seq)?;
    let picked = a.get("clips").map(|_| a.need_clips("clips", app, &seq)).transpose()?;
    let is_sub = |c: &Clip| seq.subs.iter().any(|t| t.clips.iter().any(|x| x.id == c.id));
    let all: Vec<std::sync::Arc<Clip>> = seq
        .subs
        .iter()
        .chain(if subtitles_only { [].iter() } else { seq.video.iter() })
        .filter(|t| track.is_none_or(|x| x == t.id))
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.kind == ClipKind::Title || is_sub(c))
        .filter(|c| picked.as_ref().is_none_or(|v| v.contains(&c.id)))
        .cloned()
        .collect();
    ensure!(!all.is_empty(), "there is no {} to look in", if subtitles_only { "subtitle" } else { "title or subtitle" });
    let mut changes: Vec<(Id, Vec<String>)> = vec![];
    let mut count = 0;
    for c in &all {
        let text = c.gen_params.text("text");
        let found = p.find_all(text);
        if found.is_empty() {
            continue;
        }
        count += found.len();
        // from the last to the first, one change at a time: looks of the characters between them stay
        let mut steps = vec![];
        let mut now = text.to_string();
        for f in found.iter().rev() {
            let (x, y) = f[0].context("match")?;
            let by = if regex { p.expand(with_, text, f)? } else { with_.to_string() };
            now.replace_range(x..y, &by);
            steps.push(now.clone())
        }
        changes.push((c.id, steps))
    }
    let locked: Vec<String> = seq
        .tracks()
        .filter(|t| t.locked && t.clips.iter().any(|c| changes.iter().any(|x| x.0 == c.id)))
        .map(|t| format!("track:{}", t.id))
        .collect();
    ensure!(locked.is_empty(), "{} is locked", locked.join(", "));
    let (_, info) = app.mutate(a, "Find and replace", |p| {
        for (id, steps) in &changes {
            let c = p.clip_mut(seq.id, *id)?;
            for s in steps {
                rich::set_text(c, s)
            }
            let t = c.gen_params.text("text").to_string();
            c.name = t.lines().next().unwrap_or("").chars().take(40).collect();
        }
        Ok(())
    })?;
    let list: Vec<Value> = changes
        .iter()
        .take(200)
        .filter_map(|(id, s)| Some(json!({"clip": cid(*id), "before": seq.clip(*id)?.gen_params.text("text"), "after": s.last()?})))
        .collect();
    let empty = changes.iter().filter(|(_, s)| s.last().is_some_and(|s| s.trim().is_empty())).count();
    if empty > 0 {
        value::warn(format!("{empty} of them have no text any more: delete them or undo"))
    }
    Ok(with(info, json!({"count": count, "clips": changes.len(), "searched": all.len(), "changes": list})).into())
}

// ------------------------------------------------------------------ size
fn fit(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("clips").is_some(), "clips: which titles");
    let ids = titles_of(app, a, &seq)?;
    let (w, h) = frame(&seq);
    let width = a.f64("width").map(|v| v as f32);
    ensure!(a.i64("lines").is_none_or(|n| n > 0), "lines: at least one, not {}", a.i64("lines").unwrap_or(0));
    ensure!(width.is_none_or(|v| (0.02..=2.0).contains(&v)), "width: a share of the frame's width, 0.02 to 2");
    let mut sizes = vec![];
    for id in &ids {
        let c = seq.clip(*id).context("clip")?;
        ensure!(!c.gen_params.animated("size"), "clip:{id}: its size has keyframes");
        let base = titles::params(&seq, c).into_owned();
        let max = width.unwrap_or(base.float(schemas::title(), "max_width", Time::ZERO));
        let most = a.u32("lines").map_or_else(|| base.text("text").trim().lines().count().max(1), |n| n as usize);
        let vertical = base.i(schemas::title(), schemas::tt::DIRECTION, Time::ZERO) == 1;
        let safe = titles::title_safe(w as f32 / h as f32);
        let fits = |size: f32| -> bool {
            let mut p = base.clone();
            let set = |p: &mut ParamSet, id: &str, v: f32| p.set(schemas::title(), id, [v, 0.0, 0.0, 0.0], None).map(|_| ());
            if set(&mut p, "size", size).is_err() || set(&mut p, "max_width", max.clamp(0.05, 4.0)).is_err() {
                return false;
            }
            let b = titles::measure_params(&p, Time::ZERO, w, h);
            let (along, across, room) = if vertical {
                (b.text.h / h as f32, b.text.w / w as f32, safe[2] - safe[0])
            } else {
                (b.text.w / w as f32, b.text.h / h as f32, safe[3] - safe[1])
            };
            b.lines.len() <= most && along <= max + 1e-3 && across <= room
        };
        let (mut lo, mut hi) = (1.0f32, 2000.0f32);
        ensure!(fits(lo), "clip:{id}: the text does not fit at any size");
        for _ in 0..16 {
            let mid = (lo * hi).sqrt();
            if fits(mid) { lo = mid } else { hi = mid }
        }
        sizes.push((*id, (lo * 2.0).floor() / 2.0, base.float(schemas::title(), "size", Time::ZERO)))
    }
    let (_, info) = app.mutate(a, "Fit titles", |p| {
        for (id, size, _) in &sizes {
            let c = p.clip_mut(seq.id, *id)?;
            c.gen_params.set(schemas::title(), "size", [size.max(1.0), 0.0, 0.0, 0.0], None)?;
            if let Some(m) = width {
                c.gen_params.set(schemas::title(), "max_width", [m.clamp(0.05, 4.0), 0.0, 0.0, 0.0], None)?;
            }
        }
        Ok(())
    })?;
    Ok(with(info, json!({"titles": sizes.iter().map(|(id, s, before)| json!({"clip": cid(*id), "size": s.max(1.0), "before": before, "unit": "pt@1080"})).collect::<Vec<_>>()})).into())
}

// ------------------------------------------------------------------ watermark
/// `Clip::generator` of what `watermark` made.
pub(crate) const WATERMARK: &str = pn_engine::burnin::WATERMARK;
fn watermark(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let mine = |c: &Clip| c.generator == WATERMARK;
    let old: Vec<(Id, Id)> = seq.video.iter().flat_map(|t| t.clips.iter().filter(|c| mine(c)).map(move |c| (t.id, c.id))).collect();
    if a.bool("remove") == Some(true) {
        ensure!(!old.is_empty(), "there is no watermark on this timeline");
        let (_, info) = app.mutate(a, "Watermark", |p| {
            ed::remove_clips(p, seq.id, &old.iter().map(|o| o.1).collect::<Vec<_>>(), false, false)?;
            drop_empty(p, seq.id, &old)
        })?;
        return Ok(with(info, json!({"removed": old.iter().map(|o| cid(o.1)).collect::<Vec<_>>()})).into());
    }
    let text = a.str("text").map(str::to_string).filter(|t| !t.trim().is_empty());
    let media = a.get("media").map(|v| id_of(v).with_context(|| format!("cannot read {v} as media (media:7)"))).transpose()?;
    ensure!(text.is_some() != media.is_some(), "give text or media, one of them");
    let place = a.str("position").unwrap_or("bottom_right");
    let place = pn_engine::burnin::PLACES
        .iter()
        .position(|p| *p == place)
        .with_context(|| format!("position: one of {}", pn_engine::burnin::PLACES.join(", ")))?;
    let within = |k: &str, d: f64, lo: f64, hi: f64| -> Result<f32> {
        let v = a.f64(k).unwrap_or(d);
        ensure!((lo..=hi).contains(&v), "{k}: {lo} to {hi} %, not {v}");
        Ok(v as f32)
    };
    let (size, opacity, margin) =
        (within("size", 12.0, 1.0, 100.0)?, within("opacity", 60.0, 0.0, 100.0)?, within("margin", 4.0, 0.0, 40.0)?);
    let end = seq.duration();
    let (from, to) = (a.time("from", app, &seq)?, a.time("to", app, &seq)?);
    let (from, to) = match from.zip(to).is_some_and(|(x, y)| y <= x) || pn_model::actor() == "person" {
        true => (from, to),
        false => crate::there::range(app, a, &seq)?,
    };
    let (from, to) = (from.unwrap_or(Time::ZERO), to.unwrap_or(end));
    ensure!(to > from, "the watermark has no length: from {} to {}", tc(&seq, from), tc(&seq, to));
    if let Some(m) = media {
        let p = app.project();
        let item = p.media_item(m).with_context(|| format!("no media:{m}"))?;
        ensure!(!item.info.video.is_empty(), "media:{m} has no picture");
    }
    let (id, info) = app.mutate(a, "Watermark", |p| {
        if !old.is_empty() {
            // a new one takes the place of the old one
            ed::remove_clips(p, seq.id, &old.iter().map(|o| o.1).collect::<Vec<_>>(), false, false)?;
            drop_empty(p, seq.id, &old)?;
        }
        let track = ed::add_track(p, seq.id, TrackKind::Video, None, "Watermark")?;
        let spec = match media {
            Some(m) => ed::SourceSpec {
                kind: ClipKind::Media,
                media: m,
                want_audio: false,
                src_in: Some(Time::ZERO),
                src_out: Some(to - from),
                ..Default::default()
            },
            None => ed::SourceSpec {
                kind: ClipKind::Title,
                generator: "basic".into(),
                src_in: Some(Time::ZERO),
                src_out: Some(to - from),
                ..Default::default()
            },
        };
        let r = ed::place(p, seq.id, &spec, ed::PlaceMode::Overwrite, from, Some(track), None, None)?;
        let id = *r.video.first().context("the picture is shorter than nothing")?;
        let item = media.and_then(|m| p.media_item(m)).cloned();
        let c = p.clip_mut(seq.id, id)?;
        pn_engine::burnin::stamp(
            c,
            item.as_deref(),
            text.as_deref(),
            &pn_engine::burnin::Stamp { place, size, opacity, margin },
            (seq.width, seq.height),
        );
        if text.is_some() {
            // the halo of the preset belongs to its size
            c.gen_params.set_f(schemas::title(), "shadow_blur", (size * 5.0).clamp(8.0, 400.0) * 0.2)?;
            // as far from the edges as it says, also where that is the usual distance
            let edge = margin / 100.0 * seq.width.min(seq.height) as f32;
            let (x, y) = (edge / seq.width.max(1) as f32, edge / seq.height.max(1) as f32);
            c.gen_params.set(schemas::title(), "position", [[x, 0.5, 1.0 - x][place % 3], [y, 0.5, 1.0 - y][place / 3], 0.0, 0.0], None)?;
        }
        (c.generator, c.name) = (WATERMARK.into(), "Watermark".into());
        Ok(id)
    })?;
    let now = app.project().seq(seq.id).cloned().unwrap_or(seq.clone());
    let c = now.clip(id);
    if let Some(c) = c.filter(|c| c.end() < to) {
        value::warn(format!("the media ends at {}: the watermark does not cover the rest", tc(&seq, c.end())))
    }
    Ok(with(
        info,
        json!({"clip": cid(id), "from": time_json(&seq, c.map_or(from, |c| c.start)), "to": time_json(&seq, c.map_or(to, |c| c.end()))}),
    )
    .into())
}
/// Tracks that held nothing else.
fn drop_empty(p: &mut Project, seq: Id, old: &[(Id, Id)]) -> Result<()> {
    for (t, _) in old {
        let empty = p.seq(seq).and_then(|s| s.track(*t)).is_some_and(|t| t.clips.is_empty() && t.name == "Watermark");
        if empty {
            ed::remove_track(p, seq, *t)?
        }
    }
    Ok(())
}
