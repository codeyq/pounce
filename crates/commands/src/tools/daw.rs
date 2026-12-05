//! A turnover to an audio workstation (xchg-daw): an AAF of the sound of a timeline with its tracks by their names, the sound of every clip with handles, inside
//! of it or beside it as Broadcast Wave, a movie or a mix to work against, and notes of the session.
use super::*;
use pn_engine::carry::bwf;
use pn_interchange as ix;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const REFERENCES: &[&str] = &["none", "movie", "queue", "sound"];
/// The arguments that are of it alone.
pub(super) const TAKES: &[&str] = &["embed", "handles", "reference", "notes", "depth", "from", "to"];
pub(super) fn args() -> Value {
    json!({
        "embed": boolean("daw: the sound goes into the AAF (default), else it lies beside it."),
        "handles": dur_s("daw: sound before and behind every clip (default 2 s)."),
        "reference": en(REFERENCES, "daw: a movie with timecode beside it (movie: rendered now, queue: a job that waits), or the mix as WAV (sound); none is the default."),
        "notes": st("daw: what the mixer has to know."),
        "depth": en(&["24", "32f"], "daw: bits of the sound (inside of the AAF 24)."),
    })
}
/// What lies beside an AAF.
struct Places {
    aaf: PathBuf,
    media: PathBuf,
    notes: PathBuf,
    reference: Option<PathBuf>,
}
impl Places {
    fn of(aaf: &Path, reference: &str) -> Places {
        let stem = aaf.with_extension("");
        let beside = |what: &str| PathBuf::from(format!("{} {what}", stem.display()));
        Places {
            aaf: aaf.to_path_buf(),
            media: beside("Media"),
            notes: beside("Session Notes.txt"),
            reference: match reference {
                "movie" | "queue" => Some(beside("Reference.mov")),
                "sound" => Some(beside("Reference.wav")),
                _ => None,
            },
        }
    }
}
/// The files that a call replaces where they are there.
pub(super) fn names(a: &Args, path: &Path) -> Vec<PathBuf> {
    let p = Places::of(path, a.str("reference").unwrap_or("none"));
    let wav = std::fs::read_dir(&p.media).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "wav"));
    let wav: Vec<PathBuf> = if a.bool("embed") == Some(false) { wav.collect() } else { vec![] };
    [p.aaf, p.notes].into_iter().chain(p.reference).chain(wav).collect()
}
fn safe(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).take(60).collect();
    t.trim().trim_matches('.').to_string()
}
/// Files that are made on the way and are nobody's when it is done.
struct Aside(PathBuf);
impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// Its sound as it is played is what is written: at another speed, from several clips, or of something that is no recording.
fn made(p: &Project, c: &Clip) -> bool {
    let routed = |mode: u8, order: &[u8]| mode != 0 || !order.is_empty();
    c.kind != ClipKind::Media
        || c.speed != 1.0
        || c.reverse
        || c.freeze
        || !c.remap.is_empty()
        || routed(c.channel_mode, &c.channel_order)
        || p.media.get(&c.media).is_none_or(|m| routed(m.channel_mode, &m.channel_order) || m.info.audio.get(c.stream as usize).is_none())
}
/// What a clip plays before it begins and behind its end, as far as transitions need it.
fn under_transitions(t: &Track, c: &Clip) -> (Time, Time) {
    let Some(i) = t.index_of(c.id) else { return (Time::ZERO, Time::ZERO) };
    let part = |x: &Transition| if x.off { (Time::ZERO, Time::ZERO) } else { let b = x.dur.mul_f64(x.align.clamp(0.0, 1.0) as f64); (b, x.dur - b) };
    let before = c.head.as_ref().filter(|_| t.adjacent_prev(i).is_some()).map_or(Time::ZERO, |x| part(x).0);
    let after = t.adjacent_next(i).and_then(|n| n.head.as_ref()).map_or(Time::ZERO, |x| part(x).1);
    (before, after)
}
/// For how long there is something to play before a clip and behind it, of what it is made of.
fn material(p: &Project, c: &Clip) -> (Time, Time) {
    let all = match c.kind {
        ClipKind::Media => p.media.get(&c.media).map_or(Time::ZERO, |m| m.info.audio.get(c.stream as usize).map(|a| a.start + a.duration).filter(|d| d.0 > 0).unwrap_or(m.info.duration)),
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map_or(Time::ZERO, |q| q.duration()),
        // (a tone has no end)
        _ => return (Time::MAX, Time::MAX),
    };
    let none = Time::ZERO;
    if c.freeze || c.speed.abs() < 1e-3 {
        return (none, none);
    }
    let (from, to) = (c.key_origin, c.key_origin + c.dur);
    let (a, b) = match (c.remap.first(), c.remap.last()) {
        (Some(x), Some(y)) if c.remap.len() > 1 => {
            // (before its first point and behind its last one it goes at its own speed)
            let (a, b) = ((from - x.t).max(none) + if from >= x.t { x.src } else { c.source_time(c.start) }, (y.t - to).max(none) + (all - if to <= y.t { y.src } else { c.source_time(c.end()) }));
            return (a.max(none), b.max(none));
        }
        _ => (c.src_in, all - c.src_in - c.source_span()),
    };
    let of = |t: Time| t.max(none).mul_f64(1.0 / c.speed.abs());
    if c.reverse { (of(b), of(a)) } else { (of(a), of(b)) }
}
/// A clip alone: what it plays, without its level, its fades and what lies behind it, so much before where it begins and behind its end (also before the timeline begins).
fn alone(p: &ProjectRef, s: &Sequence, t: &Track, c: &Clip, (lead, tail): (Time, Time), down: f32) -> (ProjectRef, SequenceRef) {
    let mut k = Clip { fade_in: Time::ZERO, fade_out: Time::ZERO, fade_in_part: Default::default(), fade_out_part: Default::default(), head: None, tail: None, link: 0, ..c.clone() };
    (k.start, k.dur, k.key_origin) = (c.start - lead, c.dur + lead + tail, c.key_origin - lead);
    if !c.freeze && c.remap.len() < 2 {
        k.src_in = c.src_in - if c.reverse { tail } else { lead }.mul_f64(c.speed.abs())
    }
    k.audio = ParamSet::default();
    k.afx.clear();
    let t = Track { id: 1, kind: TrackKind::Audio, clips: vec![Arc::new(k)], audio: fader(down), feed: pn_model::mixing::Feed { format: t.feed.format, ..Default::default() }, ..Default::default() };
    let q = Sequence { id: s.id, rate: s.rate, width: s.width, height: s.height, sample_rate: s.sample_rate, audio: vec![Arc::new(t)], ..Default::default() };
    (p.clone(), Arc::new(q))
}
/// Whole steps of 2 in decibels: a level of so many is a factor that is a power of 2 (to a few parts in 10^8 as the mixer reads it).
const OCTAVE: f32 = 6.020_6;
/// A piece that is louder than full scale cannot be written in 24 bits: it is made again so many octaves lower that it is not, and its clip is as
/// much louder (`lifted`). How much lower, in decibels (0: as it is).
fn made_down(bits: u32, make: &mut dyn FnMut(f32) -> Result<pn_audio::offline::BounceReport>) -> Result<f32> {
    let r = make(0.0)?;
    if bits == 32 || r.clipped == 0 {
        return Ok(0.0);
    }
    let down = -OCTAVE * (r.peak / OCTAVE).ceil().max(1.0);
    make(down)?;
    Ok(down)
}
/// The level of a track that only moves what goes through it so much.
fn fader(db: f32) -> ParamSet {
    let mut a = ParamSet::default();
    if db != 0.0 {
        let _ = a.set_f(schemas::track_audio(), "volume", db);
    }
    a
}
/// A clip so much louder, its keys too.
fn lifted(c: &mut Clip, db: f32) {
    if db == 0.0 {
        return;
    }
    let s = schemas::clip_audio();
    match c.audio.keys("volume").map(|k| k.to_vec()).filter(|k| !k.is_empty()) {
        Some(k) => {
            let _ = c.audio.set_keys(s, "volume", k.into_iter().map(|mut k| {
                k.v[0] += db;
                k
            }).collect());
        }
        None => {
            let v = c.audio.float(s, "volume", c.key_origin);
            let _ = c.audio.set_f(s, "volume", v + db);
        }
    }
}
/// The first sample at or behind a moment: there a clip that begins then is heard first (`pn_audio::plan`).
fn first_at(t: Time, rate: u32) -> i64 {
    mul_div_ceil(t.0, rate as i64, FLICKS)
}
/// Every cut of a sound on the sample on which it is heard, and its source where it is read there: at rates whose frames are no whole samples (29.97, 59.94) a
/// frame says neither.
fn on_samples(s: &Sequence, rate: u32) -> Sequence {
    let k = rate as i64;
    let mut q = s.clone();
    for t in &mut q.audio {
        for c in &mut Arc::make_mut(t).clips {
            let (a, b) = (first_at(c.start, rate), first_at(c.end(), rate));
            let plain = c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.is_empty();
            let read = pn_audio::Plays::of(c, rate).filter(|_| plain).map_or(c.src_in, |p| Time::from_scale(p.at(a).max(0.0) as i64, k));
            let on = (Time::from_scale(a, k), Time::from_scale((b - a).max(1), k), read);
            if (c.start, c.dur, c.src_in) != on {
                let x = Arc::make_mut(c);
                // (its keys stay where they were on the timeline)
                x.key_origin = x.key_origin + (on.0 - x.start);
                (x.start, x.dur, x.src_in) = on
            }
        }
    }
    q
}
pub(super) fn export(app: &App, x: &Ctx, a: &Args, seq: &SequenceRef, path: &Path) -> Result<Out> {
    let embed = a.bool("embed").unwrap_or(true);
    let reference = a.str("reference").unwrap_or("none").to_string();
    let depth = match a.str("depth").unwrap_or("24") {
        "24" => bwf::Depth::Int24,
        _ => {
            ensure!(!embed, "the sound inside of an AAF is 24 bits: depth=32f goes with embed=false");
            bwf::Depth::Float32
        }
    };
    ensure!(file_ext(&path.to_string_lossy()) == "aaf", "a turnover needs a name that ends in .aaf, not {}", path.display());
    let handles = a.dur("handles", seq.rate)?.unwrap_or(Time::SECOND * 2);
    ensure!((Time::ZERO..=Time::SECOND * 600).contains(&handles), "handles of at most ten minutes");
    let p = app.project();
    let (from, to) = crate::there::range(app, a, seq)?;
    // (a part begins and ends on a sample: it is the timeline there sample for sample, also where a frame is no whole sample)
    let on = |t: Time| Time::from_scale(first_at(t, seq.sample_rate.max(8000)), seq.sample_rate.max(8000) as i64);
    let (from, to) = (from.map(on), to.map(on));
    let full = seq.clone();
    let rate = seq.sample_rate.max(8000);
    let (f0, t0) = (from.unwrap_or(Time::ZERO), to.unwrap_or_else(|| full.duration()));
    let seq = part_of(&full, from, to)?;
    {
        let heard: Vec<(&TrackRef, &ClipRef)> = seq.audio.iter().filter(|t| !t.muted).flat_map(|t| t.clips.iter().filter(|c| c.enabled).map(move |c| (t, c))).collect();
        // (a part where nothing is heard is turned over too: tracks with nothing on them, and that is said)
        if heard.is_empty() {
            crate::value::warn("nothing is heard in it: its tracks are empty".into())
        }
        let gone: Vec<String> = heard.iter().filter(|(_, c)| c.kind == ClipKind::Media && p.media.get(&c.media).is_none_or(|m| m.offline || !Path::new(&m.path).exists())).map(|(_, c)| format!("clip:{} {}", c.id, c.name)).collect();
        ensure!(gone.is_empty(), "the sound of {} is not there: link it first", gone.iter().take(8).cloned().collect::<Vec<_>>().join(", "));
    }
    let to_files = Places::of(path, &reference);
    let overwrite = a.bool("overwrite").unwrap_or(false);
    // (what is agreed to be replaced is what is there now, not what comes while it is made)
    let agreed = |f: &Path| if overwrite { pn_base::output::Taken::OnlyOrFail(pn_base::Seen::of(f)) } else { pn_base::output::Taken::Fail };
    let (taken, taken_mix) = (agreed(path), to_files.reference.as_deref().map_or(pn_base::output::Taken::Fail, agreed));
    for f in names(a, path) {
        crate::files::allowed(app, &f, overwrite)?
    }
    if a.bool("dry_run") == Some(true) {
        let clips = seq.audio.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled).count();
        return Ok(json!({"files": names(a, path), "clips": clips, "format": "daw", "timeline": format!("timeline:{}", seq.id)}).into());
    }
    // (a folder that is not there yet is made, as by every other export)
    let folder = path.parent().context("path needs a folder")?.to_path_buf();
    pn_base::ground::folder(&folder)?;
    if !embed {
        pn_base::ground::folder(&to_files.media)?;
    }
    let assets: &dyn pn_audio::Assets = &*app.engine.sound.assets;
    let job = Job { p: p.clone(), full: full.clone(), from, to, f0, t0, handles, depth, rate, assets, mine: app.engine.sound.assets.clone(), near: folder.clone() };
    // ---- what a document has no place for is turned over as it is heard: the pieces are made, what is written is read back as it is written and played
    // against the timeline; where it is not what the timeline plays, that stretch is given as it is heard and it is made again
    let mut forced: HashMap<Id, Vec<(Time, Time, String)>> = full.audio.iter().filter(|t| !t.muted).map(|t| (t.id, unsayable(&p, t, rate))).collect();
    let mut round = 0;
    let (mut made, unheard) = loop {
        ensure!(!(x.cancelled)(), "cancelled");
        let m = make(&job, x, &forced)?;
        (x.progress)(0.82, "what is written, read back and played");
        let bad = check(&job, x, &m)?;
        round += 1;
        if bad.is_empty() || round > ROUNDS {
            break (m, bad);
        }
        for (t, a, b) in bad {
            let v = forced.entry(t).or_default();
            // (the last round gives what is still not as heard of a track whole, as it is heard)
            if round == ROUNDS {
                v.retain(|_| false);
                v.push((f0, t0, "what else has no place in it".into()))
            } else {
                let why = what_lies(&p, full.audio.iter().find(|x| x.id == t).map(|x| &**x), a, b);
                v.push((a, b, why))
            }
        }
    };
    if !embed {
        settle(app, a, &mut made, &to_files.media)?;
    }
    // ---- what it is worked against
    let mut job_id = Value::Null;
    if reference == "sound" {
        let f = to_files.reference.clone().context("reference")?;
        (x.progress)(0.92, "the mix");
        // (the timeline itself from where the part begins: what is worked against is what it plays)
        let samples = |t: Time| t.to_scale(rate as i64);
        let (lo, hi) = (samples(f0), samples(f0) + samples(seq.duration()));
        pn_engine::plugins::needed(&p, &full)?;
        pn_audio::offline::bounce_wav((&f, taken_mix), &p, &full, rate, (lo, hi), 24, assets, &mut |_| !(x.cancelled)())?;
        crate::files::remember(app, &f)
    }
    let notes_text = a.str("notes").unwrap_or("").trim().to_string();
    let movie = matches!(reference.as_str(), "movie" | "queue");
    let mut opts = made.options(embed);
    opts.sound_only = !movie;
    opts.reference = to_files.reference.clone().filter(|_| movie).map(|f| (file_name(&f.to_string_lossy()).to_string(), f, seq.duration()));
    opts.comments = [("Notes", notes_text.clone()), ("Handles", format!("{} s", handles.secs())), ("Reference", to_files.reference.as_ref().map_or(String::new(), |f| file_name(&f.to_string_lossy()).to_string()))].into_iter().filter(|x| !x.1.is_empty()).map(|(k, v)| (k.to_string(), v)).collect();
    // (pictures are in the movie)
    let sid = made.sid;
    let mut qs = Sequence::clone(made.q.seq(sid).context("timeline")?);
    if movie {
        qs.video.clear();
        qs.subs.clear()
    }
    made.q.sequences.insert(sid, Arc::new(qs));
    (x.progress)(0.95, "the AAF");
    let mut warnings = {
        crate::files::allowed(app, path, overwrite)?;
        // (a document is written whole or not at all)
        let mut w = At { o: pn_base::output::Output::create(path, taken)?, at: 0, end: 0 };
        let notes = ix::export_aaf(&mut w, &made.q, sid, &opts)?;
        crate::files::remember(app, &w.o.commit_exactly()?);
        notes
    };
    // what is given as it is heard, each where it is
    for (t, a, b, why) in &made.stretched {
        warnings.push(ix::Warning { outcome: ix::Outcome::Approximated, what: format!("as they are heard, one sound: {}", why.join("; ")), count: 1, first: format!("{} {}–{}", full.track_label(*t), tc(&full, *a), tc(&full, *b)) });
    }
    for (t, a, b) in &unheard {
        warnings.push(ix::Warning { outcome: ix::Outcome::Approximated, what: "not as it is heard".into(), count: 1, first: format!("{} {}–{}", full.track_label(*t), tc(&full, *a), tc(&full, *b)) });
    }
    let text = session(&p, &seq, &opts, path, &notes_text, handles, made.rendered, &warnings);
    crate::files::put(app, a, &to_files.notes, text.as_bytes())?;
    if movie {
        let f = to_files.reference.clone().context("reference")?;
        let (w, h) = pn_engine::Engine::fit_size(&seq, 1280, 1280);
        let r = app.call(x, "render", json!({"op": "add", "path": f, "timeline": format!("timeline:{}", seq.id), "overwrite": overwrite, "start": reference == "movie",
            "from": from.unwrap_or(Time::ZERO).secs(), "to": to.unwrap_or_else(|| seq.duration()).secs(),
            "settings": {"codec": "h264", "width": w, "height": h, "bitrate_mbps": 6, "burn_timecode": true}}))?;
        job_id = r.json["job"].clone()
    }
    made.written.iter().filter(|_| !embed).for_each(|f| crate::files::remember(app, f));
    let mut files = vec![path.to_path_buf(), to_files.notes.clone()];
    if reference == "sound" {
        files.extend(to_files.reference.clone())
    }
    let mut o = json!({"files": files, "format": "daw", "timeline": format!("timeline:{}", seq.id), "name": seq.name, "clips": made.heard, "played": made.rendered, "sounds": made.written.len(), "embedded": embed, "handles": handles.secs(), "sample_rate": rate,
        "as_heard": made.stretched.len(), "warnings": warnings.iter().map(|w| w.to_string()).collect::<Vec<_>>()});
    if !embed {
        o["media"] = json!(to_files.media)
    }
    if (!embed || movie) && with_tilde(&path.to_string_lossy()).starts_with('~') {
        o["private"] = json!("the AAF names files by their paths on this Mac, the user's name is in them")
    }
    if !job_id.is_null() {
        (o["job"], o["reference"]) = (job_id, json!(to_files.reference))
    }
    Ok(o.into())
}
/// How often a turnover is made again where what is written is not what is heard; the last time what is still not is given whole as it is heard.
const ROUNDS: usize = 3;
/// What every round of a turnover keeps.
struct Job<'a> {
    p: ProjectRef,
    full: SequenceRef,
    from: Option<Time>,
    to: Option<Time>,
    f0: Time,
    t0: Time,
    handles: Time,
    depth: bwf::Depth,
    rate: u32,
    assets: &'a dyn pn_audio::Assets,
    mine: Arc<dyn pn_audio::Assets>,
    /// Where the pieces are made (beside the AAF: they are moved, not copied, where they lie beside it).
    near: PathBuf,
}
/// A turnover as it is made in one round.
struct Made {
    q: Project,
    sid: Id,
    pieces: HashMap<Id, ix::Piece>,
    /// How the mixer plays the transitions: so they are written.
    crossfades: HashMap<Id, pn_model::crossfade::Cross>,
    /// Where clips are as they are, where what is written is where they are heard (on a sample): said beside.
    exact: HashMap<Id, (Time, Time, Time)>,
    written: Vec<PathBuf>,
    rendered: usize,
    heard: usize,
    /// Stretches given as they are heard: the track, where in the timeline, and what lies there that the document has no place for.
    stretched: Vec<(Id, Time, Time, Vec<String>)>,
    _work: Aside,
}
impl Made {
    fn options(&self, embed: bool) -> ix::AafOptions {
        ix::AafOptions { pieces: self.pieces.clone(), embed, sound_only: true, reference: None, comments: vec![], version: env!("CARGO_PKG_VERSION").into(), heard: self.crossfades.clone(), exact: self.exact.clone() }
    }
}
fn part_of(s: &Sequence, from: Option<Time>, to: Option<Time>) -> Result<SequenceRef> {
    Ok(match (from, to) {
        (None, None) => Arc::new(s.clone()),
        (f, t) => Arc::new(part(s, f.unwrap_or(Time::ZERO), t.unwrap_or_else(|| s.duration()))?.0),
    })
}
/// A folder of its own beside the AAF, gone when it is no more needed.
fn aside_in(near: &Path) -> Result<Aside> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        // (a folder that is there is somebody's, also one of another Mac on the same server)
        let d = near.join(format!(".pounce-turnover-{}-{}", pn_base::output::maker(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        pn_base::ground::file(&d)?;
        match std::fs::create_dir(&d) {
            Ok(()) => return Ok(Aside(d)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(AnyError::new(e).context(format!("cannot make the folder {}", d.display()))),
        }
    }
}
/// The pieces of one round: the sound of every clip, and of what is given as it is heard.
fn make(j: &Job, x: &Ctx, forced: &HashMap<Id, Vec<(Time, Time, String)>>) -> Result<Made> {
    let work = aside_in(&j.near)?;
    let dir = work.0.clone();
    let (p, full, rate) = (&j.p, &j.full, j.rate);
    let samples = |t: Time| t.to_scale(rate as i64);
    let taken = pn_base::output::Taken::Replace;
    let mut pieces: HashMap<Id, ix::Piece> = HashMap::new();
    let mut q = Project::clone(p);
    let mut used: HashSet<String> = HashSet::new();
    let (mut rendered, mut written) = (0usize, vec![]);
    let bits = if j.depth == bwf::Depth::Int24 { 24 } else { 32 };
    let mut whole = Sequence::clone(full);
    // (the clips that end or begin where such a stretch does: no handle there, so that nothing is ramped twice)
    let mut bare: HashSet<(Id, bool)> = HashSet::new();
    let mut stretched = vec![];
    for (ti, t) in full.audio.iter().enumerate().filter(|(_, t)| !t.muted) {
        let more = forced.get(&t.id).map(Vec::as_slice).unwrap_or(&[]);
        for (k, (x0, y0, why)) in stretches(p, t, rate, j.f0, j.t0, more).into_iter().enumerate() {
            ensure!(!(x.cancelled)(), "cancelled");
            let (lo, hi) = (first_at(x0, rate), first_at(y0, rate));
            if hi <= lo {
                continue;
            }
            let (xs, ys) = (Time::from_scale(lo, rate as i64), Time::from_scale(hi, rate as i64));
            let mut name = format!("{} as heard {}.wav", safe(&full.track_label(t.id)), k + 1);
            while !used.insert(name.to_lowercase()) {
                name = format!("_{name}")
            }
            let f = dir.join(&name);
            let down = made_down(bits, &mut |down| {
                let (ap, aq) = heard_alone(p, full, t, down);
                pn_engine::plugins::needed(&ap, &aq)?;
                pn_audio::offline::bounce_wav((&f, taken), &ap, &aq, rate, (lo, hi), bits, j.assets, &mut |_| !(x.cancelled)()).with_context(|| format!("the sound of {} cannot be made", full.track_label(t.id)))
            })?;
            let len = std::fs::metadata(&f)?.len();
            let bytes = (hi - lo) as u64 * 2 * bits as u64 / 8;
            let at = data_at(&f)?;
            ensure!(at + bytes <= len, "{} was not written whole", f.display());
            written.push(f.clone());
            let dur = ys - xs;
            let info = MediaInfo { container: "wav".into(), duration: dur, audio: vec![AudioStream { codec: "pcm".into(), sample_rate: rate, channels: 2, duration: dur, ..Default::default() }], ..Default::default() };
            let m = q.add_media(MediaItem { name: name.clone(), path: f.to_string_lossy().into_owned(), info, ..Default::default() });
            let id = q.new_id();
            let mut c = Clip { id, kind: ClipKind::Media, media: m, name: format!("{} as heard", full.track_label(t.id)), start: xs, dur, ..Default::default() };
            lifted(&mut c, -down);
            pieces.insert(id, ix::Piece { path: f, data: (at, bytes), channels: 2, rate, bits, from: Time::ZERO });
            let tr = Arc::make_mut(&mut whole.audio[ti]);
            put_in(tr, c, &mut bare, &mut || q.new_id());
            stretched.push((t.id, xs, ys, why));
        }
    }
    let seq = part_of(&whole, j.from, j.to)?;
    // (where a part begins and ends the sound goes on in the timeline: nothing begins or ends there, without a handle)
    if j.from.is_some() || j.to.is_some() {
        bare.extend(part(&whole, j.f0, j.t0)?.1)
    }
    let heard: Vec<(&TrackRef, &ClipRef)> = seq.audio.iter().filter(|t| !t.muted).flat_map(|t| t.clips.iter().filter(|c| c.enabled).map(move |c| (t, c))).collect();
    // ---- the sound of every clip
    let mut same: HashMap<(Id, u32, i64, i64), ix::Piece> = HashMap::new();
    let mut s = on_samples(&seq, rate);
    // (transitions as the mixer plays them where the clips are, not where they are heard first: so they are said beside)
    let crossfades: HashMap<Id, pn_model::crossfade::Cross> = seq.audio.iter().flat_map(|t| pn_audio::crossfades(&q, t, rate)).collect();
    let mut exact: HashMap<Id, (Time, Time, Time)> = seq.audio.iter().flat_map(|t| &t.clips).map(|c| (c.id, (c.start, c.dur, c.src_in))).collect();
    let source: HashMap<Id, (Time, Time)> = s.audio.iter().flat_map(|t| &t.clips).map(|c| (c.id, (c.src_in, c.dur))).collect();
    // (what plays nothing is not written: a clip that stands still, or one shorter than a sample)
    let mut silent: HashSet<Id> = HashSet::new();
    for (k, (t, c)) in heard.iter().enumerate() {
        ensure!(!(x.cancelled)(), "cancelled");
        (x.progress)(k as f64 / heard.len() as f64 * 0.8, &c.name);
        if pieces.contains_key(&c.id) {
            continue;
        }
        let (a, b) = (first_at(c.start, rate), first_at(c.end(), rate));
        if b <= a || !pn_model::crossfade::heard(&q, c) {
            silent.insert(c.id);
            continue;
        }
        let label = safe(if c.name.is_empty() { "Sound" } else { file_stem(&c.name) });
        let mut name = format!("{} {:03} {label}.wav", safe(&seq.track_label(t.id)), k + 1);
        while !used.insert(name.to_lowercase()) {
            name = format!("_{name}")
        }
        let f = dir.join(&name);
        let (before, behind) = (bare.contains(&(c.id, true)), bare.contains(&(c.id, false)));
        if !made(p, c) {
            let m = p.media.get(&c.media).context("its recording is gone")?;
            // what lies under dissolves is in the handles, also where the recording has nothing (silence, as it is played); whole frames of them, so
            // that cuts stay on frames
            let frame = seq.rate.frame_dur();
            let (src, dur) = *source.get(&c.id).context("the clip is gone")?;
            let (lead, tail) = under_transitions(t, c);
            let have = material(p, c);
            let n = if before { 0 } else { (j.handles.max(frame).min(src).max(if lead.0 > 0 { lead + frame } else { Time::ZERO }).0 + frame.0 - 1) / frame.0 };
            let first = samples(src - Time(frame.0 * n));
            let last = if behind { samples(src + dur) } else { samples(src + dur + j.handles.max(frame).min(have.1).max(if tail.0 > 0 { tail + frame } else { Time::ZERO })) + 1 };
            let key = (c.media, c.stream, first, last);
            let piece = match same.get(&key) {
                Some(p) => p.clone(),
                None => {
                    let w = bwf::range(m, &[c.stream], rate, (first, last), (&f, taken), j.depth, &mut |_| {
                        ensure!(!(x.cancelled)(), "cancelled");
                        Ok(())
                    })
                    .with_context(|| format!("taking out the sound of {} failed", c.name))?;
                    written.push(w.path.clone());
                    let p = ix::Piece { path: w.path, data: w.data, channels: w.channels, rate: w.rate, bits: w.bits, from: Time::from_scale(w.first, rate as i64) };
                    same.insert(key, p.clone());
                    p
                }
            };
            pieces.insert(c.id, piece);
            continue;
        }
        // as it is played, with what is played under transitions, and as much before and behind as there is
        let frame = seq.rate.frame_dur();
        let (need, have) = (under_transitions(t, c), material(p, c));
        let more = |need: Time, have: Time| {
            let whole = |t: Time, up: bool| Time((t.0 + if up { frame.0 - 1 } else { 0 }) / frame.0 * frame.0);
            if need.0 > 0 { whole(need + frame, true) } else { Time::ZERO }.max(whole(j.handles.min(have), false))
        };
        // (an end without a handle is played on a frame further, so that nothing begins or ends there that does not in the timeline)
        let (lead, tail) = (if before { frame } else { more(need.0, have.0) }, if behind { frame } else { more(need.1, have.1) });
        let (lo, hi) = (first_at(c.start - if before { Time::ZERO } else { lead }, rate), first_at(c.end() + if behind { Time::ZERO } else { tail }, rate));
        let into = a - lo;
        let down = made_down(bits, &mut |down| {
            let (ap, aq) = alone(p, &seq, t, c, (lead, tail), down);
            pn_engine::plugins::needed(&ap, &aq)?;
            pn_audio::offline::bounce_wav((&f, taken), &ap, &aq, rate, (lo, hi), bits, j.assets, &mut |_| !(x.cancelled)()).with_context(|| format!("the sound of {} cannot be made", c.name))
        })?;
        rendered += 1;
        let len = std::fs::metadata(&f)?.len();
        let bytes = (hi - lo) as u64 * 2 * bits as u64 / 8;
        let at = data_at(&f)?;
        ensure!(at + bytes <= len, "{} was not written whole", f.display());
        written.push(f.clone());
        let dur = Time::from_scale(hi - lo, rate as i64);
        let info = MediaInfo { container: "wav".into(), duration: dur, audio: vec![AudioStream { codec: "pcm".into(), sample_rate: rate, channels: 2, duration: dur, ..Default::default() }], ..Default::default() };
        let m = q.add_media(MediaItem { name: name.clone(), path: f.to_string_lossy().into_owned(), info, ..Default::default() });
        let x = s.track_mut(t.id).and_then(|t| t.index_of(c.id).map(|i| Arc::make_mut(&mut t.clips[i]))).context("the clip is gone")?;
        *x = Clip { kind: ClipKind::Media, media: m, sequence: 0, stream: 0, src_in: Time::from_scale(into, rate as i64), speed: 1.0, reverse: false, freeze: false, remap: vec![], channel_mode: 0, channel_order: vec![], ..x.clone() };
        lifted(x, -down);
        // (its piece begins at sample `lo`: where the clip is, its source is that far into it)
        exact.insert(c.id, (c.start, c.dur, c.start - Time::from_scale(lo, rate as i64)));
        pieces.insert(c.id, ix::Piece { path: f, data: (at, bytes), channels: 2, rate, bits, from: Time::ZERO });
    }
    for t in &mut s.audio {
        if t.clips.iter().any(|c| silent.contains(&c.id)) {
            Arc::make_mut(t).clips.retain(|c| !silent.contains(&c.id))
        }
    }
    let sid = s.id;
    q.sequences.insert(sid, Arc::new(s));
    exact.retain(|id, _| pieces.contains_key(id));
    Ok(Made { q, sid, pieces, crossfades, exact, written, rendered, heard: heard.len(), stretched, _work: work })
}
/// The pieces of the last round where they lie beside the AAF, and what names them.
fn settle(app: &App, a: &Args, m: &mut Made, to: &Path) -> Result<()> {
    let mut moved: HashMap<PathBuf, PathBuf> = HashMap::new();
    for f in &m.written {
        let n = to.join(f.file_name().context("a piece without a name")?);
        crate::files::put_from(app, a, f, &n)?;
        moved.insert(f.clone(), n);
    }
    for p in m.pieces.values_mut() {
        if let Some(n) = moved.get(&p.path) {
            p.path = n.clone()
        }
    }
    let own: Vec<(Id, PathBuf)> = m.q.media.iter().filter_map(|(id, x)| moved.get(Path::new(&x.path)).map(|n| (*id, n.clone()))).collect();
    for (id, n) in own {
        let mut x = MediaItem::clone(&m.q.media[&id]);
        x.path = n.to_string_lossy().into_owned();
        m.q.media.insert(id, Arc::new(x));
    }
    m.written = m.written.iter().filter_map(|f| moved.get(f).cloned()).collect();
    Ok(())
}
/// The least that is heard: a few steps of the 24 bits that the pieces have (what is left of a turnover that nulls lies far below it, `turnovers`).
const FLOOR: f32 = 1.0 / 1_048_576.0;
/// What a turnover plays, its document read back as it is written (sound beside it), against what the timeline plays, track by track: where they are
/// not the same, as stretches of the timeline (a frame more on either side).
fn check(j: &Job, x: &Ctx, m: &Made) -> Result<Vec<(Id, Time, Time)>> {
    let rate = j.rate;
    let mut b = std::io::Cursor::new(Vec::new());
    ix::export_aaf(&mut b, &m.q, m.sid, &m.options(false))?;
    let probe = |f: &Path| pn_media::probe(f);
    let mut back = Project::default();
    let r = ix::import(&mut back, b.get_ref(), "aaf", &ix::ImportOptions { probe: Some(&probe), ..Default::default() })?;
    let back = Arc::new(back);
    let bs = back.seq(*r.sequences.first().context("the turnover, read back, has no timeline")?).context("the turnover, read back, has no timeline")?.clone();
    let ours: Vec<TrackRef> = m.q.seq(m.sid).context("timeline")?.audio.iter().filter(|t| !t.muted).cloned().collect();
    let fresh: Arc<dyn pn_audio::Assets> = Arc::new(pn_audio::MediaAssets::default());
    let (lo, hi) = (first_at(j.f0, rate), first_at(j.t0, rate));
    let frame = j.full.rate.frame_dur();
    let mut bad = vec![];
    for (k, t) in ours.iter().enumerate() {
        let Some(orig) = j.full.audio.iter().find(|o| o.id == t.id) else { continue };
        let Some(their) = bs.audio.get(k) else {
            bad.push((t.id, j.f0, j.t0));
            continue;
        };
        let (wp, ws) = one_track(&j.p, &j.full, orig, true);
        let (gp, gs) = one_track(&back, &bs, their, false);
        let mut want = pn_audio::OfflineMix::new(&wp, &ws, rate, j.mine.clone());
        let mut got = pn_audio::OfflineMix::new(&gp, &gs, rate, fresh.clone());
        let n = rate as usize;
        let (mut wa, mut ga) = (vec![0f32; n * 2], vec![0f32; n * 2]);
        // stretches of samples whose blocks of a hundredth of a second differ
        let step = (rate as i64 / 100).max(1);
        let mut runs: Vec<(i64, i64)> = vec![];
        let mut at = lo;
        while at < hi {
            ensure!(!(x.cancelled)(), "cancelled");
            let k = ((hi - at) as usize).min(n);
            want.render(at, &mut wa[..k * 2])?;
            got.render(at - lo, &mut ga[..k * 2])?;
            let mut i = 0i64;
            while i < k as i64 {
                let e = (i + step).min(k as i64);
                let off = wa[i as usize * 2..e as usize * 2].iter().zip(&ga[i as usize * 2..e as usize * 2]).any(|(p, q)| (p - q).abs() > FLOOR || p.is_nan() != q.is_nan());
                if off {
                    match runs.last_mut() {
                        Some(r) if r.1 >= at + i => r.1 = at + e,
                        _ => runs.push((at + i, at + e)),
                    }
                }
                i = e
            }
            at += k as i64
        }
        let tm = |n: i64| Time::from_scale(n, rate as i64);
        bad.extend(runs.into_iter().map(|(a, b)| (t.id, (tm(a) - frame).max(j.f0), (tm(b) + frame).min(j.t0))));
    }
    Ok(bad)
}
/// A track alone, as a timeline of its own: its clips and how it reads their channels; of the timeline the fader where it stands still (the levels of the
/// clips of an AAF have it).
fn one_track(p: &ProjectRef, s: &Sequence, t: &Track, fader: bool) -> (ProjectRef, SequenceRef) {
    let mut audio = ParamSet::default();
    let ts = schemas::track_audio();
    if fader && !t.audio.animated("volume") {
        let _ = audio.set_f(ts, "volume", t.audio.float(ts, "volume", Time::ZERO));
    }
    let k = Track { id: t.id, kind: TrackKind::Audio, clips: t.clips.clone(), audio, feed: pn_model::mixing::Feed { format: t.feed.format, ..Default::default() }, ..Default::default() };
    let q = Sequence { id: s.id, rate: s.rate, width: s.width, height: s.height, sample_rate: s.sample_rate, audio: vec![Arc::new(k)], ..Default::default() };
    (p.clone(), Arc::new(q))
}
/// What standard AAF has no place for, of the sound of a track, as a reader of it plays it: fades and transitions of another curve than equal power, and
/// dissolves over one sound that goes on (they go straight). Each with what it is.
fn unsayable(p: &Project, t: &Track, rate: u32) -> Vec<(Time, Time, String)> {
    use pn_audio::FadeCurve;
    let s = schemas::clip_audio();
    let name = |c: FadeCurve| match c {
        FadeCurve::Linear => "linear",
        FadeCurve::EqualPower => "equal power",
        FadeCurve::SCurve => "s-curve",
        FadeCurve::Exponential => "exponential",
        FadeCurve::Logarithmic => "logarithmic",
    };
    let cross: HashMap<Id, pn_model::crossfade::Cross> = pn_audio::crossfades(p, t, rate).into_iter().collect();
    let c = &t.clips;
    let one = |k: usize| k > 0 && pn_model::crossfade::one(p, &c[k - 1], &c[k], rate);
    let mut v = vec![];
    for (i, k) in c.iter().enumerate().filter(|(_, k)| pn_model::crossfade::heard(p, k)) {
        let curve = |idx: usize| FadeCurve::from_index(k.audio.i(s, idx, k.key_origin));
        if k.fade_in.0 > 0 && curve(schemas::ca::FADE_IN_CURVE) != FadeCurve::EqualPower {
            let (a, n) = k.fade_in_run();
            v.push((a, a + n, format!("a fade in of {}", name(curve(schemas::ca::FADE_IN_CURVE)))))
        }
        if k.fade_out.0 > 0 && curve(schemas::ca::FADE_OUT_CURVE) != FadeCurve::EqualPower {
            let (b, n) = k.fade_out_run();
            v.push((b - n, b, format!("a fade out of {}", name(curve(schemas::ca::FADE_OUT_CURVE)))))
        }
        // (a fade over a cut is one fade of two clips: a document has fades of one clip each)
        if k.fade_in.0 > 0 && k.fade_in_part != Default::default() {
            let (a, n) = k.fade_in_run();
            v.push((a, a + n, "a fade in over a cut".into()))
        }
        if k.fade_out.0 > 0 && k.fade_out_part != Default::default() {
            let (b, n) = k.fade_out_run();
            v.push((b - n, b, "a fade out over a cut".into()))
        }
        if let Some(h) = k.head.as_ref().filter(|h| h.dur.0 > 0 && !h.off) {
            let curve = pn_audio::transition_curve(h);
            match cross.get(&k.id) {
                Some(x) if x.straight => v.push((k.start - x.before, k.start + x.after, "a dissolve over one sound that goes on (straight)".into())),
                Some(x) if curve != FadeCurve::EqualPower => v.push((k.start - x.before, k.start + x.after, format!("a dissolve of {}", name(curve)))),
                None if curve != FadeCurve::EqualPower && i.checked_sub(1).is_none_or(|l| c[l].end() != k.start || !pn_model::crossfade::heard(p, &c[l])) => {
                    let n = pn_model::crossfade::from_nothing(c, i, &one).unwrap_or(h.dur);
                    v.push((k.start, k.start + n, format!("a transition from nothing of {}", name(curve))))
                }
                _ => {}
            }
        }
        if let Some(h) = k.tail.as_ref().filter(|h| h.dur.0 > 0 && !h.off && t.adjacent_next(i).is_none()) {
            let curve = pn_audio::transition_curve(h);
            if curve != FadeCurve::EqualPower {
                v.push((k.end() - h.dur.min(k.dur), k.end(), format!("a transition to nothing of {}", name(curve))))
            }
        }
    }
    v
}
/// What lies in a stretch of a track that a turnover read back does not play as the timeline does: by what it is.
fn what_lies(p: &Project, t: Option<&Track>, a: Time, b: Time) -> String {
    let Some(t) = t else { return "a track".into() };
    let s = schemas::clip_audio();
    let mut v: Vec<&str> = vec![];
    let mut put = |x: &'static str| if !v.contains(&x) { v.push(x) };
    let near: Vec<(usize, &ClipRef)> = t.clips.iter().enumerate().filter(|(_, c)| c.start < b && c.end() > a).collect();
    for &(i, c) in &near {
        let next = t.clips.get(i + 1).filter(|n| n.start == c.end());
        let still = |k: &Clip| !pn_model::crossfade::heard(p, k);
        if still(c) && (c.head.is_some() || next.is_some_and(|n| n.head.is_some())) {
            put("a transition beside a clip that stands still or is off")
        }
        if c.head.as_ref().is_some_and(|h| h.dur > c.dur) || next.and_then(|n| n.head.as_ref()).is_some_and(|h| h.dur > c.dur) {
            put("transitions longer than a clip")
        }
        if c.head.is_some() && next.is_some_and(|n| n.head.is_some()) {
            put("transitions that meet inside a clip")
        }
        if c.audio.animated("volume") {
            put("volume keys")
        }
        if c.audio.animated("pan") || c.audio.float(s, "pan", Time::ZERO).abs() > 1e-3 {
            put("a pan")
        }
        if c.fade_in.0 > 0 || c.fade_out.0 > 0 {
            put("fades")
        }
        if c.speed != 1.0 || c.reverse || c.remap.len() > 1 {
            put("another speed")
        }
        if c.kind != ClipKind::Media {
            put("what is made of several")
        }
        if c.channel_mode != 0 || !c.channel_order.is_empty() {
            put("routed channels")
        }
    }
    if v.is_empty() {
        "what the document, read back, does not play so".into()
    } else {
        format!("what the document has no place for: {}", v.join(", "))
    }
}
/// Stretches of a track that a document has no place for, from where nothing ramps to where nothing ramps (or the ends of the part), with what lies
/// there: where dissolves meet inside a clip that is shorter than both (three sounds at once), where a part begins or ends while something fades, and what
/// is asked (`more`).
fn stretches(p: &Project, t: &Track, rate: u32, from: Time, to: Time, more: &[(Time, Time, String)]) -> Vec<(Time, Time, Vec<String>)> {
    let cross: HashMap<Id, pn_model::crossfade::Cross> = pn_audio::crossfades(p, t, rate).into_iter().collect();
    let c = &t.clips;
    // where something ramps: dissolves, transitions from and to nothing, fades
    let mut ramps: Vec<(Time, Time)> = vec![];
    for (i, k) in c.iter().enumerate().filter(|(_, k)| k.enabled) {
        if let Some(x) = cross.get(&k.id) {
            ramps.push((k.start - x.before, k.start + x.after))
        } else if let Some(h) = k.head.as_ref().filter(|h| h.dur.0 > 0 && !h.off) {
            ramps.push((k.start, k.start + h.dur))
        }
        if let Some(h) = k.tail.as_ref().filter(|h| h.dur.0 > 0 && !h.off && t.adjacent_next(i).is_none()) {
            ramps.push((k.end() - h.dur, k.end()))
        }
        if k.fade_in.0 > 0 {
            let (a, n) = k.fade_in_run();
            ramps.push((a, a + n))
        }
        if k.fade_out.0 > 0 {
            let (b, n) = k.fade_out_run();
            ramps.push((b - n, b))
        }
    }
    let mut out: Vec<(Time, Time, String)> = vec![];
    // three at once
    for i in 1..c.len() {
        let (Some(h), Some(n)) = (cross.get(&c[i].id), c.get(i + 1).and_then(|n| cross.get(&n.id))) else { continue };
        if h.after + n.before > c[i].dur {
            out.push((c[i].start - h.before, c[i + 1].start + n.after, "two dissolves that meet inside a clip shorter than both".into()))
        }
    }
    // the ends of the part
    if ramps.iter().any(|r| r.0 < from && from < r.1) {
        out.push((from, from, "the beginning of the part lies in a dissolve or fade".into()))
    }
    if ramps.iter().any(|r| r.0 < to && to < r.1) {
        out.push((to, to, "the end of the part lies in a dissolve or fade".into()))
    }
    out.extend(more.iter().filter(|m| m.1 > from && m.0 < to || m.0 == m.1).cloned());
    // as far as something ramps on either side, and a tenth of a second at least (no piece of a few samples)
    let least = Time::SECOND / 10;
    let mut v: Vec<(Time, Time, String)> = out
        .into_iter()
        .map(|(mut a, mut b, why)| {
            for _ in 0..2 {
                while let Some(r) = ramps.iter().find(|r| r.0 < a && a < r.1 && a > from) {
                    a = r.0.max(from)
                }
                while let Some(r) = ramps.iter().find(|r| r.0 < b && b < r.1 && b < to) {
                    b = r.1.min(to)
                }
                if b - a < least {
                    let more = least - (b - a);
                    (a, b) = ((a - more).max(from), (b + more).min(to))
                }
                // (what is left of a clip beside it is a tenth of a second at least, or it goes into it)
                if let Some(k) = c.iter().find(|k| k.start < a && a < k.start + least && a - k.start < least && k.start >= from) {
                    a = k.start
                }
                if let Some(k) = c.iter().find(|k| k.end() > b && k.end() - b < least && k.end() <= to) {
                    b = k.end()
                }
            }
            while let Some(r) = ramps.iter().find(|r| r.0 < a && a < r.1 && a > from) {
                a = r.0.max(from)
            }
            while let Some(r) = ramps.iter().find(|r| r.0 < b && b < r.1 && b < to) {
                b = r.1.min(to)
            }
            (a.max(from), b.min(to), why)
        })
        .filter(|(a, b, _)| b > a)
        .collect();
    v.sort_by_key(|x| (x.0, x.1));
    let mut merged: Vec<(Time, Time, Vec<String>)> = vec![];
    for (a, b, why) in v {
        match merged.last_mut() {
            // (nothing of a few samples between two of them)
            Some(l) if a <= l.1 + least => {
                l.1 = l.1.max(b);
                if !l.2.contains(&why) {
                    l.2.push(why)
                }
            }
            _ => merged.push((a, b, vec![why])),
        }
    }
    merged
}
/// What a track plays by its clips alone (their levels, fades and transitions; not the track's), as a timeline of one track: all of them, as how far a
/// transition reaches and what is heard as one can depend on clips far away.
fn heard_alone(p: &ProjectRef, s: &Sequence, t: &Track, down: f32) -> (ProjectRef, SequenceRef) {
    let t = Track { id: t.id, kind: TrackKind::Audio, clips: t.clips.clone(), audio: fader(down), feed: pn_model::mixing::Feed { format: t.feed.format, ..Default::default() }, ..Default::default() };
    let q = Sequence { id: s.id, rate: s.rate, width: s.width, height: s.height, sample_rate: s.sample_rate, audio: vec![Arc::new(t)], ..Default::default() };
    (p.clone(), Arc::new(q))
}
/// A stretch in its place on a track: what lies under it goes, what reaches into it ends or begins there, without a transition.
fn put_in(t: &mut Track, s: Clip, bare: &mut HashSet<(Id, bool)>, new_id: &mut dyn FnMut() -> Id) {
    let (a, b) = (s.start, s.end());
    let mut out: Vec<ClipRef> = vec![];
    for c in &t.clips {
        if c.end() <= a || c.start >= b {
            out.push(c.clone());
            continue;
        }
        if c.start < a {
            let mut l = (**c).clone();
            let cut = l.end() - a;
            if l.reverse && l.remap.is_empty() && !l.freeze {
                l.src_in += cut.mul_f64(l.speed)
            }
            (l.dur, l.tail, l.fade_out) = (a - l.start, None, Time::ZERO);
            bare.insert((l.id, false));
            out.push(Arc::new(l));
        }
        if c.end() > b {
            let mut r = (**c).clone();
            let cut = b - r.start;
            let src = r.source_time(b);
            (r.start, r.dur, r.key_origin, r.head, r.fade_in) = (b, r.dur - cut, r.key_origin + cut, None, Time::ZERO);
            if !r.reverse && r.remap.is_empty() && !r.freeze {
                r.src_in = src
            }
            if c.start < a {
                r.id = new_id()
            }
            bare.insert((r.id, true));
            out.push(Arc::new(r));
        }
    }
    out.push(Arc::new(s));
    out.sort_by_key(|c| c.start);
    t.clips = out;
}
/// A part of a timeline, at its beginning; the clips that it cuts, and at which end.
fn part(s: &Sequence, from: Time, to: Time) -> Result<(Sequence, Vec<(Id, bool)>)> {
    ensure!(to > from, "the range is empty");
    let mut cuts = vec![];
    let mut q = s.clone();
    q.start_tc += from;
    for (k, t) in q.audio.iter_mut().chain(q.video.iter_mut()).chain(q.subs.iter_mut()).enumerate() {
        let sound = k < s.audio.len();
        let t = Arc::make_mut(t);
        t.clips.retain(|c| c.start < to && c.end() > from);
        for c in &mut t.clips {
            let x = Arc::make_mut(c);
            let cut = (from - x.start).max(Time::ZERO);
            if cut.0 > 0 {
                let src = x.source_time(x.start + cut);
                (x.start, x.dur, x.key_origin, x.head, x.fade_in) = (x.start + cut, x.dur - cut, x.key_origin + cut, None, Time::ZERO);
                if !x.reverse && x.remap.is_empty() && !x.freeze {
                    x.src_in = src
                }
                if sound {
                    cuts.push((x.id, true))
                }
            }
            if x.end() > to {
                let end = x.end() - to;
                if x.reverse {
                    x.src_in += end.mul_f64(x.speed)
                }
                x.dur = x.dur - end;
                (x.tail, x.fade_out) = (None, Time::ZERO);
                if sound {
                    cuts.push((x.id, false))
                }
            }
            x.start = x.start - from
        }
    }
    q.markers.retain(|m| m.t >= from && m.t < to);
    q.markers.iter_mut().for_each(|m| m.t = m.t - from);
    Ok((q, cuts))
}
/// A file that is written where it is asked for, before it has its name.
struct At {
    o: pn_base::output::Output,
    at: u64,
    end: u64,
}
impl std::io::Write for At {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.o.write_all_at(b, self.at)?;
        self.at += b.len() as u64;
        self.end = self.end.max(self.at);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl std::io::Seek for At {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom::*;
        let x = match to {
            Start(n) => n as i64,
            End(n) => self.end as i64 + n,
            Current(n) => self.at as i64 + n,
        };
        self.at = u64::try_from(x).map_err(|_| std::io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}
/// Where the samples of a WAVE file begin.
fn data_at(f: &Path) -> Result<u64> {
    let mut h = vec![0u8; 4096];
    let n = std::io::Read::read(&mut std::fs::File::open(f)?, &mut h)?;
    let mut at = 12;
    while at + 8 <= n {
        let len = u32::from_le_bytes(h[at + 4..at + 8].try_into()?) as usize;
        if &h[at..at + 4] == b"data" {
            return Ok(at as u64 + 8);
        }
        at += 8 + len + len % 2
    }
    bail!("{} is no WAVE file", f.display())
}
/// The notes of a session, as text.
#[allow(clippy::too_many_arguments)]
fn session(p: &Project, s: &Sequence, o: &ix::AafOptions, aaf: &Path, notes: &str, handles: Time, rendered: usize, warnings: &[ix::Warning]) -> String {
    let at = |t: Time| args_tc(s, t);
    let mut v = vec![
        format!("Session notes: {}", s.name),
        format!("Project: {}", p.name),
        format!("AAF: {}", file_name(&aaf.to_string_lossy())),
        format!("Frame rate: {}{}", s.rate, if s.drop_frame { " drop frame" } else { "" }),
        format!("Start: {}   Length: {}", at(Time::ZERO), s.rate.timecode(s.rate.to_frame_round(s.duration()), s.drop_frame)),
        format!("Sample rate: {} Hz   Sound: {}   Handles: {} s", s.sample_rate, if o.embed { "inside of the AAF" } else { "beside the AAF, Broadcast Wave" }, handles.secs()),
    ];
    if let Some((name, ..)) = &o.reference {
        v.push(format!("Reference: {name}"))
    }
    if rendered > 0 {
        v.push(format!("{rendered} clips at another speed, or made of several, are as they are played"))
    }
    if !notes.is_empty() {
        v.extend([String::new(), "Notes".into(), notes.into()])
    }
    for (i, t) in s.audio.iter().enumerate() {
        let name = if t.name.is_empty() { format!("A{}", i + 1) } else { t.name.clone() };
        v.extend([String::new(), format!("Track {name}{}", if t.muted { " (muted, not in the AAF)" } else { "" })]);
        for (k, c) in t.clips.iter().filter(|c| c.enabled).enumerate() {
            let m = p.media.get(&c.media);
            let src = m.and_then(|m| Some((m, m.info.start_tc?, m.info.tc_rate.or(m.info.video.first().map(|v| v.rate))?))).map(|(m, t, r)| format!("   source {} {}", r.timecode(t + r.to_frame_round(c.src_in), m.info.drop_frame), m.field("reel"))).unwrap_or_default();
            let file = m.map(|m| file_name(&m.path).to_string()).unwrap_or_else(|| "made of several".into());
            v.push(format!("{:>4}  {}  {}  {}   {file}{}", k + 1, at(c.start), at(c.end()), c.name, src.trim_end()))
        }
    }
    if !s.markers.is_empty() {
        v.extend([String::new(), "Markers".into()]);
        v.extend(s.markers.iter().map(|m| format!("{}  {}{}", at(m.t), m.name, if m.note.is_empty() { String::new() } else { format!(": {}", m.note) })))
    }
    if !warnings.is_empty() {
        v.extend([String::new(), "Not as in the timeline".into()]);
        v.extend(warnings.iter().map(|w| w.to_string()))
    }
    v.push(String::new());
    v.join("\n")
}
fn args_tc(s: &Sequence, t: Time) -> String {
    tc(s, t)
}
