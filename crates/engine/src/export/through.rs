//! A movie that takes over what nothing has changed (out-smart-copy), and pictures that go into a movie that is there (out-patch).
//!
//! What can be taken over is found in two steps. The timeline says where nothing but one recording is seen, as it is: one clip, at its own speed, size and
//! rate, without effects, grade, transitions, titles, burn-ins. Then it is proved by sight: pictures of it are rendered as the movie would have them, and are
//! the code values of the recording, or it is encoded like everything else.
use super::*;
use pn_media::{Copyable, WriterSettings};

/// Frames of the movie: from `at` on so many, taken from a recording (its first frame there), or made.
#[derive(Clone)]
pub(super) struct Run {
    pub at: i64,
    pub n: i64,
    pub of: Option<(Arc<Copyable>, usize)>,
}
/// How far the code values that a render writes may be from those of the recording, parts of the range: of brightness the mean and what all but one in a
/// hundred and in a thousand are within, and of colour (in squares of sixteen points: colours that are stored for two points are seen in both, and bleed over
/// the edge of a square) the mean and what nine of ten are within.
const NEAR: ([f32; 3], [f32; 2]) = ([0.0015, 0.008, 0.03], [0.008, 0.03]);
/// So many points of a picture may be a little (in codes of 8 bits) beyond the range that the movie holds, as coding leaves them.
const BEYOND: (usize, f32) = (16, 10.0);
/// Pictures of every stretch whose code values are held against those that a render writes.
const PROVED: usize = 7;

/// Nothing of the settings changes a picture but what is looked at for itself: how the picture is made (`Exporter::opts`, `Framing`: the plans of the frames), its
/// size, rate, colours, levels and pixels (`runs`), and how it is coded (which a copy is already). Everything else is what it is by itself, or nothing is copied:
/// a setting that is new is of the second kind until somebody has written it here.
fn neutral(s: &ExportSettings) -> Option<String> {
    let n = ExportSettings {
        // of the file, its sound and what is said of it
        kind: s.kind,
        audio: s.audio,
        audio_bitrate_kbps: s.audio_bitrate_kbps,
        audio_channels: s.audio_channels,
        rate_change: s.rate_change,
        sample_rate: s.sample_rate,
        audio_tracks: s.audio_tracks,
        audio_languages: s.audio_languages.clone(),
        audio_file: s.audio_file,
        audio_of: s.audio_of.clone(),
        loudness_lufs: s.loudness_lufs,
        true_peak: s.true_peak,
        metadata: s.metadata.clone(),
        chapters: s.chapters,
        cover: s.cover.clone(),
        embed_subtitles: s.embed_subtitles,
        embed_as: s.embed_as,
        sidecar: s.sidecar.clone(),
        timecode_track: s.timecode_track,
        faststart: s.faststart,
        max_cll: s.max_cll,
        max_fall: s.max_fall,
        master_max: s.master_max,
        master_min: s.master_min,
        master_display: s.master_display,
        // how pictures are coded that are made
        codec: s.codec,
        bitrate_mbps: s.bitrate_mbps,
        quality: s.quality,
        all_intra: s.all_intra,
        gop_secs: s.gop_secs,
        b_frames: s.b_frames,
        rate_control: s.rate_control,
        profile: s.profile,
        level: s.level.clone(),
        best_quality: s.best_quality,
        parallel: s.parallel.clone(),
        two_passes: s.two_passes,
        mxf_pattern: s.mxf_pattern,
        j2k_bits: s.j2k_bits,
        dcp: s.dcp.clone(),
        // what the plan of a frame is made with
        burn_timecode: s.burn_timecode,
        burn_annotations: s.burn_annotations,
        burn_subtitles: s.burn_subtitles,
        burn_track: s.burn_track.clone(),
        burn_top_left: s.burn_top_left.clone(),
        burn_top: s.burn_top.clone(),
        burn_top_right: s.burn_top_right.clone(),
        burn_bottom_left: s.burn_bottom_left.clone(),
        burn_bottom: s.burn_bottom.clone(),
        burn_bottom_right: s.burn_bottom_right.clone(),
        burn_size: s.burn_size,
        burn_project: s.burn_project,
        watermark: s.watermark.clone(),
        watermark_position: s.watermark_position.clone(),
        watermark_size: s.watermark_size,
        watermark_opacity: s.watermark_opacity,
        without_watermark: s.without_watermark,
        bypass_grades: s.bypass_grades,
        use_proxies: s.use_proxies,
        matte_of: s.matte_of.clone(),
        peak_nits: s.peak_nits,
        width: s.width,
        height: s.height,
        fit: s.fit,
        // of whole timelines, before any of this
        grade_version: s.grade_version.clone(),
        roles: s.roles.clone(),
        // looked at below
        rate: s.rate,
        color_space: s.color_space.clone(),
        full_range: s.full_range,
        excursions: s.excursions,
        pixel_aspect: s.pixel_aspect,
        passthrough: s.passthrough,
        dynamic_hdr: s.dynamic_hdr,
        dynamic_hdr_file: s.dynamic_hdr_file.clone(),
        damaged: s.damaged,
        use_kept: s.use_kept,
        // of other kinds of files
        animation: s.animation,
        loops: s.loops,
        colors: s.colors,
        dither: s.dither,
        image_format: s.image_format,
        exr_compression: s.exr_compression,
        exr_float: s.exr_float,
        mode: s.mode,
        handles: s.handles,
        source_size: s.source_size,
        ..Default::default()
    };
    (n != *s).then(|| "a setting of the movie is not known to leave its pictures as they are".into())
}
/// Why nothing of a render can be taken over.
fn never(p: &Project, seq: &Sequence, s: &ExportSettings) -> Option<String> {
    let o = Exporter::opts(p, seq, s);
    let rate = s.rate.unwrap_or(seq.rate);
    let texts = [&s.burn_top_left, &s.burn_top, &s.burn_top_right, &s.burn_bottom_left, &s.burn_bottom, &s.burn_bottom_right];
    let why = match () {
        _ if rate != seq.rate => "the movie has another frame rate than the timeline",
        _ if (o.w, o.h) != (seq.width, seq.height) => "the movie has another size than the timeline",
        _ if s.use_proxies => "proxies are used",
        _ if seq.stereo => "the timeline has both eyes",
        _ if o.key.is_some() => "a matte is written",
        _ if texts.iter().any(|t| !t.is_empty()) || s.burn_timecode || !s.watermark.is_empty() => "texts or a watermark are written over the pictures",
        _ if seq.grade.as_ref().is_some_and(|g| !g.nodes.is_empty()) && !s.bypass_grades => "the timeline has a grade",
        _ if seq.fx.iter().any(|f| f.enabled) || !seq.sizing.is_empty() => "the timeline has effects or a sizing of its own",
        _ if s.tags.is_some() => "the movie says other colours of itself than those it is made in",
        _ => return neutral(s),
    };
    Some(why.into())
}
/// Frames [from, to) of the timeline in which one recording is all that is seen, as it is: from `first` of it on, frame by frame.
struct Stretch {
    from: i64,
    to: i64,
    of: pn_render::recorded::Recorded,
    times: Vec<Time>,
}
impl Exporter {
    /// The plan of every frame says where that is.
    fn stretches(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, ctl: &Ctl) -> Result<Vec<Stretch>> {
        let o = Self::opts(p, seq, s);
        let frame = Framing::new(p, seq, s, o.w, o.h).whole(range)?;
        let mut out: Vec<Stretch> = vec![];
        for f in range.0..range.1 {
            if f % 256 == 0 {
                ctl.check()?
            }
            let t = seq.rate.from_frame(f);
            // (what is burned in is burned into the frames that have it)
            let (fp, fs) = if frame.bare(t) { (p.clone(), seq.clone()) } else { frame.at(t) };
            let Some(r) = Plan::build(&fp, &fs, t, &o).as_recorded() else { continue };
            let same = |l: &&mut Stretch| l.to == f && (l.of.clip, l.of.media, l.of.stream) == (r.clip, r.media, r.stream) && l.of.path == r.path;
            match out.last_mut().filter(same) {
                Some(l) => {
                    l.to = f + 1;
                    l.times.push(r.t)
                }
                None => out.push(Stretch { from: f, to: f + 1, times: vec![r.t], of: r }),
            }
        }
        Ok(out)
    }
    /// What the movie is made of, in order, and for each stretch that is not taken over why.
    fn runs(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, ctl: &Ctl) -> Result<(Vec<Run>, Vec<String>)> {
        let (n, mut why) = (range.1 - range.0, vec![]);
        let all = vec![Run { at: 0, n, of: None }];
        if let Some(w) = never(p, seq, s) {
            return Ok((all, vec![w]));
        }
        let (o, out) = (Self::opts(p, seq, s), space(&s.space(p, seq)));
        let tags = movie_tags(out, s.tags);
        // (a recording that says nothing is read as something, and what that is is proved by its code values)
        let told = |of: u16, movie: u16| of == movie || matches!(of, 0 | 2);
        let mut open: BTreeMap<(Id, u32), std::result::Result<(Arc<Copyable>, Arc<dyn pn_media::VideoSource>), String>> = BTreeMap::new();
        let mut runs: Vec<Run> = vec![];
        let stretches = self.stretches(p, seq, range, s, ctl)?;
        if stretches.is_empty() {
            why.push("nowhere is one recording all that is seen, with nothing done to it".into())
        }
        // of what is seen from where to where (the frames of its clips): the recording, and its first picture
        struct Found {
            from: i64,
            to: i64,
            /// Where its clips begin, beside the first.
            cuts: Vec<i64>,
            c: Arc<Copyable>,
            src: Arc<dyn pn_media::VideoSource>,
            first: usize,
            name: String,
        }
        let mut all_found: Vec<Found> = vec![];
        for x in stretches {
            let Some(m) = p.media.get(&x.of.media) else { continue };
            let found = open.entry((x.of.media, x.of.stream)).or_insert_with(|| {
                let f = std::path::Path::new(&x.of.path);
                let said = |e: AnyError| format!("{}: {e:#}", m.name);
                let c = Copyable::open(f, x.of.stream).map_err(said)?;
                let no = match () {
                    _ if c.codec != s.codec => Some("its codec is another than that of the movie".to_string()),
                    _ if (c.width, c.height) != (o.w, o.h) => Some("its size is another than that of the movie".to_string()),
                    _ if c.rate() != seq.rate => Some("its frame rate is another than that of the movie".to_string()),
                    _ if c.par.0 as u64 * s.par_of(seq).1 as u64 != c.par.1 as u64 * s.par_of(seq).0 as u64 => Some("its pixels have another shape than those of the movie".to_string()),
                    _ if !told(c.tags.primaries, tags.0) || !told(c.tags.transfer, tags.1) || !told(c.tags.matrix, tags.2) => Some(format!("its colours are tagged {}/{}/{}, those of the movie {}/{}/{}", c.tags.primaries, c.tags.transfer, c.tags.matrix, tags.0, tags.1, tags.2)),
                    _ if c.tags.full_range != s.full_range => Some("its range is another than that of the movie".to_string()),
                    _ if s.dynamic_hdr == crate::dynamic_hdr::Carry::Dv84 && m.info.meta.get("video.dolby_vision").is_none_or(|d| d != "8.4") => Some("it has no metadata of Dolby Vision 8.4".to_string()),
                    _ => None,
                };
                match no {
                    Some(w) => Err(format!("{}: {w}", m.name)),
                    None => Ok((Arc::new(c), pn_media::open_video(f, x.of.stream, Default::default()).map_err(said)?)),
                }
            });
            let (c, src) = match found {
                Ok(x) => x.clone(),
                Err(e) => {
                    if !why.contains(e) {
                        why.push(e.clone())
                    }
                    continue;
                }
            };
            // frame by frame the pictures of the recording, one after the other
            let at: Option<Vec<usize>> = x.times.iter().map(|t| c.at(*t + Time(1))).collect();
            let Some(at) = at.filter(|v| v.windows(2).all(|w| w[1] == w[0] + 1)) else {
                why.push(format!("{}: its pictures are not those of the timeline one by one", m.name));
                continue;
            };
            // a recording that was cut and goes on behind the cut is one
            match all_found.last_mut().filter(|l| l.to == x.from && Arc::ptr_eq(&l.c, &c) && l.first + (l.to - l.from) as usize == at[0]) {
                Some(l) => {
                    l.cuts.push(x.from);
                    l.to = x.to
                }
                None => all_found.push(Found { from: x.from, to: x.to, cuts: vec![], c, src, first: at[0], name: m.name.clone() }),
            }
        }
        for x in all_found {
            let Found { c, src, first, name, .. } = &x;
            // of those that are whole: what is decoded of them as it has to be
            let (mut from, end, mut none) = (*first, first + (x.to - x.from) as usize, true);
            while from < end {
                let Some((a, b)) = c.whole(from, end) else { break };
                // (what lies before it is encoded; a group whose I picture is no IDR may lie there whole and untouched, and that is said)
                if a > from && c.no_idr(from) {
                    let at = |k: usize| x.from + (k - first) as i64;
                    why.push(format!("{name}: frames {} to {} begin with an I picture that is no IDR, and a stream of H.264 begins only with an IDR", at(from), at(a) - 1));
                }
                let frames = x.from + (a - first) as i64..x.from + (b - first) as i64;
                match self.proved(p, seq, s, src, frames.clone(), &x.cuts, a, ctl)? {
                    None => {
                        none = false;
                        runs.push(Run { at: frames.start - range.0, n: frames.end - frames.start, of: Some((c.clone(), a)) });
                        from = b;
                    }
                    Some((k, e)) => {
                        none = false;
                        why.push(format!("{name}: {e} (frame {})", frames.start + k as i64));
                        // (what lies before it is whole, or is looked at again without what comes after it)
                        match c.whole(from, a + k).filter(|r| r.1 > r.0) {
                            Some((a2, b2)) if self.proved(p, seq, s, src, x.from + (a2 - first) as i64..x.from + (b2 - first) as i64, &x.cuts, a2, ctl)?.is_none() => {
                                runs.push(Run { at: x.from + (a2 - first) as i64 - range.0, n: (b2 - a2) as i64, of: Some((c.clone(), a2)) });
                            }
                            _ => {}
                        }
                        from = a + k + 1;
                    }
                }
            }
            if none {
                // (Rec. ITU-T H.264, 3.30: an I picture with a recovery point is no beginning, see `Copyable`)
                let open = match () {
                    _ if c.codec == VideoCodec::H264 && c.needs_before() => " (its groups are open, and a stream of H.264 begins only with an IDR)",
                    _ if c.no_idr(*first) => " (its first picture is an I picture that is no IDR, and a stream of H.264 begins only with an IDR)",
                    _ => "",
                };
                why.push(format!("{name}: no group of its pictures that begins anew lies whole inside of the cut at frame {}{open}", x.from));
            }
        }
        runs.sort_by_key(|r| r.at);
        // (a run that does not begin anew is taken only where a decoder begins there: not right behind pictures of the same coding, see `Copyable::anew`)
        let mut kept: Vec<Run> = vec![];
        for r in runs {
            let behind = kept.last().filter(|l| l.at + l.n == r.at).and_then(|l| l.of.as_ref());
            if let (Some((c, a)), Some((l, _))) = (&r.of, behind)
                && !c.anew(*a)
                && l.atoms() == c.atoms()
            {
                why.push(format!("frame {}: its group of pictures does not begin anew, and pictures of the same coding lie right before it", range.0 + r.at));
                continue;
            }
            kept.push(r)
        }
        // what lies between them is made
        let (mut out, mut at) = (vec![], 0);
        for r in kept {
            if r.at > at {
                out.push(Run { at, n: r.at - at, of: None });
            }
            at = r.at + r.n;
            out.push(r);
        }
        if at < n {
            out.push(Run { at, n: n - at, of: None });
        }
        why.truncate(20);
        Ok((out, why))
    }
    /// The pictures of these frames are whole, hold nothing that the movie does not, and are in code values what a render would write; else the first that is
    /// not, and why. `cuts`: where clips begin (each of them is held against what a render writes). `first`: the picture of the recording that the first frame is.
    #[allow(clippy::too_many_arguments)]
    fn proved(&self, p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings, src: &Arc<dyn pn_media::VideoSource>, frames: std::ops::Range<i64>, cuts: &[i64], first: usize, ctl: &Ctl) -> Result<Option<(usize, String)>> {
        let n = (frames.end - frames.start) as usize;
        let look = looked(frames.clone(), cuts);
        let stream = src as *const _ as u64;
        for k in 0..n {
            ctl.check()?;
            let i = (first + k) as i64;
            src.hint_as(Priority::Background, stream, i + 1, 1, 8, 1);
            let f = match src.get(i) {
                Ok(f) if !f.concealed => f,
                Ok(_) => return Ok(Some((k, "a picture of it is damaged".into()))),
                Err(e) => return Ok(Some((k, format!("a picture of it cannot be decoded: {e:#}")))),
            };
            if !s.full_range && !s.excursions && autorelease(|| beyond(&f))? {
                return Ok(Some((k, "it holds light beyond the video range, which the movie cuts off (excursions keeps it)".into())));
            }
            if look.contains(&k) && let Some(e) = autorelease(|| self.differs(p, seq, s, frames.start + k as i64, &f, ctl))? {
                return Ok(Some((k, e)));
            }
        }
        src.hint_as(Priority::Background, stream, 0, 0, 0, 1);
        let bad = |d: &pn_media::Damage| d.to > first as i64 && d.from < (first + n) as i64;
        Ok(src.damage().iter().find(|d| bad(d)).map(|d| ((d.from - first as i64).max(0) as usize, "a picture of it is damaged".into())))
    }
    /// How the code values that a render of a frame writes differ from those of the recording's picture; None: they do not.
    fn differs(&self, p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings, frame: i64, f: &pn_media::VideoFrame, ctl: &Ctl) -> Result<Option<String>> {
        let o = Self::opts(p, seq, s);
        let plan = Plan::build(p, seq, seq.rate.from_frame(frame), &o);
        let reader = self.frames.reader(Priority::Background);
        let set = reader.collect_until(&plan, Some(&|| ctl.cancelled()));
        ctl.check()?;
        if !set.faults.is_empty() {
            return Ok(Some("a picture of it cannot be decoded".into()));
        }
        let q = &gpu().background;
        let tex = q.texture(o.w, o.h, fmt::RGBA16F);
        let mut cmd = q.cmd("through");
        let lookup = reader.lookup(&set);
        let info = Renderer::global().render(&mut cmd, &plan, &lookup, &tex, q)?;
        // (without an effect that it has it would look like the recording)
        let whole = info.complete && info.undrawn.is_empty();
        let mx = movie_tags(space(&s.space(p, seq)), s.tags).2;
        cmd.commit().wait()?;
        // (colours that no display has are cut off by a render, and by whoever shows the copy: they are compared as they are)
        let (Some(a), Some(b)) = (Codes::of_picture(&read_image(q, &tex, "rec709")?, mx, s.full_range), Codes::of_frame(f, o.w, o.h)?) else {
            return Ok(Some("its pictures are stored in a way that cannot be compared".into()));
        };
        if !whole {
            return Ok(Some("a picture of it cannot be rendered as it is".into()));
        }
        Ok(a.away(&b, if s.full_range { 255.0 } else { 219.0 }).then(|| format!("what is seen of it at frame {frame} is not what it holds")))
    }
    /// A movie of what was taken over and of what was made, one after the other.
    pub(super) fn through(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, path: &std::path::Path, ctl: &Ctl, rep: &Report, taken: Taken) -> Result<(u64, PathBuf)> {
        let (runs, why) = self.runs(p, seq, range, s, ctl)?;
        let copied: i64 = runs.iter().filter(|r| r.of.is_some()).map(|r| r.n).sum();
        for w in why.iter().take(if copied == 0 { 20 } else { 5 }) {
            rep.warn(&[format!("not taken over: {w}")])
        }
        if copied == 0 {
            return self.movie(p, seq, range, s, path, ctl, rep, taken, None);
        }
        let total = range.1 - range.0;
        let made: Vec<&Run> = runs.iter().filter(|r| r.of.is_none()).collect();
        let all = total + made.iter().map(|r| r.n).sum::<i64>();
        // what is made is made first, each stretch a movie of its own
        let piece = Pieces::new(path)?;
        let set = silent(s);
        let (mut whole, mut done) = (vec![], 0);
        for r in &runs {
            match &r.of {
                Some((x, i)) => whole.push((r.at, r.n, x.clone(), *i)),
                None => {
                    ctl.check()?;
                    rep.base(done, all);
                    let part = (range.0 + r.at, range.0 + r.at + r.n);
                    let (_, at) = self.movie(p, seq, part, &set, &piece.name(r.at), ctl, rep, Taken::Fail, None)?;
                    let x = Copyable::open(&at, 0).with_context(|| format!("frames {} to {} were encoded and cannot be taken over", part.0, part.1))?;
                    ensure!(x.frames() as i64 == r.n && x.whole(0, r.n as usize) == Some((0, r.n as usize)), "frames {} to {} were encoded as {} pictures that cannot be taken over", part.0, part.1, x.frames());
                    whole.push((r.at, r.n, Arc::new(x), 0));
                    done += r.n;
                }
            }
        }
        rep.base(done, all);
        let r = self.movie(p, seq, range, s, path, ctl, rep, taken, Some(&whole));
        rep.base(0, total);
        if r.is_ok() {
            rep.frames(total);
            rep.update(|st| st.copied_frames = copied);
        }
        r
    }
    /// The pictures of the range in the place of others inside of the movie that is there.
    pub(super) fn patched(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, path: &std::path::Path, ctl: &Ctl, rep: &Report, taken: Taken) -> Result<(u64, PathBuf)> {
        if let Some(e) = pn_media::patch::problem(path) {
            bail!("{e}")
        }
        let first = usize::try_from(s.patch_at).context("the first picture is a number from 0")?;
        let n = pn_media::patch::facts(path)?.0;
        ensure!(first as i64 + (range.1 - range.0) <= n as i64, "{} has {n} pictures: {} of the range do not lie in it from picture {first} on", path.display(), range.1 - range.0);
        let piece = Pieces::new(path)?;
        let (_, at) = self.movie(p, seq, range, &silent(s), &piece.name(0), ctl, rep, Taken::Fail, None)?;
        ctl.check()?;
        pn_media::patch::patch(path, &at, first, taken)
    }
}
/// Which pictures of these frames are held against what a render writes (from 0): of every clip, from a cut to the next one, `PROVED` of them, its first and its
/// last among them. `cuts`: where clips begin, in order.
fn looked(frames: std::ops::Range<i64>, cuts: &[i64]) -> std::collections::BTreeSet<usize> {
    let n = (frames.end - frames.start) as usize;
    let mut ends: Vec<usize> = cuts.iter().filter(|c| frames.start < **c && **c < frames.end).map(|c| (c - frames.start) as usize).collect();
    ends.push(n);
    let mut look = std::collections::BTreeSet::new();
    let mut a = 0;
    for b in ends {
        look.extend((0..PROVED).map(|k| a + k * (b - a - 1) / (PROVED - 1)));
        a = b
    }
    look
}
/// The same settings for pictures alone.
fn silent(s: &ExportSettings) -> ExportSettings {
    ExportSettings { patch: false, passthrough: false, audio: AudioCodec::None, timecode_track: false, embed_subtitles: false, sidecar: String::new(), chapters: false, cover: String::new(), metadata: vec![], faststart: false, ..s.clone() }
}
/// Movies that are made on the way, beside the one that they are for; they go with this.
struct Pieces {
    dir: PathBuf,
    ext: String,
}
impl Pieces {
    fn new(path: &std::path::Path) -> Result<Pieces> {
        static N: AtomicU64 = AtomicU64::new(0);
        let d = path.parent().context("the file needs a folder")?;
        let dir = d.join(format!(".{}.parts-{}-{}", file_stem(&path.to_string_lossy()).chars().take(60).collect::<String>(), std::process::id(), N.fetch_add(1, Relaxed)));
        std::fs::create_dir(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        Ok(Pieces { dir, ext: file_ext(&path.to_string_lossy()) })
    }
    fn name(&self, at: i64) -> PathBuf {
        self.dir.join(format!("{at}.{}", self.ext))
    }
}
impl Drop for Pieces {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// What is taken over: (frame of the movie, how many, of what, from which of its frames on).
pub(super) type Whole = [(i64, i64, Arc<Copyable>, usize)];
/// Writes them, in order; `made` is told how far it is.
pub(super) fn copy(w: &mut Box<dyn pn_media::MovieWriter>, from: &Whole, go_on: &dyn Fn() -> Result<()>, made: &mut dyn FnMut(&mut Box<dyn pn_media::MovieWriter>, i64) -> Result<()>) -> Result<()> {
    // a movie is Dolby Vision from its first picture to its last, or it is not
    let all = from.iter().all(|x| x.2.dolby_vision());
    for (at, n, x, i) in from {
        // (a few seconds at a time, cut where groups of pictures end)
        let (mut a, end) = (*i, i + *n as usize);
        while a < end {
            go_on()?;
            let to = if end - a <= 240 { end } else { x.ends(a, a + 240) };
            for p in x.packets(a, to, at + (a - i) as i64)? {
                w.append_packet(if all { p } else { p.without_dolby_vision() })?;
            }
            a = to;
            made(w, at + (a - i) as i64)?;
        }
    }
    Ok(())
}
/// The settings of a movie that takes everything over.
pub(super) fn settings(ws: WriterSettings) -> WriterSettings {
    WriterSettings { copies: true, split: None, two_passes: false, ..ws }
}
/// Brightness and colour of a picture as it is stored, in codes of 8 bits.
pub(super) struct Codes {
    w: usize,
    h: usize,
    pub y: Vec<f32>,
    /// Colour of every sixteen points square: Cb, Cr.
    c: Vec<[f32; 2]>,
}
impl Codes {
    pub fn of_frame(f: &pn_media::VideoFrame, w: u32, h: u32) -> Result<Option<Codes>> {
        let (pn_media::Layout::BiPlanar { .. } | pn_media::Layout::BiPlanarAlpha { .. }) = f.layout else { return Ok(None) };
        let [x, y, cw, ch] = f.crop;
        if (cw, ch) != (w as f32, h as f32) || x.fract() != 0.0 || y.fract() != 0.0 {
            return Ok(None);
        }
        Self::of(&f.pb, w, h, [x as usize, y as usize])
    }
    /// What a picture is written as with a matrix (Rec. ITU-T H.273, table 4) and range.
    fn of_picture(i: &Image, matrix: u16, full: bool) -> Option<Codes> {
        let (kr, kb) = match matrix {
            1 => (0.2126, 0.0722),
            5 | 6 => (0.299, 0.114),
            9 | 10 => (0.2627, 0.0593),
            _ => return None,
        };
        let (w, h) = (i.w as usize, i.h as usize);
        let (zero, light, colour) = if full { (0.0, 255.0, 255.0) } else { (16.0, 219.0, 224.0) };
        let (bw, bh) = (w.div_ceil(16), h.div_ceil(16));
        let (mut y, mut sum) = (Vec::with_capacity(w * h), vec![([0f32; 2], 0f32); bw * bh]);
        for (k, p) in i.px.iter().enumerate() {
            let l = kr * p[0] + (1.0 - kr - kb) * p[1] + kb * p[2];
            y.push(zero + light * l);
            let s = &mut sum[(k / w / 16) * bw + k % w / 16];
            s.0[0] += 128.0 + colour * (p[2] - l) / (2.0 * (1.0 - kb));
            s.0[1] += 128.0 + colour * (p[0] - l) / (2.0 * (1.0 - kr));
            s.1 += 1.0;
        }
        Some(Codes { w, h, y, c: sum.iter().map(|s| s.0.map(|v| v / s.1.max(1.0))).collect() })
    }
    /// A picture of one plane of brightness and one of colour.
    fn of(pb: &pn_gpu::PixelBuffer, w: u32, h: u32, at: [usize; 2]) -> Result<Option<Codes>> {
        let (w, h) = (w as usize, h as usize);
        let f = pb.format().to_be_bytes();
        let (wide, cw, ch) = match &f {
            b"420v" | b"420f" => (false, 2, 2),
            b"x420" | b"xf20" => (true, 2, 2),
            b"422v" | b"422f" => (false, 2, 1),
            b"x422" | b"xf22" | b"sv22" => (true, 2, 1),
            b"x444" | b"xf44" | b"sv44" | b"s4as" => (true, 1, 1),
            b"444v" | b"444f" => (false, 1, 1),
            _ => return Ok(None),
        };
        // (codes of more than 8 bits lie at the top of 16)
        let read = |b: &[u8], i: usize| -> f32 { if wide { b.get(i * 2..i * 2 + 2).map_or(0.0, |x| u16::from_le_bytes([x[0], x[1]]) as f32 / 256.0) } else { b.get(i).map_or(0.0, |v| *v as f32) } };
        let y = pb.map_read(0, |b, row| {
            let mut v = Vec::with_capacity(w * h);
            for r in 0..h {
                let line = b.get((r + at[1]) * row..).unwrap_or_default();
                v.extend((0..w).map(|x| read(line, x + at[0])));
            }
            v
        })?;
        let (bw, bh) = (w.div_ceil(16), h.div_ceil(16));
        let c = pb.map_read(1, |b, row| {
            let mut sum = vec![([0f32; 2], 0f32); bw * bh];
            for r in 0..h / ch {
                let line = b.get((r + at[1] / ch) * row..).unwrap_or_default();
                for x in 0..w / cw {
                    let s = &mut sum[(r * ch / 16) * bw + x * cw / 16];
                    let i = (x + at[0] / cw) * 2;
                    s.0[0] += read(line, i);
                    s.0[1] += read(line, i + 1);
                    s.1 += 1.0;
                }
            }
            sum.iter().map(|s| s.0.map(|v| v / s.1.max(1.0))).collect::<Vec<_>>()
        })?;
        Ok(Some(Codes { w, h, y, c }))
    }
    fn away(&self, o: &Codes, range: f32) -> bool {
        if (self.w, self.h) != (o.w, o.h) || self.y.is_empty() || self.c.is_empty() {
            return true;
        }
        let mut y: Vec<f32> = self.y.iter().zip(&o.y).map(|(a, b)| (a - b).abs() / range).collect();
        let mut c: Vec<f32> = self.c.iter().zip(&o.c).flat_map(|(a, b)| [0, 1].map(|k| (a[k] - b[k]).abs() / range)).collect();
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let (ym, cm) = (mean(&y), mean(&c));
        let within = |v: &mut Vec<f32>, part: usize, of: usize| {
            let k = (v.len() - 1) * part / of;
            *v.select_nth_unstable_by(k, f32::total_cmp).1
        };
        let ([a, b, d], [e, f]) = NEAR;
        !(ym <= a && within(&mut y, 99, 100) <= b && within(&mut y, 999, 1000) <= d && cm <= e && within(&mut c, 9, 10) <= f)
    }
}
/// A picture of the video range has light that is darker or brighter than that holds.
fn beyond(f: &pn_media::VideoFrame) -> Result<bool> {
    let wide = match f.layout {
        pn_media::Layout::BiPlanar { bits, .. } | pn_media::Layout::BiPlanarAlpha { bits, .. } => bits > 8,
        _ => return Ok(true),
    };
    let (w, h) = (f.pb.width() as usize, f.pb.height() as usize);
    let (lo, hi) = ((16.0 - BEYOND.1).max(0.0), 235.0 + BEYOND.1);
    f.pb.map_read(0, |b, row| {
        let mut n = 0;
        for r in 0..h {
            if wide {
                let line = b.get(r * row..r * row + w * 2).unwrap_or_default();
                let (lo, hi) = ((lo * 256.0) as u16, (hi * 256.0) as u16);
                n += line.as_chunks::<2>().0.iter().filter(|x| !(lo..=hi).contains(&u16::from_le_bytes(**x))).count();
            } else {
                let line = b.get(r * row..r * row + w).unwrap_or_default();
                n += line.iter().filter(|x| !(lo as u8..=hi as u8).contains(x)).count();
            }
        }
        n > BEYOND.0
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What is not written down as harmless is not: a setting that is new as little as one that changes every picture.
    #[test]
    fn what_is_not_known_to_be_harmless_is_not() {
        assert_eq!(neutral(&ExportSettings { passthrough: true, codec: VideoCodec::Prores422Hq, quality: 0.3, loudness_lufs: Some(-23.0), ..Default::default() }), None);
        for s in [ExportSettings { raw: true, ..Default::default() }, ExportSettings { tags: Some([9, 16, 9]), ..Default::default() }, ExportSettings { alpha: Alpha::Straight, ..Default::default() }, ExportSettings { patch: true, ..Default::default() }, ExportSettings { video: false, ..Default::default() }, ExportSettings { patch_at: 3, ..Default::default() }] {
            assert!(neutral(&s).is_some(), "{s:?}");
        }
    }
    /// Every clip of a stretch that is taken over is held against what a render writes, at its first and its last picture and between them; one of a picture, too.
    #[test]
    fn every_clip_is_held_against_a_render() {
        let look = looked(100..200, &[100, 135, 136, 173, 250]);
        for (a, b) in [(0usize, 35usize), (35, 36), (36, 73), (73, 100)] {
            let of: Vec<usize> = look.iter().copied().filter(|k| (a..b).contains(k)).collect();
            assert!(of.contains(&a) && of.contains(&(b - 1)), "{a}..{b}: {of:?}");
            assert!(of.len() >= PROVED.min(b - a), "{a}..{b}: {of:?}");
        }
        assert!(look.iter().all(|k| *k < 100));
    }
    /// Code values: what is brighter, of another colour, of another range, or beyond it.
    #[test]
    fn code_values_are_held_against_each_other() {
        let picture = |f: &dyn Fn(usize, usize) -> (f32, [f32; 2])| -> Codes {
            let (w, h) = (160, 90);
            let y = (0..w * h).map(|i| f(i % w, i / w).0).collect();
            let c = (0..w.div_ceil(16) * h.div_ceil(16)).map(|i| f(i % 10 * 16, i / 10 * 16).1).collect();
            Codes { w, h, y, c }
        };
        let ramp = |x: usize, y: usize| (16.0 + x as f32 + y as f32 * 0.5, [128.0 + x as f32 * 0.3, 100.0]);
        let a = picture(&ramp);
        let close = |f: &dyn Fn(usize, usize) -> (f32, [f32; 2])| !a.away(&picture(f), 219.0);
        assert!(close(&ramp));
        // the rounding of a render is none
        assert!(close(&|x, y| (ramp(x, y).0 + if (x + y) % 2 == 0 { 0.2 } else { -0.2 }, ramp(x, y).1)));
        // a little brighter, a highlight that is cut off, another colour, other levels
        assert!(!close(&|x, y| (ramp(x, y).0 * 1.02, ramp(x, y).1)));
        assert!(!close(&|x, y| (if x < 6 && y < 6 { 235.0 } else { ramp(x, y).0 }, ramp(x, y).1)));
        assert!(!close(&|x, y| (ramp(x, y).0, [ramp(x, y).1[0] + 5.0, 100.0])));
        assert!(!close(&|x, y| ((ramp(x, y).0 - 16.0) * 255.0 / 219.0, ramp(x, y).1)));
        assert!(a.away(&Codes { w: 80, ..picture(&ramp) }, 219.0));
    }
}
