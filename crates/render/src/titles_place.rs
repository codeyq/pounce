//! Where titles stand that nobody placed (docs/design/ui-spec.md, C-46b): inside the part of the frame that players leave free, and clear of
//! subtitles. Subtitles keep their place, they are read; a title at the bottom of the frame that is still where its preset put it moves up, by
//! the same amount for as long as it lasts. A title that was moved or keyframed stays where it is told to.
use super::*;

/// Part of a frame of this aspect that titles may use: x0, y0, x1, y1 in fractions.
pub fn title_safe(aspect: f32) -> [f32; 4] {
    // players of vertical video put a header over the top, text over the bottom and buttons over the right
    if aspect < 0.65 { [0.06, 0.12, 0.86, 0.78] } else { [0.05, 0.05, 0.95, 0.95] }
}
pub(super) fn aspect(seq: &Sequence) -> f32 {
    seq.width.max(1) as f32 / seq.height.max(1) as f32
}
/// Look of subtitles in frames of this aspect, before track and clip styles. New tracks in tall and square frames say their size themselves
/// (`schemas::subtitle_style`).
pub fn subtitle_base(aspect: f32) -> ParamSet {
    static S: OnceLock<ParamSet> = OnceLock::new();
    let look = S.get_or_init(|| {
        let mut p = preset("subtitle").unwrap_or_default();
        p.reset("text");
        p
    });
    let (mut p, s) = (look.clone(), title_safe(aspect));
    let _ = p.set(schemas::title(), "position", [0.5, s[3] - 0.02, 0.0, 0.0], None);
    let _ = p.set(schemas::title(), "max_width", [2.0 * (0.5 - s[0]).min(s[2] - 0.5), 0.0, 0.0, 0.0], None);
    p
}
/// Align, vertical align and position of the presets for the bottom of the frame.
fn bottom_places() -> &'static [[f32; 4]] {
    static S: OnceLock<Vec<[f32; 4]>> = OnceLock::new();
    S.get_or_init(|| {
        let all = schemas::TITLE_PRESETS.iter().flat_map(|t| [(16, 9), (9, 16), (1, 1)].map(|(w, h)| preset_for(t.id, w, h)));
        all.flatten().map(|p| place_of(&p)).filter(|v| v[1] == 2.0).collect()
    })
}
fn place_of(p: &ParamSet) -> [f32; 4] {
    let (s, v) = (schemas::title(), |i| p.get(schemas::title(), i, Time::ZERO));
    [p.i(s, tt::ALIGN, Time::ZERO) as f32, p.i(s, tt::VALIGN, Time::ZERO) as f32, v(tt::POSITION)[0], v(tt::POSITION)[1]]
}
/// Places of the presets of the first version: lower third, location and typewriter, subtitle.
const FIRST: [[f32; 4]; 4] = [[0.0, 2.0, 0.07, 0.88], [0.0, 2.0, 0.06, 0.9], [1.0, 2.0, 0.5, 0.93], [0.0, 2.0, 0.06, 0.9]];
/// Nobody placed it. The places of later presets count for titles that say something that came with them: a title of an earlier version that happens
/// to stand at one was put there.
fn automatic(p: &ParamSet) -> bool {
    let place = place_of(p);
    let at = |l: &[[f32; 4]]| l.iter().any(|b| b.iter().zip(place).all(|(a, b)| (a - b).abs() < 1e-5));
    let s = schemas::title();
    !p.animated("position") && (at(&FIRST) || at(bottom_places()) && p.iter().any(|v| s.find(&v.id).is_some_and(|i| i >= tt::FEATURES)))
}
/// Text, background and accent line of a title at rest, frame pixels: x0, y0, x1, y1.
fn block(p: &ParamSet, t: Time, w: u32, h: u32) -> Option<[f32; 4]> {
    let (st, lay) = Style::laid_out(p, t, w, h, false);
    if lay.lines.is_empty() || st.roll != 0 {
        return None;
    }
    let pl = Placed::new(&st, &lay, w, h, None);
    let lines = st.boxed.filter(|_| st.box_lines).map(|b| lay.lines.iter().map(|l| pl.line_box(&lay, l, b.1)).fold(NOTHING, union));
    Some(pl.boxr.iter().chain(&pl.line).chain(&lines).fold([pl.ox, pl.oy, pl.ox + pl.tw, pl.oy + pl.th], |a, b| union(a, *b)))
}
/// Place of a title nobody placed; None: where its parameters say.
pub(super) fn position(seq: &Sequence, c: &Clip) -> Option<[f32; 2]> {
    if !automatic(&c.gen_params) {
        return None;
    }
    let hit = |k: &Kept| {
        k.seq == (seq.width, seq.height)
            && k.span == c.life_run()
            && k.params == c.gen_params
            && k.runs == c.runs
            && same(&k.subs, &seq.subs)
    };
    static KEPT: Mutex<Vec<Kept>> = Mutex::new(vec![]);
    if let Some(k) = KEPT.lock().iter().find(|k| k.clip == c.id && hit(k)) {
        return k.place;
    }
    let place = find(seq, c);
    let mut kept = KEPT.lock();
    kept.retain(|k| k.clip != c.id);
    if kept.len() >= 64 {
        kept.remove(0);
    }
    let (span, params) = (c.life_run(), c.gen_params.clone());
    kept.push(Kept { clip: c.id, seq: (seq.width, seq.height), span, params, runs: c.runs.clone(), subs: seq.subs.clone(), place });
    place
}
/// A place and everything it was found from: a title over an hour of subtitles looks at them once, not in every frame.
struct Kept {
    clip: Id,
    seq: (u32, u32),
    span: (Time, Time),
    params: ParamSet,
    runs: Vec<TextRun>,
    subs: Vec<TrackRef>,
    place: Option<[f32; 2]>,
}
fn same(a: &[TrackRef], b: &[TrackRef]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
}
fn find(seq: &Sequence, c: &Clip) -> Option<[f32; 2]> {
    let (w, h) = (seq.width.max(2), seq.height.max(2));
    let (fw, fh) = (w as f32, h as f32);
    // of a part: the place of the whole
    let (from, long) = c.life_run();
    let b = block(&with_runs(&c.gen_params, c), c.local_time(from + long / 2), w, h)?;
    let s = title_safe(aspect(seq));
    // a block wider than the area begins at its left edge
    let dx = (s[2] * fw - b[2]).min(0.0).max(s[0] * fw - b[0]);
    let mut dy = (s[3] * fh - b[3]).min(0.0);
    let gap = 0.02 * fw.min(fh);
    let cues: Vec<[f32; 4]> = seq
        .subs
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| t.clips[t.lower_bound(from)..].iter().take_while(|x| x.start < from + long))
        .filter(|x| x.enabled)
        .filter_map(|x| block(&params(seq, x), x.local_time(x.start + x.dur / 2), w, h))
        .collect();
    // upwards only, so this ends
    while let Some(r) = cues.iter().find(|r| {
        let (x0, x1, y0, y1) = (b[0] + dx - gap, b[2] + dx + gap, b[1] + dy - gap, b[3] + dy + gap);
        r[0] < x1 && r[2] > x0 && r[1] < y1 - 0.01 && r[3] > y0 + 0.01
    }) {
        dy = r[1] - gap - b[3];
    }
    // no room: better over a subtitle than outside of the frame
    dy = dy.max(s[1] * fh - b[1]).min((s[3] * fh - b[3]).max(0.0));
    let p = place_of(&c.gen_params);
    (dx != 0.0 || dy != 0.0).then(|| [p[2] + dx / fw, p[3] + dy / fh])
}
