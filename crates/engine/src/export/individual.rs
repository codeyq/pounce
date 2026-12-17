//! One file for every clip: source names, handles, the size and rate of the source or of the timeline.
use super::*;
use crate::burnin;

/// A clip of the range as a job of its own.
pub struct Part {
    pub clip: Id,
    /// File name without extension; unique among the parts.
    pub name: String,
    /// Frames before and after the clip that its source has.
    pub handles: (i64, i64),
    /// And those that it has not, as nobody has looked at them and somebody in the clip is covered.
    pub less: (i64, i64),
    pub seq: Sequence,
}
/// What an individual render writes: the clips of files on tracks that are seen, in the order of their beginnings. Clips that lie partly in the
/// range are whole, so that the files are what the timeline uses.
pub fn parts(p: &Project, seq: &Sequence, range: (i64, i64), s: &ExportSettings, pattern: &str) -> Vec<Part> {
    let (a, b) = (seq.rate.from_frame(range.0), seq.rate.from_frame(range.1));
    let solo = seq.video.iter().any(|t| t.solo);
    let mut list: Vec<(&Track, &Arc<Clip>)> = seq
        .video
        .iter()
        .filter(|t| !t.muted && (!solo || t.solo))
        .flat_map(|t| t.clips.iter().map(move |c| (&**t, c)))
        .filter(|(_, c)| c.enabled && c.start < b && c.end() > a && matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam))
        .collect();
    list.sort_by_key(|x| (x.1.start, x.1.id));
    let of_a_take: Vec<&str> = crate::naming::OF_A_TAKE.into_iter().chain(crate::naming::fields(p)).collect();
    let mut taken = std::collections::HashSet::new();
    let mut out = vec![];
    for (i, (t, c)) in list.iter().enumerate() {
        let m = p.media.get(&c.media);
        let v = m.and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first()));
        let base = match m {
            Some(m) => file_stem(&m.name).to_string(),
            None => c.name.clone(),
        };
        let fill = |x: &str| {
            let n = i as i64 + 1;
            let mut x = x.replace("{clip}", if c.name.is_empty() { &base } else { &c.name }).replace("{source}", &base).replace("{n}", &format!("{n:03}"));
            for w in &of_a_take {
                x = x.replace(&format!("{{{w}}}"), m.map_or("", |m| crate::naming::said(m, w)));
            }
            x
        };
        let filled = fill(pattern);
        let name = clean(if filled != pattern && !filled.trim().is_empty() { &filled } else { &base });
        let mut unique = name.clone();
        let mut k = 2;
        // volumes may not tell upper from lower case
        while !taken.insert(unique.to_lowercase()) {
            unique = format!("{name} {k}");
            k += 1;
        }
        let nested = p.seq(c.sequence).filter(|_| c.kind == ClipKind::Compound);
        let (rate, w, h) = match (v.filter(|v| s.source_size && v.rate.fps() > 0.0 && !m.is_some_and(|m| m.info.is_still())), nested.filter(|_| s.source_size)) {
            (Some(v), _) => (v.rate, v.width & !1, v.height & !1),
            (None, Some(q)) => (q.rate, q.width & !1, q.height & !1),
            _ => (seq.rate, seq.width, seq.height),
        };
        let there = reach(p, t, c, rate, s.handles as i64);
        // (of a covered clip as far as somebody looked at it: who is seen beyond that nobody knows)
        let handles = pn_model::looked::beyond(p, c, rate, there);
        let mut one = (***c).clone();
        // transitions belong to the timeline
        (one.head, one.tail) = (None, None);
        one.set_fade_in(Time::ZERO);
        one.set_fade_out(Time::ZERO);
        let (before, after) = (rate.from_frame(handles.0), rate.from_frame(handles.1));
        if before > Time::ZERO || after > Time::ZERO {
            one.src_in = one.src_in - if one.reverse { after } else { before }.mul_f64(one.speed.abs());
            one.key_origin = one.key_origin - before;
        }
        // (a timeline at another rate ends inside of a frame of this one: its file ends with it)
        let whole = match nested.filter(|_| s.source_size && one.speed == 1.0 && !one.reverse) {
            Some(q) => one.dur.min(q.duration() - one.src_in),
            None => one.dur,
        };
        let dur = rate.snap(whole + before + after).max(rate.frame_dur());
        (one.start, one.dur) = (Time::ZERO, dur);
        let mut r = Sequence {
            name: unique.clone(),
            rate,
            width: w.max(16),
            height: h.max(16),
            sample_rate: seq.sample_rate,
            video: vec![Arc::new(Track { clips: vec![Arc::new(one.clone())], ..(**t).clone() })],
            ..Default::default()
        };
        // its timecode is that of the source
        if let Some((m, tc)) = m.and_then(|m| Some((m, m.info.start_tc?))) {
            let of = m.info.tc_rate.unwrap_or(rate);
            r.start_tc = rate.snap(of.from_frame(tc) + one.src_in.max(Time::ZERO));
            r.drop_frame = m.info.drop_frame && rate == of;
        }
        if let Some(q) = nested.filter(|q| q.start_tc != Time::ZERO) {
            r.start_tc = rate.snap(q.start_tc + one.src_in.max(Time::ZERO));
            r.drop_frame = q.drop_frame && rate == q.rate;
        }
        // the sound that is linked to it
        for at in seq.audio.iter() {
            let mine: Vec<Arc<Clip>> = at
                .clips
                .iter()
                .filter(|x| x.enabled && x.link != 0 && x.link == c.link && x.start < c.end() && x.end() > c.start)
                .map(|x| {
                    let mut y = (**x).clone();
                    (y.head, y.tail) = (None, None);
                    // as it lies to the picture; handles of the sound only where it begins and ends with it
                    let lag = x.start - c.start;
                    if x.start == c.start && x.end() == c.end() && x.speed == c.speed && !x.reverse {
                        y.src_in = y.src_in - before.mul_f64(x.speed.abs());
                        y.key_origin = y.key_origin - before;
                        (y.start, y.dur) = (Time::ZERO, dur);
                    } else {
                        y.start = lag + before;
                        if y.start < Time::ZERO {
                            let cut = Time::ZERO - y.start;
                            y.src_in = y.src_in + cut.mul_f64(x.speed.abs());
                            (y.start, y.dur) = (Time::ZERO, y.dur - cut);
                        }
                        y.dur = y.dur.min(dur - y.start);
                    }
                    Arc::new(y)
                })
                .filter(|y| y.dur > Time::ZERO)
                .collect();
            if !mine.is_empty() {
                r.audio.push(Arc::new(Track { clips: mine, ..(**at).clone() }));
            }
        }
        out.push(Part { clip: c.id, name: unique, handles, less: (there.0 - handles.0, there.1 - handles.1), seq: r });
    }
    out
}
fn clean(s: &str) -> String {
    let s: String = s.trim().chars().map(|c| if matches!(c, '/' | ':' | '\\' | '\0') || c.is_control() { '_' } else { c }).collect();
    let s = s.trim_start_matches('.').trim().to_string();
    if s.is_empty() { "clip".into() } else { s }
}
/// Frames of handles that the source of a clip has, at most `want` on each side. Clips whose speed changes have none.
fn reach(p: &Project, t: &Track, c: &Clip, rate: FrameRate, want: i64) -> (i64, i64) {
    if want <= 0 || c.freeze || !c.remap.is_empty() || c.kind != ClipKind::Media || c.speed == 0.0 {
        return (0, 0);
    }
    let Some(m) = p.media.get(&c.media).filter(|m| !m.info.is_still()) else { return (0, 0) };
    let end = m.info.video.get(c.stream as usize).map_or(m.info.duration, |v| v.duration);
    let _ = t;
    let len = c.dur.mul_f64(c.speed.abs());
    let frames = |x: Time| rate.to_frame(x.max(Time::ZERO).mul_f64(1.0 / c.speed.abs())).min(want);
    // before the first and after the last frame that is used, in the order of the source
    let (low, high) = (frames(c.src_in), frames(end - c.src_in - len));
    if c.reverse { (high, low) } else { (low, high) }
}
impl Exporter {
    /// Renders every part; `path` gives the folder and the extension, its name the pattern.
    pub(super) fn individual(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        agreed: &Agreed,
    ) -> Result<(u64, PathBuf)> {
        let ext = file_ext(&path.to_string_lossy());
        let dir = path.parent().context("the files need a folder")?;
        let list = parts(p, seq, range, s, file_stem(&path.to_string_lossy()));
        ensure!(!list.is_empty(), "there are no clips of files in this range");
        // every one of the names, before the first is written
        for (q, to) in list.iter().filter(|_| agreed.0.is_some()).map(|q| (q, dir.join(format!("{}.{ext}", q.name)))) {
            if let Some(why) = pn_model::guard::never(p, &to) {
                bail!("cannot write {}: {why}; choose another place", to.display())
            }
            if let Some(x) = original_at(&to, s.kind, (0, q.seq.frame_count())) {
                return Err(untouchable(x));
            }
        }
        let one = ExportSettings { mode: Mode::Single, rate: None, ..s.clone() };
        let count = |q: &Part| q.seq.frame_count().max(1);
        let total: i64 = list.iter().map(count).sum();
        let (mut size, mut done, mut last) = (0, 0, dir.to_path_buf());
        for q in list {
            ctl.check()?;
            let (proj, part) = with_part(p, &q);
            let n = part.frame_count();
            let to = dir.join(format!("{}.{ext}", q.name));
            rep.base(done, total);
            let (bytes, at) = self.one(&proj, &part, (0, n), &one, &to, ctl, rep, &agreed.part(&to, one.kind, (0, n)))?;
            size += bytes;
            done += n;
            if at != to {
                let text = format!("{} could not be used; saved as {}", to.display(), at.display());
                rep.warn(&[text]);
            }
            rep.update(|st| st.files.push(at.to_string_lossy().into_owned()));
            last = at;
        }
        rep.base(0, total);
        Ok((size, last))
    }
}
/// The project with a part as a timeline.
fn with_part(p: &ProjectRef, q: &Part) -> (ProjectRef, SequenceRef) {
    let mut proj = (**p).clone();
    let mut s = q.seq.clone();
    for t in s.video.iter_mut().chain(&mut s.audio) {
        Arc::make_mut(t).id = proj.new_id();
        for c in &mut Arc::make_mut(t).clips {
            Arc::make_mut(c).id = proj.new_id();
        }
    }
    let id = proj.add_sequence(s);
    let s = proj.seq(id).cloned().unwrap_or_default();
    (Arc::new(proj), s)
}
/// Words in a burned-in text that the settings cannot fill, files that cannot be read.
pub(crate) fn burn_problems(s: &ExportSettings) -> Vec<String> {
    burnin::problems(s)
}
