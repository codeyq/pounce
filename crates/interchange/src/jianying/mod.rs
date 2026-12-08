//! Drafts of JianYing and CapCut in their plain form (xchg-jianying): tracks, cuts, text, speeds, transitions and sound of `draft_content.json` or
//! `draft_info.json`. Newer versions encrypt that file; then it is said what to bring instead.
//!
//! The format has no public description: what is read is what its fields are called and what they hold in drafts that people have shown, in plain JSON.
//! Every field may be missing, of another type or unknown: what is not understood is left out and said, never an error. Times are microseconds.
//!
//! A draft comes from strangers. Files are linked only inside of its own folder and of folders that the caller named (`ImportOptions::search_roots`); what
//! it says of other places is not even looked at, the folders are told (`ImportReport::outside`).
mod place;
mod text;

use crate::build::{Cut, Draft, Import, TrackDraft};
use crate::exact::{LIMIT, from_units, within};
use crate::media::Source;
use crate::{labels, transitions};
use pn_base::*;
use pn_model::*;
pub(crate) use place::Places;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What the document of a draft is called in its folder.
const FILES: [&str; 2] = ["draft_content.json", "draft_info.json"];
/// Largest draft read; as a tree it takes some sixteen times its size in memory.
pub(crate) const MAX_BYTES: u64 = 64 << 20;
/// Drafts inside of drafts, and how many of them.
const MAX_DEPTH: usize = MAX_NESTING - 1;
const MAX_INSIDE: usize = 256;
const MAX_CLIPS: usize = 200_000;

/// The document of a draft: a file of that name, or the one in a folder. Of two, the one that can be read.
pub(crate) fn document(path: &Path) -> Option<PathBuf> {
    let named = |p: &Path| p.file_name().is_some_and(|n| FILES.iter().any(|f| n.eq_ignore_ascii_case(f)));
    if path.is_dir() {
        let all: Vec<PathBuf> = FILES.iter().map(|n| path.join(n)).filter(|f| f.is_file()).collect();
        let first = all.first().cloned();
        return all.into_iter().find(|f| head(f).is_some_and(|b| plain(&b))).or(first);
    }
    (named(path) && path.is_file()).then(|| path.to_path_buf())
}
fn head(f: &Path) -> Option<Vec<u8>> {
    pn_base::bounded::head(f, 64).ok()
}
/// JSON, not what the program has encrypted.
pub(crate) fn plain(bytes: &[u8]) -> bool {
    let b = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    b.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{')
}
/// The beginning of a JSON document looks like a draft.
pub(crate) fn looks(head: &str) -> bool {
    head.contains("\"canvas_config\"") || head.contains("\"materials\"") && head.contains("\"tracks\"") && !head.contains("OTIO_SCHEMA")
}
pub(crate) fn encrypted(name: &str) -> AnyError {
    anyhow!("{name} is an encrypted draft, which only the program opens that wrote it: export the captions there as SRT, and the movie or its media, and import those")
}

pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    ensure!(bytes.len() as u64 <= MAX_BYTES, "a draft of {} bytes; up to {MAX_BYTES} bytes are read", bytes.len());
    let folder = imp.opts.base_dir.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    ensure!(plain(bytes), encrypted(if folder.is_empty() { "this" } else { &folder }));
    let text = crate::text::decode(bytes, None)?.text;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("not valid JSON of a draft")?;
    ensure!(v["tracks"].is_array() && v["materials"].is_object(), "no tracks and materials: this is no draft of JianYing or CapCut");
    let name = [imp.opts.name.as_str(), str(&v, "name"), &folder, "Draft"].into_iter().find(|n| !n.trim().is_empty()).unwrap_or("").to_string();
    let mut r = Reader { imp, inside: 0, clips: 0 };
    let h = r.draft(&v, &name, 0);
    imp.mark_main(h);
    Ok(())
}

// ---- values that may be anything
fn str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}
/// On or off, as true or as a number.
fn flag(v: &Value, key: &str) -> Option<bool> {
    let x = v.get(key)?;
    x.as_bool().or_else(|| x.as_f64().map(|n| n != 0.0))
}
/// Microseconds.
fn time(v: &Value, key: &str) -> Option<Time> {
    let t = from_units(num(v, key)?, 1_000_000, 1)?;
    within(t, LIMIT).then_some(t)
}
/// Start and length of a range of time; one without length is none.
fn range(v: &Value, key: &str) -> Option<(Time, Time)> {
    let r = v.get(key)?;
    Some((time(r, "start").unwrap_or_default(), time(r, "duration")?)).filter(|(a, d)| d.0 > 0 && a.0 >= 0)
}
/// "#rrggbb" or "#rrggbbaa".
fn hex(s: &str) -> Option<[f32; 4]> {
    let s = s.trim().strip_prefix('#')?;
    let byte = |i: usize| s.get(2 * i..2 * i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map(|x| x as f32 / 255.0);
    Some([byte(0)?, byte(1)?, byte(2)?, byte(3).unwrap_or(1.0)])
}
fn one(v: f64) -> [f32; 4] {
    [v as f32, 0.0, 0.0, 0.0]
}
/// A gain as decibels.
fn db(gain: f64) -> f64 {
    if gain > 0.0 { (20.0 * gain.log10()).clamp(-100.0, 30.0) } else { -100.0 }
}
fn standard(fps: f64) -> Option<FrameRate> {
    let all = [24, 25, 30, 48, 50, 60, 90, 100, 120, 240].into_iter().flat_map(|n| [FrameRate::new(n, 1), FrameRate::new(n * 1000, 1001)]);
    all.min_by(|a, b| (a.fps() - fps).abs().total_cmp(&(b.fps() - fps).abs())).filter(|r| (r.fps() - fps).abs() < 0.02)
}

/// Transitions by their names there. The second: it is the same picture between, not only like it.
const TRANSITIONS: [(&str, &str, bool); 14] = [
    ("叠化", "cross dissolve", true),
    ("闪黑", "dip to black", true),
    ("黑场", "dip to black", true),
    ("black fade", "dip to black", true),
    ("闪白", "dip to white", true),
    ("white flash", "dip to white", true),
    ("擦除", "wipe", false),
    ("推近", "zoom blur", false),
    ("拉远", "zoom blur", false),
    ("翻页", "page turn", false),
    ("故障", "glitch", false),
    ("模糊", "blur dissolve", false),
    ("旋转", "spin", false),
    ("百叶窗", "bands", false),
];
const MOVES: [&str; 8] = ["左移", "右移", "上移", "下移", "向左", "向右", "向上", "向下"];
fn transition(name: &str) -> (Transition, bool) {
    let n = name.trim().to_lowercase();
    if let Some(t) = TRANSITIONS.iter().find(|t| n == t.0 || !t.2 && n.contains(t.0)) {
        let (tr, known) = transitions::from_name(t.1, false);
        return (tr, known && t.2);
    }
    if MOVES.contains(&n.as_str()) {
        return (transitions::from_name("push", false).0, false);
    }
    transitions::from_name(&n, false)
}
const BLENDS: [(&str, &str, &str); 10] = [
    ("darken", "变暗", "darken"),
    ("screen", "滤色", "screen"),
    ("overlay", "叠加", "overlay"),
    ("multiply", "正片叠底", "multiply"),
    ("lighten", "变亮", "lighten"),
    ("hard_light", "强光", "hard light"),
    ("soft_light", "柔光", "soft light"),
    ("color_burn", "颜色加深", "color burn"),
    ("linear_burn", "线性加深", "linear burn"),
    ("color_dodge", "颜色减淡", "color dodge"),
];
const FADES_IN: [&str; 4] = ["渐显", "淡入", "fade in", "fade"];
const FADES_OUT: [&str; 4] = ["渐隐", "淡出", "fade out", "fade"];
/// Materials that every clip has beside what it shows and that say nothing as they are.
const USUAL: [&str; 11] =
    ["placeholders", "placeholder_infos", "sound_channel_mappings", "vocal_separations", "beats", "material_colors", "loudnesses", "video_radius", "video_shadows", "video_strokes", "time_marks"];

/// What a clip refers to beside its own material.
#[derive(Default)]
struct Around<'v> {
    speed: Option<&'v Value>,
    transition: Option<&'v Value>,
    fades: Option<&'v Value>,
    inside: Option<&'v Value>,
    blend: Option<&'static str>,
    animations: Vec<&'v Value>,
}
/// One draft, while it is read.
struct Scope<'v> {
    root: &'v Value,
    /// Materials by their ids: the list that they are in, and what they are.
    materials: HashMap<&'v str, (&'v str, &'v Value)>,
    size: (u32, u32),
    depth: usize,
    links: Id,
    /// Drafts inside of it that were texts, by where their material lies in `root`: one that many clips show is read once.
    texts: RefCell<HashMap<*const Value, Rc<Value>>>,
}
struct Reader<'a, 'b> {
    imp: &'a mut Import<'b>,
    inside: usize,
    clips: usize,
}
impl Reader<'_, '_> {
    fn draft(&mut self, v: &Value, name: &str, depth: usize) -> Id {
        let canvas = &v["canvas_config"];
        let px = |k: &str| num(canvas, k).filter(|x| *x >= 1.0).map(|x| x.min(1e6) as u32);
        let size = px("width").zip(px("height")).unwrap_or(self.imp.size);
        let rate = num(v, "fps").filter(|f| *f > 0.0).map(|f| standard(f).unwrap_or_else(|| FrameRate::new((f.clamp(1.0, 1000.0) * 1000.0).round() as i32, 1000)));
        if rate.is_none() {
            self.imp.notes.assumed("no frame rate in the document: the project's is used", name);
        }
        let mut materials = HashMap::new();
        for (kind, all) in v["materials"].as_object().into_iter().flatten() {
            for m in all.as_array().into_iter().flatten() {
                if let Some(id) = m.get("id").and_then(Value::as_str).filter(|i| !i.is_empty()) {
                    materials.insert(id, (kind.as_str(), m));
                }
            }
        }
        let mut s = Scope { root: v, materials, size, depth, links: 0, texts: Default::default() };
        let mut d = Draft { seq: Sequence { name: name.into(), rate: rate.unwrap_or(self.imp.rate), width: size.0, height: size.1, ..Default::default() }, ..Default::default() };
        let (mut above, mut sounds) = (vec![], vec![]);
        for t in list(v, "tracks") {
            let clips = list(t, "segments");
            match str(t, "type") {
                "video" => {
                    let (pictures, sound) = self.pictures(t, &mut s);
                    d.video.push(pictures);
                    if !sound.clips.is_empty() {
                        d.audio.push(sound)
                    }
                }
                "audio" => sounds.push(self.sounds(t, &s)),
                "text" => {
                    let (titles, captions) = self.texts(t, &s);
                    above.extend(Some(titles).filter(|t| !t.clips.is_empty()));
                    d.subs.extend(Some(captions).filter(|t| !t.clips.is_empty()));
                }
                _ if clips.is_empty() => {}
                "sticker" => self.imp.notes.add_many(crate::Outcome::Dropped, "stickers", clips.len(), name),
                "adjust" => self.imp.notes.add_many(crate::Outcome::Dropped, "adjustment clips", clips.len(), name),
                "effect" | "filter" => {
                    for c in clips {
                        let what = s.materials.get(str(c, "material_id")).map_or("", |m| str(m.1, "name"));
                        self.imp.notes.dropped(&format!("effect '{what}'"), name);
                    }
                }
                other => self.imp.notes.add_many(crate::Outcome::Dropped, &format!("rows of kind '{}'", crate::notes::clip(other, 40)), clips.len(), name),
            }
        }
        d.video.extend(above);
        d.audio.extend(sounds);
        d.seq.markers = self.markers(&s);
        self.imp.draft(d)
    }
    fn markers(&mut self, s: &Scope) -> Vec<Marker> {
        let of = str(s.root, "time_marks");
        let all = list(&s.root["materials"], "time_marks").iter().filter(|m| of.is_empty() || str(m, "id") == of);
        all.flat_map(|m| list(m, "mark_items"))
            .filter_map(|m| {
                let r = m.get("time_range")?;
                let rgb = hex(str(m, "color")).map(|c| [0, 1, 2].map(|i| (c[i] * 255.0).round() as u8));
                let name = [str(m, "title"), str(m, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or("");
                Some(Marker { t: time(r, "start")?, dur: time(r, "duration").unwrap_or_default().max(Time::ZERO), name: name.into(), color: rgb.map_or(LabelColor::None, labels::nearest), ..Default::default() })
            })
            .collect()
    }
    fn track(&self, t: &Value, kind: TrackKind) -> TrackDraft {
        let mut d = TrackDraft::new(kind, &crate::notes::clip(str(t, "name"), 80));
        // (the first bit is silence)
        d.track.muted = kind == TrackKind::Audio && num(t, "attribute").is_some_and(|a| a as i64 & 1 == 1);
        d
    }
    /// The clips of a track in the order of time. Those without a place are left out.
    fn row<'v>(&mut self, t: &'v Value) -> Vec<(&'v Value, Time, Time)> {
        let mut out = vec![];
        for c in list(t, "segments") {
            if self.clips >= MAX_CLIPS {
                self.imp.notes.dropped("more than a million clips", "");
                break;
            }
            self.clips += 1;
            match range(c, "target_timerange") {
                Some((a, d)) => out.push((c, a, d)),
                None => self.imp.notes.dropped("a clip without a usable position", str(c, "id")),
            }
            // (how versions before wrote them)
            if !list(c, "keyframe_refs").is_empty() {
                self.imp.notes.dropped("transform keyframes", str(c, "id"));
            }
            if !str(c, "group_id").is_empty() {
                self.imp.notes.dropped("groups of clips", str(c, "id"));
            }
        }
        out.sort_by_key(|c| c.1);
        out
    }
    fn pictures<'v>(&mut self, t: &'v Value, s: &mut Scope<'v>) -> (TrackDraft, TrackDraft) {
        let (mut pictures, mut sound) = (self.track(t, TrackKind::Video), self.track(t, TrackKind::Audio));
        let row = self.row(t);
        for (i, &(v, start, dur)) in row.iter().enumerate() {
            let Some((c, around, heard)) = self.picture(v, start, dur, s) else { continue };
            let mut c = c;
            // two that share time meet in its middle
            let (mut from, mut to) = (c.start, c.end());
            if let Some(p) = i.checked_sub(1).map(|k| row[k]).filter(|p| p.1 + p.2 > from && p.1 < from) {
                from += ((p.1 + p.2).min(to) - from) / 2
            }
            let next = row.get(i + 1).copied();
            if let Some(n) = next.filter(|n| n.1 < to && n.1 > start) {
                to = n.1 + (to.min(n.1 + n.2) - n.1) / 2
            }
            narrow(&mut c, from, to);
            if let Some(t) = around.transition {
                let long = time(t, "duration").filter(|d| d.0 > 0);
                let name = str(t, "name");
                let (tr, same) = transition(name);
                let at = c.end();
                let met = next.is_some_and(|n| n.1 <= to);
                match long {
                    Some(long) => {
                        if !same {
                            self.imp.notes.approximated("an unknown transition: the nearest known one is used", format!("'{name}' at {}", at.clock()));
                        }
                        let before = if met { long / 2 } else { long };
                        pictures.cuts.push(Cut { at, before, after: long - before, tr, told: false })
                    }
                    None => self.imp.notes.dropped("a transition without a duration", name),
                }
            }
            if heard {
                s.links += 1;
                c.link = s.links;
                sound.clips.push(self.heard(&c, v, &around));
            }
            pictures.clips.push(c);
        }
        (pictures, sound)
    }
    /// The sound of a picture.
    fn heard(&mut self, c: &Clip, v: &Value, around: &Around) -> Clip {
        let mut a = Clip { video: ParamSet::default(), fx: vec![], fade_in: Time::ZERO, fade_out: Time::ZERO, retime: RetimeMode::Nearest, ..c.clone() };
        self.level(&mut a, v, around);
        a
    }
    /// Volume, fades and pitch.
    fn level(&mut self, c: &mut Clip, v: &Value, around: &Around) {
        let gain = num(v, "volume").unwrap_or(1.0);
        if gain != 1.0 {
            let _ = c.audio.set(schemas::clip_audio(), "volume", one(db(gain)), None);
        }
        if let Some(f) = around.fades {
            let t = |k: &str| time(f, k).unwrap_or_default().clamp(Time::ZERO, c.dur);
            (c.fade_in, c.fade_out) = (t("fade_in_duration"), t("fade_out_duration"));
        }
        c.preserve_pitch = flag(v, "is_tone_modify") != Some(true);
        let keys = keyed(v);
        if let Some(k) = keys.get("KFTypeVolume") {
            let k = k.points.iter().map(|p| Keyframe::new(p.0, db(p.1) as f32)).collect();
            if c.audio.set_keys(schemas::clip_audio(), "volume", k).is_ok() {
                self.imp.notes.approximated("volume keyframes: the format interpolates gain, not decibels", &c.name);
            }
        }
    }
    fn around<'v>(&mut self, v: &Value, s: &Scope<'v>, name: &str) -> Around<'v> {
        let mut a = Around::default();
        for id in list(v, "extra_material_refs").iter().filter_map(Value::as_str) {
            let Some(&(kind, m)) = s.materials.get(id) else { continue };
            match kind {
                "speeds" => a.speed = Some(m),
                "transitions" => a.transition = Some(m),
                "audio_fades" => a.fades = Some(m),
                "drafts" => a.inside = Some(m),
                "material_animations" => a.animations.extend(list(m, "animations")),
                "canvases" => {
                    let blurred = num(m, "blur").is_some_and(|b| b > 0.0);
                    let plain = ["", "#000000", "#000000ff"].contains(&str(m, "color").to_lowercase().as_str());
                    if blurred || !plain || !str(m, "image").is_empty() {
                        self.imp.notes.dropped("effect 'background'", name);
                    }
                }
                "audio_effects" => self.imp.notes.dropped("audio effects", name),
                "effects" if str(m, "type") == "mix_mode" => {
                    let n = str(m, "name").trim().to_lowercase();
                    a.blend = BLENDS.iter().find(|b| n == b.1 || n == b.2).map(|b| b.0);
                    if a.blend.is_none() {
                        self.imp.notes.dropped(&format!("blend mode '{}'", crate::notes::clip(&n, 40)), name);
                    }
                }
                k if USUAL.contains(&k) => {}
                k => {
                    let what = [str(m, "name"), str(m, "type"), k].into_iter().find(|n| !n.is_empty()).unwrap_or("");
                    self.imp.notes.dropped(&format!("effect '{}'", crate::notes::clip(what, 60)), name);
                }
            }
        }
        a
    }
    /// A picture on its track; what is around it, and whether it is heard too.
    fn picture<'v>(&mut self, v: &'v Value, start: Time, dur: Time, s: &Scope<'v>) -> Option<(Clip, Around<'v>, bool)> {
        let id = str(v, "material_id");
        let material = s.materials.get(id).copied();
        let name = material.map_or("", |m| [str(m.1, "material_name"), str(m.1, "name"), place::name(str(m.1, "path"))].into_iter().find(|n| !n.is_empty()).unwrap_or(""));
        let mut c = Clip { name: crate::notes::clip(name, 120), start, dur, enabled: flag(v, "visible") != Some(false), ..Default::default() };
        let around = self.around(v, s, name);
        let inside = around.inside.or(material.filter(|m| m.0 == "drafts").map(|m| m.1));
        let mut heard = true;
        if let Some(i) = inside {
            c.kind = ClipKind::Compound;
            c.sequence = self.nested(i, name, s)?;
            self.timing(&mut c, v, &around, false);
        } else {
            let Some((_, m)) = material.filter(|m| m.0 == "videos" || m.0 == "images") else {
                self.imp.notes.dropped("a clip without media", if name.is_empty() { id } else { name });
                return None;
            };
            let still = str(m, "type") == "photo" || material.is_some_and(|m| m.0 == "images");
            heard = !still && flag(m, "has_audio") != Some(false);
            let px = |k: &str| num(m, k).filter(|x| (1.0..=65536.0).contains(x)).map(|x| x as u32);
            let own = px("width").zip(px("height"));
            self.timing(&mut c, v, &around, still);
            let mut src = self.source(m, still);
            (src.size, src.video_streams, src.audio_streams) = (own, 1, heard as u32);
            self.attach(&mut c, src);
            self.crop(&mut c, m, own.unwrap_or(s.size), s.size);
        }
        self.transform(&mut c, v, s.size);
        if let Some(i) = around.blend.and_then(|b| schemas::BLEND_MODES.iter().position(|m| *m == b)) {
            let _ = c.video.set_f(schemas::clip_video(), "blend", i as f32);
        }
        for a in &around.animations {
            let (n, long) = (str(a, "name").trim().to_lowercase(), time(a, "duration").unwrap_or_default().clamp(Time::ZERO, dur));
            match str(a, "type") {
                "in" if FADES_IN.contains(&n.as_str()) => c.fade_in = long,
                "out" if FADES_OUT.contains(&n.as_str()) => c.fade_out = long,
                _ => self.imp.notes.dropped(&format!("effect '{}'", crate::notes::clip(str(a, "name"), 60)), name),
            }
        }
        if c.fade_in + c.fade_out > dur {
            c.fade_out = dur - c.fade_in
        }
        Some((c, around, heard))
    }
    fn nested(&mut self, m: &Value, name: &str, s: &Scope) -> Option<Id> {
        let inner = &m["draft"];
        // (as a tree, or as text)
        let own;
        let inner = match inner.as_str() {
            Some(t) => {
                own = s.texts.borrow_mut().entry(m).or_insert_with(|| Rc::new(serde_json::from_str(t).unwrap_or(Value::Null))).clone();
                &*own
            }
            None => inner,
        };
        if !inner["tracks"].is_array() || s.depth >= MAX_DEPTH || self.inside >= MAX_INSIDE {
            self.imp.notes.dropped("a clip whose compound media is missing", name);
            return None;
        }
        self.inside += 1;
        Some(self.draft(inner, if name.is_empty() { "Compound" } else { name }, s.depth + 1))
    }
    fn source(&mut self, m: &Value, still: bool) -> Source {
        let (path, file) = self.imp.places.link(str(m, "path"));
        let name = [file.as_str(), str(m, "material_name"), str(m, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or("").to_string();
        // (a photograph says three hours)
        let duration = time(m, "duration").filter(|d| d.0 > 0 && !still);
        Source { path, name, duration, still, ..Default::default() }
    }
    fn attach(&mut self, c: &mut Clip, mut s: Source) {
        if s.name.is_empty() && s.path.is_empty() {
            s.name = c.name.clone();
        }
        let (a, b) = c.source_range();
        if !s.still {
            s.uses(a.max(Time::ZERO), b.max(Time::ZERO));
        }
        if c.name.is_empty() {
            c.name = s.name.clone();
        }
        c.media = self.imp.source(s);
    }
    /// Where a clip reads its source, and how fast.
    fn timing(&mut self, c: &mut Clip, v: &Value, around: &Around, still: bool) {
        let Some((from, long)) = range(v, "source_timerange").filter(|_| !still) else { return };
        c.src_in = from;
        let ratio = long.0 as f64 / c.dur.0 as f64;
        let said = around.speed.and_then(|s| num(s, "speed")).or_else(|| num(v, "speed")).filter(|s| *s > 0.0);
        // what is said, unless it is not what is shown
        c.speed = said.filter(|s| (ratio / s - 1.0).abs() < 0.01).unwrap_or(ratio);
        if flag(v, "reverse") == Some(true) {
            c.reverse = true;
            self.imp.notes.assumed("length of a reversed source is unknown: its in point is read forward", &c.name);
        }
        let curve = around.speed.filter(|s| num(s, "mode") == Some(1.0)).map(|s| list(&s["curve_speed"], "speed_points")).unwrap_or(&[]);
        let curve: Vec<(f64, f64)> = curve.iter().filter_map(|p| Some((num(p, "x")?.clamp(0.0, 1.0), num(p, "y")?.clamp(0.01, 100.0)))).collect();
        if curve.len() > 1 {
            c.speed = ratio;
            c.remap = ramp(curve, from, long, c.dur, c.reverse);
            c.reverse = false;
            self.imp.notes.approximated("smoothed speed changes: read as straight pieces", &c.name);
        }
    }
    /// Place, size, turn, opacity and their keyframes.
    fn transform(&mut self, c: &mut Clip, v: &Value, size: (u32, u32)) {
        let Some(t) = v.get("clip").filter(|t| t.is_object()) else { return };
        let sch = schemas::clip_video();
        let half = (size.0 as f64 / 2.0, size.1 as f64 / 2.0);
        let pair = |k: &str, d: f64| t.get(k).map_or([d, d], |p| [num(p, "x").unwrap_or(d), num(p, "y").unwrap_or(d)]);
        let (zoom, at) = (pair("scale", 1.0), pair("transform", 0.0));
        let turn = num(t, "rotation").unwrap_or(0.0);
        let alpha = num(t, "alpha").unwrap_or(1.0);
        // (what a crop did before)
        let was = (c.video.value(sch, "zoom", Time::ZERO), c.video.value(sch, "position", Time::ZERO));
        let k = [was.0[0] as f64, was.0[1] as f64];
        let shift = [was.1[0] as f64, was.1[1] as f64];
        // the middle of what a crop leaves stays the middle: it is turned and scaled with the picture
        let moved = |x: f64, y: f64, z: [f64; 2], turn: f64| {
            let (sx, sy) = (shift[0] * z[0], shift[1] * z[1]);
            let (sin, cos) = turn.to_radians().sin_cos();
            [x * half.0 + sx * cos - sy * sin, -y * half.1 + sx * sin + sy * cos, 0.0, 0.0].map(|x| x as f32)
        };
        let sized = |z: [f64; 2]| [z[0] * k[0], z[1] * k[1], 0.0, 0.0].map(|x| x as f32);
        let cropped = shift != [0.0; 2];
        let set = |c: &mut Clip, id: &str, v: [f32; 4], plain: [f32; 4]| {
            if v != plain {
                let _ = c.video.set(sch, id, v, None);
            }
        };
        set(c, "zoom", sized(zoom), [1.0, 1.0, 0.0, 0.0]);
        set(c, "position", moved(at[0], at[1], zoom, turn), [0.0; 4]);
        set(c, "rotation", one(turn), [0.0; 4]);
        set(c, "opacity", one((alpha * 100.0).clamp(0.0, 100.0)), [100.0, 0.0, 0.0, 0.0]);
        for (id, k) in [("flip_h", "horizontal"), ("flip_v", "vertical")] {
            if flag(&t["flip"], k) == Some(true) {
                let _ = c.video.set_f(sch, id, 1.0);
            }
        }
        let keys = keyed(v);
        if keys.is_empty() {
            return;
        }
        let get = |k: &str| keys.get(k).filter(|k| !k.points.is_empty());
        let both = get("UNIFORM_SCALE");
        if let Some(z) = joined(both.or(get("KFTypeScaleX")), both.or(get("KFTypeScaleY")), zoom) {
            let _ = c.video.set_keys(sch, "zoom", z.into_iter().map(|(t, x, y)| Keyframe::vec(t, sized([x, y]))).collect());
            if cropped {
                self.imp.notes.dropped("transform keyframes", &c.name);
            }
        }
        if let Some(p) = joined(get("KFTypePositionX"), get("KFTypePositionY"), at) {
            let _ = c.video.set_keys(sch, "position", p.into_iter().map(|(t, x, y)| Keyframe::vec(t, moved(x, y, zoom, turn))).collect());
        }
        if let Some(r) = get("KFTypeRotation") {
            let _ = c.video.set_keys(sch, "rotation", r.points.iter().map(|p| Keyframe::new(p.0, p.1 as f32)).collect());
        }
        if let Some(a) = get("KFTypeAlpha") {
            let _ = c.video.set_keys(sch, "opacity", a.points.iter().map(|p| Keyframe::new(p.0, (p.1 * 100.0).clamp(0.0, 100.0) as f32)).collect());
        }
        for (k, v) in &keys {
            if !["UNIFORM_SCALE", "KFTypeScaleX", "KFTypeScaleY", "KFTypePositionX", "KFTypePositionY", "KFTypeRotation", "KFTypeAlpha", "KFTypeVolume"].contains(&k.as_str()) {
                self.imp.notes.dropped("other keyframes", crate::notes::clip(k, 40));
            }
            if v.curved {
                self.imp.notes.approximated("eased keyframes", &c.name);
            }
        }
    }
    /// What is left of a picture fills the frame as the whole would have.
    fn crop(&mut self, c: &mut Clip, m: &Value, own: (u32, u32), frame: (u32, u32)) {
        let Some(r) = m.get("crop").filter(|r| r.is_object()) else { return };
        let get = |k: &str, d: f64| num(r, k).unwrap_or(d).clamp(0.0, 1.0);
        let (x0, y0) = (get("upper_left_x", 0.0), get("upper_left_y", 0.0));
        let (x1, y1) = (get("lower_right_x", 1.0), get("lower_right_y", 1.0));
        let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
        if near(x0, 0.0) && near(y0, 0.0) && near(x1, 1.0) && near(y1, 1.0) {
            return;
        }
        let upright = near(get("lower_left_x", x0), x0) && near(get("lower_left_y", y1), y1) && near(get("upper_right_x", x1), x1) && near(get("upper_right_y", y0), y0);
        let (w, h) = (own.0.max(1) as f64, own.1.max(1) as f64);
        let (fw, fh) = (frame.0.max(1) as f64, frame.1.max(1) as f64);
        let (cw, ch) = ((x1 - x0) * w, (y1 - y0) * h);
        if !upright || cw < 2.0 || ch < 2.0 {
            self.imp.notes.dropped("crops", &c.name);
            return;
        }
        let whole = (fw / w).min(fh / h);
        let zoom = (fw / cw).min(fh / ch) / whole;
        let (lw, lh) = (w * whole, h * whole);
        let sch = schemas::clip_video();
        let edges = [x0 * lw, (1.0 - x1) * lw, y0 * lh, (1.0 - y1) * lh].map(|x| x as f32);
        let middle = [(0.5 - (x0 + x1) / 2.0) * lw * zoom, (0.5 - (y0 + y1) / 2.0) * lh * zoom, 0.0, 0.0].map(|x| x as f32);
        let _ = c.video.set(sch, "crop", edges, None);
        let _ = c.video.set(sch, "zoom", [zoom as f32, zoom as f32, 0.0, 0.0], None);
        let _ = c.video.set(sch, "position", middle, None);
    }
    fn sounds(&mut self, t: &Value, s: &Scope) -> TrackDraft {
        let mut d = self.track(t, TrackKind::Audio);
        for (v, start, dur) in self.row(t) {
            let id = str(v, "material_id");
            let Some(&(_, m)) = s.materials.get(id).filter(|m| m.0 == "audios" || m.0 == "videos") else {
                self.imp.notes.dropped("a clip without media", id);
                continue;
            };
            let name = [str(m, "name"), str(m, "material_name"), place::name(str(m, "path"))].into_iter().find(|n| !n.is_empty()).unwrap_or("");
            let mut c = Clip { name: crate::notes::clip(name, 120), start, dur, enabled: flag(v, "visible") != Some(false), ..Default::default() };
            let around = self.around(v, s, name);
            self.timing(&mut c, v, &around, false);
            let mut src = self.source(m, false);
            src.audio_streams = 1;
            self.attach(&mut c, src);
            self.level(&mut c, v, &around);
            d.clips.push(c);
        }
        d
    }
    /// Titles, and captions that are captions there too.
    fn texts(&mut self, t: &Value, s: &Scope) -> (TrackDraft, TrackDraft) {
        let (mut titles, mut captions) = (self.track(t, TrackKind::Video), self.track(t, TrackKind::Subtitle));
        for (v, start, dur) in self.row(t) {
            let id = str(v, "material_id");
            let Some(&(kind, m)) = s.materials.get(id).filter(|m| m.0 == "texts" || m.0 == "text_templates") else {
                self.imp.notes.dropped("a clip without media", id);
                continue;
            };
            let mut c = Clip { kind: ClipKind::Title, start, dur, enabled: flag(v, "visible") != Some(false), ..Default::default() };
            let around = self.around(v, s, "");
            let of: Vec<&Value> = match kind {
                "texts" => vec![m],
                _ => {
                    self.imp.notes.approximated("title templates: read as plain titles", str(m, "name"));
                    list(m, "text_info_resources").iter().filter_map(|r| s.materials.get(str(r, "text_material_id"))).filter(|m| m.0 == "texts").map(|m| m.1).collect()
                }
            };
            let caption = kind == "texts" && str(m, "type") == "subtitle";
            if !text::read(&of, v, &mut c, caption, &mut self.imp.notes) {
                self.imp.notes.dropped("captions without text", start.clock());
                continue;
            }
            for a in &around.animations {
                let n = str(a, "name").trim().to_lowercase();
                let long = time(a, "duration").unwrap_or_default().secs();
                let side = match str(a, "type") {
                    "in" if FADES_IN.contains(&n.as_str()) => "anim_in",
                    "out" if FADES_OUT.contains(&n.as_str()) => "anim_out",
                    _ => {
                        self.imp.notes.dropped("title animation", str(a, "name"));
                        continue;
                    }
                };
                let sch = schemas::title();
                if let Some(i) = sch.def(side).and_then(|d| d.choices.iter().position(|x| *x == "fade")) {
                    let _ = c.gen_params.set_f(sch, side, i as f32);
                    let _ = c.gen_params.set_f(sch, &format!("{side}_dur"), long.clamp(0.02, 10.0) as f32);
                }
            }
            if caption {
                captions.clips.push(c)
            } else {
                self.transform(&mut c, &text::unscaled(v), s.size);
                titles.clips.push(c)
            }
        }
        text::share(&mut captions, s.size);
        (titles, captions)
    }
}
/// A clip from here to there, its pictures where they were.
fn narrow(c: &mut Clip, from: Time, to: Time) {
    if to <= from {
        return;
    }
    let (head, tail) = (from - c.start, c.end() - to);
    if head.0 <= 0 && tail.0 <= 0 {
        return;
    }
    if c.remap.is_empty() {
        c.src_in += if c.reverse { tail } else { head }.mul_f64(c.speed);
    }
    c.start = from;
    c.dur = to - from;
    c.key_origin += head;
}
/// A curve of speeds as a ramp: pairs of a place (0 to 1) and the speed there. Whether the places are those of the source or of the timeline is what fits the
/// lengths of both better.
fn ramp(mut curve: Vec<(f64, f64)>, from: Time, source: Time, shown: Time, reverse: bool) -> Vec<RemapPoint> {
    curve.sort_by(|a, b| a.0.total_cmp(&b.0));
    curve.dedup_by(|b, a| b.0 - a.0 < 1e-6);
    if let (Some(a), Some(b)) = (curve.first().copied(), curve.last().copied()) {
        if a.0 > 0.0 {
            curve.insert(0, (0.0, a.1))
        }
        if b.0 < 1.0 {
            curve.push((1.0, b.1))
        }
    }
    const STEPS: usize = 8;
    let mut fine: Vec<(f64, f64)> = vec![];
    for w in curve.windows(2) {
        fine.extend((0..STEPS).map(|i| i as f64 / STEPS as f64).map(|f| (w[0].0 + (w[1].0 - w[0].0) * f, w[0].1 + (w[1].1 - w[0].1) * f)));
    }
    fine.extend(curve.last().copied());
    // what has gone by at each place: of time where places are the source's, of the source where they are time's
    let sum = |f: &dyn Fn(f64) -> f64| {
        let mut all = vec![0.0];
        for w in fine.windows(2) {
            all.push(all[all.len() - 1] + (w[1].0 - w[0].0) * (f(w[0].1) + f(w[1].1)) / 2.0)
        }
        all
    };
    let (time, way) = (sum(&|y| 1.0 / y), sum(&|y| y));
    let (Some(t), Some(w)) = (time.last().copied().filter(|x| *x > 0.0), way.last().copied().filter(|x| *x > 0.0)) else { return vec![] };
    let ratio = source.0 as f64 / shown.0 as f64;
    let by_source = (ratio * t - 1.0).abs() <= (w / ratio - 1.0).abs();
    (0..fine.len())
        .map(|i| {
            let (at, of) = if by_source { (time[i] / t, fine[i].0) } else { (fine[i].0, way[i] / w) };
            let of = if reverse { 1.0 - of } else { of };
            RemapPoint::new(shown.mul_f64(at), from + source.mul_f64(of))
        })
        .collect()
}

/// The keyframes of one property.
#[derive(Default)]
struct Keys {
    points: Vec<(Time, f64)>,
    /// Not all of it is straight.
    curved: bool,
}
impl Keys {
    fn at(&self, t: Time) -> f64 {
        let i = self.points.partition_point(|p| p.0 <= t);
        match (i.checked_sub(1).map(|k| self.points[k]), self.points.get(i)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (t - a.0).0 as f64 / (b.0 - a.0).0.max(1) as f64,
            (Some(a), None) => a.1,
            (None, Some(b)) => b.1,
            (None, None) => 0.0,
        }
    }
}
/// The keyframes of a clip by their properties.
fn keyed(v: &Value) -> BTreeMap<String, Keys> {
    let mut out: BTreeMap<String, Keys> = BTreeMap::new();
    for k in list(v, "common_keyframes") {
        let keys = out.entry(str(k, "property_type").to_string()).or_default();
        for p in list(k, "keyframe_list") {
            let value = list(p, "values").first().and_then(Value::as_f64).filter(|x| x.is_finite());
            if let (Some(t), Some(x)) = (time(p, "time_offset"), value) {
                keys.points.push((t, x));
                keys.curved |= !matches!(str(p, "curveType"), "" | "Line");
            }
        }
        keys.points.sort_by_key(|p| p.0);
        keys.points.dedup_by_key(|p| p.0);
    }
    out.retain(|_, k| !k.points.is_empty());
    out
}
/// Two properties as one: a key wherever one of them has one.
fn joined(x: Option<&Keys>, y: Option<&Keys>, rest: [f64; 2]) -> Option<Vec<(Time, f64, f64)>> {
    let mut times: Vec<Time> = x.iter().chain(y.iter()).flat_map(|k| k.points.iter().map(|p| p.0)).collect();
    times.sort();
    times.dedup();
    let at = |k: Option<&Keys>, i: usize, t: Time| k.map_or(rest[i], |k| k.at(t));
    (!times.is_empty()).then(|| times.into_iter().map(|t| (t, at(x, 0, t), at(y, 1, t))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn secs(x: f64) -> Time {
        Time::from_secs(x)
    }
    #[test]
    fn a_curve_of_speeds_is_read_either_way() {
        // half of the source at 2, half at 0.5: 0.25 + 1 of its length
        let curve = vec![(0.0, 2.0), (0.5, 2.0), (0.500001, 0.5), (1.0, 0.5)];
        let r = ramp(curve.clone(), secs(10.0), secs(8.0), secs(10.0), false);
        let at = |r: &[RemapPoint], t: f64| Clip { remap: r.to_vec(), dur: secs(10.0), ..Default::default() }.source_time(secs(t)).secs();
        assert!((at(&r, 2.0) - 14.0).abs() < 0.02 && (at(&r, 9.99) - 18.0).abs() < 0.02, "{} {}", at(&r, 2.0), at(&r, 9.99));
        // the same curve over the time of the timeline: 1.25 of its length of source
        let r = ramp(curve, secs(10.0), secs(12.5), secs(10.0), false);
        assert!((at(&r, 5.0) - 20.0).abs() < 0.02 && (at(&r, 9.99) - 22.5).abs() < 0.02, "{} {}", at(&r, 5.0), at(&r, 9.99));
    }
    #[test]
    fn names_of_transitions() {
        for (n, kind, same) in [("叠化", "cross_dissolve", true), ("闪黑", "dip_to_color", true), ("闪白", "dip_to_color", true), ("向左擦除", "wipe", false), ("左移", "push", false), ("色差故障", "glitch", false), ("爱心 II", "cross_dissolve", false), ("Dissolve", "cross_dissolve", true)] {
            let (t, s) = transition(n);
            assert_eq!((t.kind.as_str(), s), (kind, same), "{n}");
        }
    }
    #[test]
    fn plain_or_not() {
        assert!(plain(b"{\"a\":1}") && plain(b"\xef\xbb\xbf \n{") && !plain(b"k3Jf9/+==") && !plain(b"") && !plain(b"[1]"));
        assert_eq!((standard(29.97), standard(30.0), standard(23.976), standard(17.0)), (Some(FrameRate::new(30000, 1001)), Some(FrameRate::new(30, 1)), Some(FrameRate::new(24000, 1001)), None));
        assert_eq!(hex("#FF0080"), Some([1.0, 0.0, 128.0 / 255.0, 1.0]));
        assert_eq!((hex("red"), hex("#ff"), hex("#é00000")), (None, None, None));
    }
}
