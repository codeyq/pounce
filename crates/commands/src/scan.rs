//! One pass over a programme, a timeline or a file, that looks at every picture and listens to every sample; and the rules that find faults in what it saw
//! (out-qc, out-verify). What a rule says is worked out from numbers alone, so that it can be proved without pictures.
use crate::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Exporter};
use pn_engine::framing::Framing;
use pn_media::Image as Img;
use pn_render::RenderOpts;

/// Cells of the small picture that pictures are compared by.
pub const GRID: (usize, usize) = (16, 9);
/// A picture as the scan keeps it; values of the signal, 0 to 1.
#[derive(Clone, Debug)]
pub struct Look {
    pub mean: f32,
    /// What all but half a per cent of the pixels are at most.
    pub top: f32,
    /// Mean difference to the picture before.
    pub change: f32,
    /// Per cent of pixels with a channel outside of −5 to 105 % (EBU R 103).
    pub illegal: f32,
    pub grid: [u16; GRID.0 * GRID.1],
    /// Why there is none, or another one stands in for it.
    pub lacks: Option<Box<str>>,
}
/// Ten milliseconds of sound.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub peak: f32,
    /// Mean squares of left and right, and the mean of their product.
    pub l: f32,
    pub r: f32,
    pub lr: f32,
    /// Samples in runs of full scale.
    pub full: u32,
}
impl Heard {
    pub fn level(&self) -> f32 {
        10.0 * ((self.l + self.r) * 0.5).max(1e-12).log10()
    }
}
pub const HOPS: usize = 100;
pub const RATE: u32 = 48000;
/// What was found where; frames of the programme, the end not included.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub rule: &'static str,
    pub from: i64,
    pub to: i64,
    pub value: f64,
    pub limit: f64,
    pub text: String,
    pub clips: Vec<Id>,
}
impl Fault {
    pub fn new(rule: &'static str, from: i64, to: i64, value: f64, limit: f64, text: String) -> Fault {
        Fault { rule, from, to, value, limit, text, clips: vec![] }
    }
    pub fn of(mut self, clips: &[Id]) -> Fault {
        self.clips = clips.to_vec();
        self
    }
}
/// Rules, in the order in which they are told, with what they look for.
pub const RULES: [(&str, &str); 12] = [
    ("black", "black pictures between cuts, or for longer than black_s"),
    ("flash", "up to three pictures unlike what is before and behind them, which is alike; inside of one shot of a timeline up to half a second far brighter or darker"),
    ("frozen", "the picture stands still for frozen_s or longer, and footage runs"),
    ("gap", "nothing is on any picture track"),
    ("offline", "media that are not there, or pictures of them that cannot be decoded"),
    ("short", "clips, or shots of a file, shorter than `short` frames"),
    ("clipping", "samples at full scale in runs of three and more, or above it"),
    ("silence", "nothing is heard for silence_s or longer, between sounds or altogether"),
    ("phase", "left and right against each other for phase_s or longer"),
    ("levels", "more than `levels` per cent of the pixels outside of -5 to 105 % of the signal (EBU R 103)"),
    ("captions", "what subtitle op=check finds, in the subtitles of a timeline or in those inside a file"),
    ("duplicate", "footage that is shown twice in a timeline, duplicate_s or longer; in a file, single pictures that are shown again while it moves"),
];
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Signal below which a whole picture is black, and seconds that a black between fades may last.
    pub black: f32,
    pub black_s: f64,
    /// How unlike (mean difference, 0 to 1) a flash is.
    pub flash: f32,
    /// Change from picture to picture below which it stands still, and for how long that is a fault.
    pub still: f32,
    pub frozen_s: f64,
    /// Frames.
    pub short: i64,
    /// dBFS, and seconds.
    pub silence_db: f32,
    pub silence_s: f64,
    /// Correlation, and seconds.
    pub phase: f32,
    pub phase_s: f64,
    /// Per cent of the pixels.
    pub levels: f32,
    pub duplicate_s: f64,
}
impl Default for Limits {
    fn default() -> Limits {
        Limits { black: 0.03, black_s: 3.0, flash: 0.08, still: 0.0004, frozen_s: 0.5, short: 6, silence_db: -60.0, silence_s: 2.0, phase: -0.3, phase_s: 1.0, levels: 1.0, duplicate_s: 1.0 }
    }
}

// ------------------------------------------------------------------ looking
fn luma(p: &[f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}
/// A picture, and the pixels that the next one is compared with.
pub fn look(img: &Img, before: Option<&[f32]>) -> (Look, Vec<f32>) {
    let px: Vec<f32> = img.px.iter().map(luma).collect();
    let n = px.len().max(1);
    let (w, h) = (img.w.max(1) as usize, img.h.max(1) as usize);
    let mut sums = [(0f32, 0u32); GRID.0 * GRID.1];
    for (i, v) in px.iter().enumerate() {
        let c = &mut sums[(i / w * GRID.1 / h).min(GRID.1 - 1) * GRID.0 + (i % w * GRID.0 / w).min(GRID.0 - 1)];
        (c.0, c.1) = (c.0 + v, c.1 + 1)
    }
    let mut sorted = px.clone();
    let k = (n - 1) * 995 / 1000;
    let top = if sorted.is_empty() { 0.0 } else { *sorted.select_nth_unstable_by(k, f32::total_cmp).1 };
    // (of all channels: a picture whose colour moves moves)
    let all: Vec<f32> = img.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let change = match before {
        Some(b) if b.len() == all.len() => all.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / all.len().max(1) as f32,
        _ => 1.0,
    };
    let bad = img.px.iter().filter(|p| p[..3].iter().any(|v| !(-0.05..=1.05).contains(v))).count();
    let l = Look { mean: px.iter().sum::<f32>() / n as f32, top, change, illegal: bad as f32 * 100.0 / n as f32, grid: sums.map(|(s, n)| (s / n.max(1) as f32 * 65535.0).clamp(0.0, 65535.0).round() as u16), lacks: None };
    (l, all)
}
/// How unlike two pictures are, 0 to 1.
pub fn unlike(a: &Look, b: &Look) -> f32 {
    a.grid.iter().zip(&b.grid).map(|(x, y)| (*x as f32 - *y as f32).abs()).sum::<f32>() / (a.grid.len() as f32 * 65535.0)
}
/// How alike two pictures are, whatever their brightness and contrast: correlation, −1 to 1. None: there is nothing in one of them to tell it by.
pub fn alike(a: &Look, b: &Look) -> Option<f32> {
    let n = a.grid.len() as f64;
    let mean = |g: &[u16]| g.iter().map(|v| *v as f64).sum::<f64>() / n;
    let (p, q) = (mean(&a.grid), mean(&b.grid));
    let (mut x, mut y, mut z) = (0f64, 0f64, 0f64);
    for (u, v) in a.grid.iter().zip(&b.grid) {
        let (u, v) = (*u as f64 - p, *v as f64 - q);
        (x, y, z) = (x + u * u, y + v * v, z + u * v)
    }
    // half a per cent of the signal from cell to cell
    let flat = n * (0.005f64 * 65535.0).powi(2);
    (x > flat && y > flat).then(|| (z / (x * y).sqrt()) as f32)
}
/// Looks at frames [from, to) of a timeline. `told`: how far it is; false stops it.
pub fn looks(e: &Engine, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), told: &dyn Fn(f64) -> bool) -> Result<Vec<Look>> {
    looks_in(e, p, seq, range, "", &|_| None, told)
}
/// What is known of frames of a timeline without making their pictures: where there is nothing, and where the footage that would be seen is not there.
pub fn known<'a>(p: &'a Project, q: &'a Sequence, s: &'a Shown) -> impl Fn(i64) -> Option<Look> + 'a {
    let gone: Vec<(i64, i64, String)> = s.runs.iter().filter(|r| r.clip.kind == ClipKind::Media).filter_map(|r| {
        let m = p.media.get(&r.clip.media);
        m.is_none_or(|m| m.offline || !std::path::Path::new(&m.path).exists()).then(|| (r.start, r.end, format!("{} is not there", m.map_or("its media", |m| &m.name))))
    }).collect();
    move |f| {
        let dark = |lacks| Look { mean: 0.0, top: 0.0, change: 1.0, illegal: 0.0, grid: [0; GRID.0 * GRID.1], lacks };
        if let Some(g) = gone.iter().find(|g| (g.0..g.1).contains(&f)) {
            return Some(dark(Some(g.2.clone().into_boxed_str())));
        }
        let t = q.rate.from_frame(f);
        let empty = s.gaps.iter().any(|g| (g.0..g.1).contains(&f)) && !q.video.iter().chain(&q.subs).any(|k| k.at(t).is_some());
        empty.then(|| dark(None))
    }
}
/// The same in an output colour space ("": the project's), without pictures where what they are is `known`.
pub fn looks_in(e: &Engine, p: &ProjectRef, seq: &SequenceRef, (from, to): (i64, i64), space: &str, known: &dyn Fn(i64) -> Option<Look>, told: &dyn Fn(f64) -> bool) -> Result<Vec<Look>> {
    let (w, h) = Engine::fit_size(seq, 256, 256);
    let o = RenderOpts { output: (!space.is_empty()).then(|| space.to_string()), ..RenderOpts::new(w, h) };
    look_at(e, &|f| pn_render::Plan::build(p, seq, seq.rate.from_frame(f), &o), (from, to), known, told)
}
/// The same as a job writes it: framed, with what is burned in and without what is left out.
pub fn looks_of(e: &Engine, p: &ProjectRef, seq: &SequenceRef, set: &ExportSettings, range: (i64, i64), told: &dyn Fn(f64) -> bool) -> Result<Vec<Look>> {
    let full = Exporter::opts(p, seq, set);
    let frame = Framing::new(p, seq, set, full.w, full.h).whole(range)?;
    let k = 256.0 / full.w.max(full.h).max(1) as f64;
    let [w, h] = [full.w, full.h].map(|x| ((x as f64 * k).round() as u32).max(2));
    let small = RenderOpts::new(w, h);
    // (a small picture of it, made as small pictures are, over black)
    let o = RenderOpts { quality: small.quality, exact: small.exact, proxy: small.proxy, transparent: small.transparent, w, h, ..full };
    let plan = |f: i64| {
        let t = seq.rate.from_frame(f);
        let (fp, fs) = frame.at(t);
        pn_render::Plan::build(&fp, &fs, t, &o)
    };
    look_at(e, &plan, range, &|_| None, told)
}
fn look_at(e: &Engine, plan: &dyn Fn(i64) -> pn_render::Plan, (from, to): (i64, i64), known: &dyn Fn(i64) -> Option<Look>, told: &dyn Fn(f64) -> bool) -> Result<Vec<Look>> {
    let (mut out, mut before): (Vec<Look>, Option<Vec<f32>>) = (Vec::with_capacity((to - from).max(0) as usize), None);
    for f in from..to {
        ensure!(told((f - from) as f64 / (to - from).max(1) as f64), "cancelled");
        if let Some(l) = known(f) {
            out.push(l);
            before = None;
            continue;
        }
        let pic = e.picture(&plan(f))?;
        let (mut l, px) = look(&pic.image, before.as_deref());
        l.lacks = pic.lacks.first().map(|x| x.text.clone().into_boxed_str());
        out.push(l);
        before = Some(px)
    }
    Ok(out)
}
/// Stereo of one timeline, in ten milliseconds each. `out` is given every sample too.
pub fn sounds(e: &Engine, p: &ProjectRef, seq: &SequenceRef, (from, to): (Time, Time), keep: &mut dyn FnMut(&[f32]), told: &dyn Fn(f64) -> bool) -> Result<Vec<Heard>> {
    let (a, b) = (from.to_scale(RATE as i64), to.to_scale(RATE as i64));
    let mut mix = pn_audio::OfflineMix::new(p, seq, RATE, e.sound.assets.clone());
    let hop = RATE as usize / HOPS;
    let (mut out, mut at, mut run) = (vec![], a, [0u32; 2]);
    let mut x = vec![0f32; hop * 2 * HOPS];
    while at < b {
        ensure!(told((at - a) as f64 / (b - a).max(1) as f64), "cancelled");
        let n = ((b - at) as usize).min(hop * HOPS);
        mix.render(at, &mut x[..n * 2])?;
        keep(&x[..n * 2]);
        out.extend(x[..n * 2].chunks(hop * 2).map(|c| block(c, &mut run)));
        at += n as i64
    }
    Ok(out)
}
/// Numbers of some samples; `run`: how many at full scale came before, of each side.
pub fn block(x: &[f32], run: &mut [u32; 2]) -> Heard {
    let mut h = Heard::default();
    for f in x.chunks_exact(2) {
        h.l += f[0] * f[0];
        h.r += f[1] * f[1];
        h.lr += f[0] * f[1];
        for (c, v) in f.iter().enumerate() {
            h.peak = h.peak.max(v.abs());
            run[c] = if v.abs() >= 0.9995 { run[c] + 1 } else { 0 };
            // above full scale once is enough: it is cut off wherever it is written as whole numbers
            h.full += (run[c] >= 3 || v.abs() > 1.0005) as u32
        }
    }
    let n = (x.len() / 2).max(1) as f32;
    (h.l, h.r, h.lr) = (h.l / n, h.r / n, h.lr / n);
    h
}

// ------------------------------------------------------------------ rules of what is seen
/// Stretches in which something is so.
fn stretches(n: usize, is: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let (mut out, mut from) = (vec![], None);
    for i in 0..=n {
        match (i < n && is(i), from) {
            (true, None) => from = Some(i),
            (false, Some(a)) => {
                out.push((a, i));
                from = None
            }
            _ => {}
        }
    }
    out
}
/// A picture steps rather than fades from black or into it: more than that of the signal in one frame.
const STEP: f32 = 0.04;
/// Faults of pictures that begin at frame `first`. `stands(frame)`: it may stand still there (a still, a title, a freeze).
pub fn seen(v: &[Look], first: i64, fps: f64, lim: &Limits, stands: &dyn Fn(i64) -> bool) -> Vec<Fault> {
    let n = v.len();
    let at = |i: usize| first + i as i64;
    let mut out = vec![];
    let black = stretches(n, |i| v[i].top < lim.black && v[i].lacks.is_none());
    let dark = |i: usize| black.iter().any(|b| (b.0..b.1).contains(&i));
    for (a, b) in &black {
        // a fade on one side says that it is meant
        let into = *a == 0 || v[a - 1].mean - v[*a].mean > STEP;
        let away = *b == n || v[*b].mean - v[b - 1].mean > STEP;
        let hard = into && away;
        let secs = (b - a) as f64 / fps;
        if hard || secs > lim.black_s {
            let t = format!("{} black picture{} between cuts", b - a, if b - a == 1 { "" } else { "s" });
            let t = if hard { t } else { format!("black for {secs:.2} s") };
            out.push(Fault::new("black", at(*a), at(*b), secs, if hard { 0.0 } else { lim.black_s }, t))
        }
    }
    let mut i = 1;
    while i < n {
        let hit = (1..=3).find_map(|k| {
            if i + k >= n || (i..i + k).any(dark) || v[i - 1..=i + k].iter().any(|l| l.lacks.is_some()) {
                return None;
            }
            let (into, away, over) = (unlike(&v[i - 1], &v[i]), unlike(&v[i + k - 1], &v[i + k]), unlike(&v[i - 1], &v[i + k]));
            (into > lim.flash && away > lim.flash && over < 0.35 * into.min(away)).then_some((k, into.min(away)))
        });
        match hit {
            Some((k, d)) => {
                let t = format!("{k} picture{} unlike what is before and behind {}", if k == 1 { "" } else { "s" }, if k == 1 { "it" } else { "them" });
                out.push(Fault::new("flash", at(i), at(i + k), d as f64, lim.flash as f64, t));
                i += k + 1
            }
            None => i += 1,
        }
    }
    let same = |i: usize| i > 0 && i < n && v[i].change < lim.still;
    // a coder begins anew now and then: the same picture, coded otherwise
    let anew = |i: usize| i > 0 && i + 1 < n && v[i].change < lim.still * 10.0 && same(i - 1) && same(i + 1) && unlike(&v[i - 1], &v[i]) < 0.002;
    for (a, b) in stretches(n, |i| (same(i) || anew(i)) && !dark(i) && !stands(at(i))) {
        // the picture before the first that did not change stands still too
        let secs = (b - a + 1) as f64 / fps;
        if secs >= lim.frozen_s {
            out.push(Fault::new("frozen", at(a - 1), at(b), secs, lim.frozen_s, format!("the picture stands still for {secs:.2} s")))
        }
    }
    for (a, b) in stretches(n, |i| v[i].illegal > lim.levels) {
        let most = v[a..b].iter().map(|l| l.illegal).fold(0.0, f32::max);
        out.push(Fault::new("levels", at(a), at(b), most as f64, lim.levels as f64, format!("up to {most:.1} % of the pixels are outside of -5 to 105 %")))
    }
    for (a, b) in stretches(n, |i| v[i].lacks.is_some()) {
        out.push(Fault::new("offline", at(a), at(b), (b - a) as f64, 0.0, v[a].lacks.as_deref().unwrap_or("").into()))
    }
    out
}
/// Far brighter or darker inside of one shot of a timeline (frames from, to), and then as before: four pictures up to half a second. (Fewer are told by
/// `seen`, between cuts as well; without knowing the cuts a short shot would be one.)
pub fn dips(v: &[Look], first: i64, fps: f64, shots: &[(i64, i64)]) -> Vec<Fault> {
    const FAR: f32 = 0.2;
    let most = (fps * 0.5).ceil() as usize;
    let mut out = vec![];
    for (from, to) in shots {
        let (a, b) = ((from - first).max(0) as usize, (to - first).clamp(0, v.len() as i64) as usize);
        let m = |i: usize| v[i].mean;
        let mut i = a + 1;
        while i + 4 < b {
            let into = m(i) - m(i - 1);
            let end = (into.abs() > FAR && v[i - 1].lacks.is_none()).then(|| {
                (i + 4..(i + most + 1).min(b)).find(|e| {
                    let away = m(*e) - m(e - 1);
                    away.abs() > FAR && away * into < 0.0 && (m(*e) - m(i - 1)).abs() < 0.35 * into.abs().min(away.abs()) && (i..*e).all(|j| v[j].lacks.is_none() && (m(j) - m(i - 1)) * into > 0.0 && (m(j) - m(i - 1)).abs() > 0.5 * into.abs())
                })
            });
            match end.flatten() {
                Some(e) => {
                    out.push(Fault::new("flash", first + i as i64, first + e as i64, into.abs() as f64, FAR as f64, format!("{} pictures far {} than what is before and behind them in the same shot", e - i, if into > 0.0 { "brighter" } else { "darker" })));
                    i = e + 1
                }
                None => i += 1,
            }
        }
    }
    out
}
/// Where one shot ends and another one begins: a step that is far from what moves around it.
pub fn cuts(v: &[Look], lim: &Limits) -> Vec<usize> {
    let d: Vec<f32> = (1..v.len()).map(|i| if v[i].lacks.is_some() || v[i - 1].lacks.is_some() { 0.0 } else { unlike(&v[i - 1], &v[i]) }).collect();
    (0..d.len())
        .filter(|i| {
            // (of four on each side the least but one: another cut may be near)
            let mut near: Vec<f32> = d[i.saturating_sub(4)..(i + 5).min(d.len())].to_vec();
            near.sort_by(f32::total_cmp);
            d[*i] > lim.flash && d[*i] > 4.0 * near[near.len() / 2]
        })
        .map(|i| i + 1)
        .collect()
}
/// Shots of a file that are shorter than `short` frames.
pub fn shots(v: &[Look], first: i64, lim: &Limits) -> Vec<Fault> {
    let c = cuts(v, lim);
    c.windows(2).filter(|w| ((w[1] - w[0]) as i64) < lim.short).map(|w| Fault::new("short", first + w[0] as i64, first + w[1] as i64, (w[1] - w[0]) as f64, lim.short as f64, format!("a shot of {} frames", w[1] - w[0]))).collect()
}
/// Pictures of a file that are shown twice although what is before and behind them moves: one that was lost stands behind each of them, or a wrong rate.
/// Where they come as a rule (animation on twos, film in a video rate: more than one in twelve) they are none.
pub fn repeated(v: &[Look], first: i64, lim: &Limits) -> Vec<Fault> {
    let n = v.len();
    // how much moves around a picture: the median of five on each side, so that a cut alone is no movement
    let median = |a: usize, b: usize| -> f32 {
        let mut x: Vec<f32> = v[a.max(1)..b.min(n)].iter().map(|l| l.change).collect();
        x.sort_by(f32::total_cmp);
        if x.len() < 3 { 0.0 } else { x[x.len() / 2] }
    };
    let moves = |i: usize| median(i.saturating_sub(5), i).min(median(i + 1, i + 6));
    let again = |i: usize| i > 1 && v[i].lacks.is_none() && v[i].top >= lim.black && moves(i) > lim.still * 4.0 && v[i].change < 0.12 * moves(i);
    // (a shot that stands between two cuts is another one, and no repetition)
    let cut = |i: usize, m: f32| i < n && v[i].change > 4.0 * m;
    let out: Vec<Fault> = stretches(n, again)
        .into_iter()
        .filter(|(a, b)| !cut(a - 1, moves(*a)) && !cut(*b, moves(b - 1)))
        .map(|(a, b)| Fault::new("duplicate", first + a as i64, first + b as i64, (b - a) as f64, 0.0, format!("{} picture{} shown again while the picture moves", b - a, if b - a == 1 { " is" } else { "s are" })))
        .collect();
    let shown: usize = out.iter().map(|f| (f.to - f.from) as usize).sum();
    let moving = (1..n).filter(|i| moves(*i) > lim.still * 4.0).count();
    if shown * 12 > moving { vec![] } else { out }
}
// ------------------------------------------------------------------ rules of what is heard
/// Faults of sound that begins at `first` frames, as ten milliseconds each. `expected`: there is something that should sound.
pub fn listened(v: &[Heard], first: i64, fps: f64, lim: &Limits, expected: bool) -> Vec<Fault> {
    let n = v.len();
    let at = |i: usize| first + (i as f64 / HOPS as f64 * fps).floor() as i64;
    let to = |i: usize| (first + (i as f64 / HOPS as f64 * fps - 1e-9).floor() as i64 + 1).max(first + 1);
    let mut out = vec![];
    // parts of a clipped passage that are less than a fifth of a second apart are one
    let mut full: Vec<(usize, usize, u32)> = vec![];
    for (a, b) in stretches(n, |i| v[i].full > 0) {
        let k = v[a..b].iter().map(|h| h.full).sum::<u32>();
        match full.last_mut() {
            Some(l) if a - l.1 < HOPS / 5 => (l.1, l.2) = (b, l.2 + k),
            _ => full.push((a, b, k)),
        }
    }
    for (a, b, k) in full {
        let peak = v[a..b].iter().map(|h| h.peak).fold(0.0, f32::max);
        out.push(Fault::new("clipping", at(a), to(b), 20.0 * peak.max(1e-6).log10() as f64, 0.0, format!("{k} samples at or above full scale")))
    }
    let quiet = |i: usize| v[i].level() < lim.silence_db;
    let (head, tail) = ((0..n).find(|i| !quiet(*i)), (0..n).rev().find(|i| !quiet(*i)));
    match (head, tail) {
        (Some(h), Some(t)) => {
            for (a, b) in stretches(n, quiet) {
                let secs = (b - a) as f64 / HOPS as f64;
                if a > h && b <= t && secs >= lim.silence_s {
                    out.push(Fault::new("silence", at(a), to(b), secs, lim.silence_s, format!("nothing is heard for {secs:.2} s")))
                }
            }
        }
        _ if expected && n > 0 => out.push(Fault::new("silence", at(0), to(n), n as f64 / HOPS as f64, 0.0, "nothing is heard at all".into())),
        _ => {}
    }
    // over 0.4 s each, where there is something to speak of
    let wide = HOPS * 2 / 5;
    let corr = |i: usize| -> Option<f32> {
        let (a, b) = (i.saturating_sub(wide / 2), (i + wide / 2).min(n));
        let (mut l, mut r, mut x) = (0f32, 0f32, 0f32);
        v[a..b].iter().for_each(|h| (l, r, x) = (l + h.l, r + h.r, x + h.lr));
        let k = (b - a).max(1) as f32;
        (l / k > 1e-5 && r / k > 1e-5).then(|| x / (l * r).sqrt())
    };
    let c: Vec<Option<f32>> = (0..n).map(corr).collect();
    for (a, b) in stretches(n, |i| c[i].is_some_and(|c| c < lim.phase)) {
        let secs = (b - a) as f64 / HOPS as f64;
        if secs >= lim.phase_s {
            let least = c[a..b].iter().flatten().fold(1f32, |m, x| m.min(*x));
            out.push(Fault::new("phase", at(a), to(b), least as f64, lim.phase as f64, format!("left and right are against each other for {secs:.2} s: correlation {least:.2}")))
        }
    }
    out
}
// ------------------------------------------------------------------ rules of a timeline
/// What shows from frame to frame: the highest clip with a picture of its own, and stretches without one.
pub struct Shown {
    pub runs: Vec<tools::Run>,
    pub gaps: Vec<(i64, i64)>,
}
/// Where the picture may stand still: titles, generators, stills, freezes, adjustments of nothing.
pub fn stands(p: &Project, s: &Shown) -> Vec<(i64, i64)> {
    let still = |c: &Clip| match c.kind {
        ClipKind::Media => c.freeze || c.speed.abs() < 1e-9 || p.media.get(&c.media).is_none_or(|m| m.info.is_still()),
        ClipKind::Compound | ClipKind::Multicam => false,
        _ => true,
    };
    let mut v: Vec<(i64, i64)> = s.runs.iter().filter(|r| still(&r.clip)).map(|r| (r.start, r.end)).collect();
    v.extend(&s.gaps);
    // (what a still begins with is compared with the picture before it)
    v
}
/// Frames of a timeline in a transition: what it shows there is made, flashes and black too.
pub fn made(q: &Sequence) -> Vec<(i64, i64)> {
    let f = |t: Time| q.rate.to_frame_round(t);
    let mut v = vec![];
    for c in q.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        if let Some(t) = c.head.as_ref().filter(|t| !t.off) {
            let before = t.dur.mul_f64(t.align as f64);
            v.push((f(c.start - before), f(c.start - before + t.dur)))
        }
        if let Some(t) = c.tail.as_ref().filter(|t| !t.off) {
            v.push((f(c.end() - t.dur), f(c.end())))
        }
    }
    v
}
/// The same in the timelines inside a timeline, at the frames where they show: media that are not there, holes, clips that are too short.
pub fn inside(p: &Project, q: &Sequence, (from, to): (i64, i64), lim: &Limits) -> Vec<Fault> {
    fn walk(p: &Project, outer: &Sequence, at: &dyn Fn(Time) -> Option<Time>, part: (Time, Time), depth: usize, lim: &Limits, out: &mut Vec<(Time, Time, Fault)>) {
        if depth >= MAX_NESTING {
            return;
        }
        for c in outer.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled && c.kind == ClipKind::Compound) {
            let Some(q) = p.seq(c.sequence) else { continue };
            // what of it shows
            let (a, b) = (c.start.max(part.0), c.end().min(part.1));
            if b <= a {
                continue;
            }
            let plain = !c.reverse && !c.freeze && c.remap.len() < 2 && c.speed > 0.0;
            let (lo, hi) = if plain { (c.source_time(a), c.source_time(b - Time(1)) + Time(1)) } else { c.source_range() };
            // a time inside, at the place of the outermost timeline where it shows
            let place = |t: Time| -> Option<Time> { if plain { at(c.start + (t - c.src_in).mul_f64(1.0 / c.speed)) } else { None } };
            let f = |t: Time| q.rate.to_frame_round(t);
            let range = (f(lo).max(0), f(hi).min(q.frame_count()));
            let (runs, gaps) = tools::runs(q, range.0, range.1);
            for x in laid(p, q, &Shown { runs, gaps }, range, lim).into_iter().filter(|x| matches!(x.rule, "gap" | "offline" | "short")) {
                let (s, e) = (q.rate.from_frame(x.from).max(lo), q.rate.from_frame(x.to).min(hi));
                let whole = (at(a).unwrap_or(part.0), at(b).unwrap_or(part.1));
                let (s, e) = (place(s).unwrap_or(whole.0), place(e).unwrap_or(whole.1));
                out.push((s, e, Fault { text: format!("{} (inside '{}')", x.text, q.name), ..x }))
            }
            walk(p, q, &place, (lo, hi), depth + 1, lim, out)
        }
    }
    let mut out = vec![];
    let r = q.rate;
    walk(p, q, &|t| Some(t), (r.from_frame(from), r.from_frame(to)), 1, lim, &mut out);
    out.into_iter().map(|(s, e, x)| Fault { from: r.to_frame_round(s), to: r.to_frame_round(e).max(r.to_frame_round(s) + 1), ..x }).filter(|x| x.to > from && x.from < to).collect()
}
/// Gaps, media that are not there, clips that are too short, footage that is shown twice.
pub fn laid(p: &Project, q: &Sequence, s: &Shown, (from, to): (i64, i64), lim: &Limits) -> Vec<Fault> {
    let f = |t: Time| q.rate.to_frame_round(t);
    let mut out = vec![];
    // a title on nothing is meant
    let titled = |a: i64, b: i64| q.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).any(|c| c.enabled && c.kind == ClipKind::Title && f(c.start) <= a && f(c.end()) >= b);
    // (a timeline of sound has no picture that could have gaps)
    let pictures = q.video.iter().any(|t| !t.muted && !t.clips.is_empty());
    for (a, b) in s.gaps.iter().filter(|g| pictures && !titled(g.0, g.1)) {
        out.push(Fault::new("gap", *a, *b, (b - a) as f64, 0.0, format!("nothing is on any picture track for {} frames", b - a)))
    }
    let tracks: Vec<&TrackRef> = q.tracks().filter(|t| !t.muted && t.kind != TrackKind::Subtitle).collect();
    for t in &tracks {
        for c in t.clips.iter().filter(|c| c.enabled && f(c.start) < to && f(c.end()) > from) {
            let (a, b) = (f(c.start).max(from), f(c.end()).min(to));
            if c.kind == ClipKind::Media {
                let m = p.media.get(&c.media);
                if m.is_none_or(|m| m.offline || !std::path::Path::new(&m.path).exists()) {
                    let name = m.map_or("its media".to_string(), |m| m.name.clone());
                    out.push(Fault::new("offline", a, b, (b - a) as f64, 0.0, format!("{name} is not there")).of(&[c.id]))
                }
            }
            let len = f(c.end()) - f(c.start);
            if t.kind == TrackKind::Video && len < lim.short && c.kind != ClipKind::Adjustment {
                out.push(Fault::new("short", f(c.start), f(c.end()), len as f64, lim.short as f64, format!("{} frames long", len)).of(&[c.id]))
            }
        }
    }
    // pictures only: music and room tone are laid out more than once on purpose
    let shows: Vec<&ClipRef> = q.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled && c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| !m.info.is_still())).collect();
    for (i, a) in shows.iter().enumerate() {
        for b in &shows[i + 1..] {
            if a.media != b.media || a.freeze || b.freeze {
                continue;
            }
            let (x, y) = (a.src_in.max(b.src_in), (a.src_in + a.source_span()).min(b.src_in + b.source_span()));
            let secs = (y - x).secs();
            if secs >= lim.duplicate_s {
                let (e, l) = if a.start <= b.start { (a, b) } else { (b, a) };
                let (u, w) = (f(l.start), f(l.end()));
                if u < to && w > from {
                    out.push(Fault::new("duplicate", u.max(from), w.min(to), secs, lim.duplicate_s, format!("{secs:.2} s of it are shown before, at frame {}", f(e.start))).of(&[l.id, e.id]))
                }
            }
        }
    }
    out
}
/// Faults in order; a fault that only says again what another one says is left out: black in a gap, a flash that is a clip that is too short.
pub fn settled(mut v: Vec<Fault>) -> Vec<Fault> {
    let inside = |a: &Fault, b: &Fault| a.from >= b.from && a.to <= b.to;
    let all = v.clone();
    v.retain(|f| match f.rule {
        "black" | "frozen" => !all.iter().any(|g| matches!(g.rule, "gap" | "offline") && inside(f, g)),
        // two cuts with the same shot around them are one flash
        "short" if f.clips.is_empty() => !all.iter().any(|g| matches!(g.rule, "flash" | "black") && inside(f, g)),
        "flash" => !all.iter().any(|g| (g.rule == "short" && !g.clips.is_empty() || matches!(g.rule, "gap" | "offline" | "black")) && inside(f, g)),
        "duplicate" if f.clips.is_empty() => !all.iter().any(|g| matches!(g.rule, "flash" | "frozen" | "black") && inside(f, g)),
        // a picture that is missing is told once, by its clip
        "offline" if f.clips.is_empty() => !all.iter().any(|g| g.rule == "offline" && !g.clips.is_empty() && inside(f, g)),
        _ => true,
    });
    let rank = |r: &str| RULES.iter().position(|x| x.0 == r).unwrap_or(99);
    v.sort_by_key(|f| (f.from, rank(f.rule), f.to));
    v
}
/// A file as a timeline of its own: code values as they are written, nothing made of them.
pub fn file(app: &App, path: &std::path::Path) -> Result<(MediaItem, ProjectRef, SequenceRef)> {
    let mut m = pn_engine::import::item(path)?;
    m.id = u64::MAX / 2;
    m.pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
    let (p, s) = pn_engine::analysis::source_timeline(&app.project(), &m);
    Ok((m, p, s))
}
