//! A border around a photo on its way out: white, black, of the photo itself or like an instant film, with what its camera says of it; and a shape for the whole. The photo keeps every pixel: the
//! border lies around it.
use super::*;
use super::out::{Laid, Over};
use rayon::prelude::*;

pub const KINDS: &[&str] = &["none", "strip", "strip_dark", "white", "black", "blur", "instant"];
/// Shapes that are offered; any other of two numbers is taken too.
pub const SHAPES: &[&str] = &["1:1", "4:5", "3:4", "2:3", "9:16", "5:4", "4:3", "3:2", "16:9"];
/// What stands for something of the photo in the words of a border.
pub const WORDS: &[&str] = &["camera", "lens", "focal", "aperture", "shutter", "iso", "date", "time", "title", "artist", "name"];

#[derive(Copy, Clone, Debug, PartialEq)]
enum Kind {
    /// A strip below the photo, white or black: camera and lens on the left, how it was taken on the right.
    Strip(bool),
    /// All around it, white or black: two lines below it.
    Plain(bool),
    /// The photo itself, out of focus, behind it.
    Blur,
    Instant,
}
/// The border that a call asks for.
#[derive(Clone, Debug)]
pub(super) struct Border {
    kind: Kind,
    /// Width to height of the whole.
    shape: Option<f64>,
    /// Its words, between what divides them; none: those of its kind.
    words: Option<String>,
}
pub(super) fn of(a: &Args) -> Result<Option<Border>> {
    let k = a.str("border").unwrap_or("none");
    let kind = match k {
        "" | "none" => None,
        "strip" => Some(Kind::Strip(false)),
        "strip_dark" => Some(Kind::Strip(true)),
        "white" => Some(Kind::Plain(false)),
        "black" => Some(Kind::Plain(true)),
        "blur" => Some(Kind::Blur),
        "instant" => Some(Kind::Instant),
        _ => bail!("border: '{k}' is none of {}", KINDS.join(", ")),
    };
    let shape = match a.str("border_shape").map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(s.split_once(':').and_then(|(x, y)| Some(x.trim().parse::<f64>().ok()? / y.trim().parse::<f64>().ok()?)).filter(|r| (0.2..=5.0).contains(r)).with_context(|| format!("border_shape: '{s}' is no shape; {} or another one of two numbers", SHAPES.join(", ")))?),
        None => None,
    };
    let words = a.str("border_words").filter(|w| !w.trim().is_empty());
    if let Some(w) = words {
        let known = || WORDS.iter().map(|w| format!("{{{w}}}")).collect::<Vec<_>>().join(" ");
        if let Some(x) = pn_engine::burnin::words(w).into_iter().find(|x| !WORDS.contains(x)) {
            bail!("border_words: {{{x}}} stands for nothing; use {}", known())
        }
    }
    // (a shape alone is a white border without words)
    let (kind, words) = match (kind, shape) {
        (None, None) => return Ok(None),
        (None, Some(_)) => (Kind::Plain(false), Some("none")),
        (Some(k), _) => (k, words),
    };
    Ok(Some(Border { kind, shape, words: words.map(str::to_string) }))
}

// ------------------------------------------------------------------ what its camera says
/// A camera as people call it: "NIKON Z f" is a Nikon Zf, "ILCE-7RM5" a Sony α7R V.
pub(super) fn camera(make: &str, model: &str) -> String {
    let (make, model) = (make.trim(), model.trim());
    let roman = |n: &str| match n { "2" => " II", "3" => " III", "4" => " IV", "5" => " V", "6" => " VI", _ => "" };
    if let Some(m) = model.strip_prefix("ILCE-") {
        let (of, n) = match m.rsplit_once('M') { Some((of, n)) if !roman(n).is_empty() => (of, roman(n)), _ => (m, "") };
        return format!("Sony α{of}{n}");
    }
    if let Some(m) = model.strip_prefix("NIKON Z").map(|m| m.trim_start_matches([' ', '_'])) {
        let (of, n) = match m.rsplit_once('_') { Some((of, n)) if !roman(n).is_empty() => (of, roman(n).trim_start()), _ => (m, "") };
        return format!("Nikon Z{of}{n}");
    }
    // (cameras of drones are called by a number)
    let drone = [("FC8482", "DJI Mini 4 Pro"), ("FC3582", "DJI Mini 3 Pro")];
    if let Some(d) = drone.iter().find(|d| d.0 == model) {
        return d.1.into();
    }
    let first = make.split_whitespace().next().unwrap_or("");
    let has = |m: &str| !first.is_empty() && m.to_lowercase().starts_with(&first.to_lowercase());
    match (model.is_empty(), first.is_empty() || first == "Apple" || has(model)) {
        (true, _) => make.into(),
        (_, true) => model.into(),
        _ => {
            // a maker that shouts its name (SONY, OLYMPUS) is not shouted here; FUJIFILM and DJI are called so
            let quiet = first.len() > 3 && first != "FUJIFILM" && first.chars().all(|c| c.is_ascii_uppercase());
            format!("{} {model}", if quiet { format!("{}{}", &first[..1], first[1..].to_lowercase()) } else { first.into() })
        }
    }
}
pub(super) fn word(m: &MediaItem, w: &str) -> String {
    let says = |k: &str| m.info.meta.get(k).map_or("", |v| v.trim());
    let date = || {
        let d = says("date");
        let (day, time) = d.split_once(['T', ' ']).unwrap_or((d, ""));
        (day.replace([':', '-'], "."), time.get(..5).unwrap_or("").to_string())
    };
    match w {
        "camera" => camera(says("camera.make"), says("camera.model")),
        "lens" => says("lens").into(),
        "focal" => says("focal_length").replace(' ', ""),
        "aperture" => says("aperture").into(),
        "shutter" => match says("shutter") { "" => String::new(), t => format!("{}s", t.trim_end_matches('s').trim_end()) },
        "iso" => match says("iso") { "" => String::new(), n => format!("ISO {n}") },
        "date" => date().0,
        "time" => date().1,
        "title" => m.field("title").into(),
        "artist" => m.field("artist").into(),
        _ => m.name.rsplit_once('.').map_or(m.name.as_str(), |x| x.0).into(),
    }
}
impl Border {
    /// Its words of a photo: those of a strip on the left, below them, on the right, below them; of another one the first line and the second.
    fn says(&self, m: &MediaItem) -> Vec<String> {
        let own = match self.kind {
            Kind::Strip(_) => "{camera}|{lens}|{focal}  {aperture}  {shutter}  {iso}|{date}",
            Kind::Plain(_) | Kind::Blur => "{camera}|{focal}  {aperture}  {shutter}  {iso}",
            Kind::Instant => if m.field("title").is_empty() { "{date}" } else { "{title}" },
        };
        let all = self.words.as_deref().unwrap_or(own);
        if all.trim() == "none" {
            return vec![];
        }
        let most = if matches!(self.kind, Kind::Strip(_)) { 4 } else { 2 };
        all.splitn(most, '|').map(|t| {
            let mut t = t.to_string();
            WORDS.iter().for_each(|w| if t.contains(&format!("{{{w}}}")) { t = t.replace(&format!("{{{w}}}"), &word(m, w)) });
            // (what the photo does not say leaves no hole)
            t.split("  ").map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ")
        }).collect()
    }
}

// ------------------------------------------------------------------ where everything lies
#[derive(Clone, Debug, PartialEq)]
struct Word {
    text: String,
    /// Where it begins (0), where its middle is (1) or where it ends (2), and the middle of its height; how large: all in pixels.
    at: (f64, f64),
    side: usize,
    px: f64,
    bold: bool,
    color: [f32; 4],
}
#[derive(Clone, Debug)]
pub(super) struct Lay {
    pub size: (u32, u32),
    /// Where the photo lies in it, and how large it is there.
    at: (u32, u32),
    pub photo: (u32, u32),
    radius: f32,
    shade: f32,
    words: Vec<Word>,
}
/// How wide a line is, against its height.
fn wide(t: &str, bold: bool) -> f64 {
    let of = |c: char| match c {
        ' ' => 0.27,
        c if c as u32 >= 0x2e80 => 1.0,
        '.' | ',' | ':' | ';' | 'i' | 'l' | 'j' | '/' | '|' | '(' | ')' | '\'' => 0.34,
        'm' | 'w' | 'M' | 'W' => 0.9,
        c if c.is_uppercase() || c.is_ascii_digit() => 0.67,
        _ => 0.57,
    };
    t.chars().map(of).sum::<f64>() * if bold { 1.06 } else { 1.0 }
}
impl Border {
    /// Left, top, right and below, of a photo whose shorter side is 1.
    fn margins(&self, said: bool) -> [f64; 4] {
        match self.kind {
            Kind::Strip(_) => [0.0, 0.0, 0.0, 0.115],
            Kind::Plain(_) => [0.05, 0.05, 0.05, if said { 0.16 } else { 0.05 }],
            Kind::Blur => [0.08, 0.08, 0.08, if said { 0.19 } else { 0.08 }],
            Kind::Instant => [0.06, 0.06, 0.06, 0.22],
        }
    }
    /// The whole of a photo of so many pixels: its size, and where the photo lies.
    fn whole(&self, w: f64, h: f64, said: bool) -> (f64, f64, f64, f64) {
        let [l, t, r, b] = self.margins(said).map(|m| m * w.min(h));
        let (mut tw, mut th, mut x, mut y) = (w + l + r, h + t + b, l, t);
        if let Some(s) = self.shape {
            let (fw, fh) = (tw.max(th * s), th.max(tw / s));
            (x, y) = (x + (fw - tw) / 2.0, y + (fh - th) / 2.0);
            (tw, th) = (fw, fh)
        }
        (tw, th, x, y)
    }
    pub fn size(&self, m: &MediaItem, w: u32, h: u32) -> (u32, u32) {
        let said = self.says(m).iter().any(|t| !t.is_empty());
        let (tw, th, _, _) = self.whole(w as f64, h as f64, said);
        (tw.round() as u32, th.round() as u32)
    }
    /// A photo of w x h pixels in a picture of so many.
    pub fn lay(&self, m: &MediaItem, w: u32, h: u32, size: (u32, u32)) -> Lay {
        let says = self.says(m);
        let says = |i: usize| says.get(i).map_or("", String::as_str).to_string();
        let said = (0..4).any(|i| !says(i).is_empty());
        let (tw, th, x, y) = self.whole(w as f64, h as f64, said);
        let k = (size.0 as f64 / tw.round()).min(size.1 as f64 / th.round());
        let (pw, ph) = (((w as f64 * k).round() as u32).clamp(1, size.0), ((h as f64 * k).round() as u32).clamp(1, size.1));
        let at = (((x * k).round() as u32).min(size.0 - pw), ((y * k).round() as u32).min(size.1 - ph));
        let s = pw.min(ph) as f64;
        let below = self.margins(said)[3] * s;
        let (left, right, top) = (at.0 as f64, (at.0 + pw) as f64, (at.1 + ph) as f64);
        let grey = |v: f32, a: f32| [v, v, v, a];
        let mut words = vec![];
        let mut put = |text: String, x: f64, y: f64, side: usize, px: f64, bold: bool, color: [f32; 4], room: f64| {
            if !text.is_empty() {
                words.push(Word { px: px.min(room / wide(&text, bold).max(0.1)), text, at: (x, y), side, bold, color })
            }
        };
        match self.kind {
            Kind::Strip(dark) => {
                let (first, second) = if dark { (grey(0.96, 1.0), grey(0.62, 1.0)) } else { (grey(0.08, 1.0), grey(0.45, 1.0)) };
                let pad = below * 0.4;
                for (side, (a, b)) in [(0, (says(0), says(1))), (2, (says(2), says(3)))] {
                    let x = if side == 0 { left + pad } else { right - pad };
                    let room = (right - left) * 0.5 - pad * 1.2;
                    let both = !a.is_empty() && !b.is_empty();
                    put(a, x, top + below * if both { 0.36 } else { 0.5 }, side, below * 0.27, true, first, room);
                    put(b, x, top + below * if both { 0.68 } else { 0.5 }, side, below * 0.19, false, second, room)
                }
            }
            Kind::Plain(_) | Kind::Blur => {
                let (first, second) = match self.kind {
                    Kind::Plain(false) => (grey(0.08, 1.0), grey(0.45, 1.0)),
                    Kind::Plain(true) => (grey(0.96, 1.0), grey(0.62, 1.0)),
                    _ => (grey(1.0, 1.0), grey(1.0, 0.82)),
                };
                let (a, b) = (says(0), says(1));
                let (mid, room) = ((left + right) / 2.0, (right - left) * 0.96);
                let both = !a.is_empty() && !b.is_empty();
                put(a, mid, top + below * if both { 0.4 } else { 0.5 }, 1, s * 0.036, true, first, room);
                put(b, mid, top + below * if both { 0.68 } else { 0.5 }, 1, s * 0.026, false, second, room)
            }
            Kind::Instant => {
                let (a, b) = (says(0), says(1));
                let (mid, room) = ((left + right) / 2.0, (right - left) * 0.96);
                let both = !b.is_empty();
                put(a, mid, top + below * if both { 0.4 } else { 0.48 }, 1, s * 0.044, false, grey(0.2, 1.0), room);
                put(b, mid, top + below * 0.68, 1, s * 0.026, false, grey(0.45, 1.0), room)
            }
        }
        let soft = self.kind == Kind::Blur;
        Lay { size, at, photo: (pw, ph), radius: if soft { (s * 0.018) as f32 } else { 0.0 }, shade: if soft { (s * 0.045) as f32 } else { 0.0 }, words }
    }
    /// The photo is needed whole before the first row of its border can be drawn.
    pub fn of_photo(&self) -> bool {
        self.kind == Kind::Blur
    }
}

// ------------------------------------------------------------------ drawing it
/// A picture that is large and soft, of a few pixels.
struct Soft {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}
impl Soft {
    const LONG: f64 = 56.0;
    fn of(i: &pn_media::Image) -> Soft {
        let k = Soft::LONG / i.w.max(i.h) as f64;
        let (w, h) = (((i.w as f64 * k).round() as usize).max(2), ((i.h as f64 * k).round() as usize).max(2));
        let mut px: Vec<[f32; 3]> = (0..w * h).into_par_iter().map(|n| {
            let part = |n: usize, of: usize, from: u32| { let a = n * from as usize / of; a..((n + 1) * from as usize / of).max(a + 1).min(from as usize) };
            let (xs, ys) = (part(n % w, w, i.w), part(n / w, h, i.h));
            // (some of it stands for all of it)
            let step = |r: &std::ops::Range<usize>| (r.len() / 24).max(1);
            let (mut sum, mut count) = ([0f32; 3], 0f32);
            for y in ys.clone().step_by(step(&ys)) {
                for x in xs.clone().step_by(step(&xs)) {
                    let p = i.px[y * i.w as usize + x];
                    (0..3).for_each(|c| sum[c] += p[c].clamp(0.0, 1.0));
                    count += 1.0
                }
            }
            sum.map(|s| s / count.max(1.0))
        }).collect();
        for _ in 0..3 {
            let was = px.clone();
            px = (0..w * h).map(|n| {
                let (x, y) = ((n % w) as isize, (n / w) as isize);
                let mut sum = [0f32; 3];
                for (dx, dy) in (-2..=2).flat_map(|y| (-2..=2).map(move |x| (x, y))) {
                    let p = was[(y + dy as isize).clamp(0, h as isize - 1) as usize * w + (x + dx as isize).clamp(0, w as isize - 1) as usize];
                    (0..3).for_each(|c| sum[c] += p[c] / 25.0)
                }
                sum
            }).collect()
        }
        Soft { w, h, px }
    }
    /// At a place, 0..1: a curve through many of its pixels, which has no edges.
    fn at(&self, u: f64, v: f64) -> [f32; 3] {
        let basis = |t: f32| { let s = 1.0 - t; [s * s * s / 6.0, (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0, (4.0 - 6.0 * s * s + 3.0 * s * s * s) / 6.0, t * t * t / 6.0] };
        let (x, y) = (u * self.w as f64 - 0.5, v * self.h as f64 - 0.5);
        let (bx, by) = (basis(x.rem_euclid(1.0) as f32), basis(y.rem_euclid(1.0) as f32));
        let (x, y) = (x.floor() as isize, y.floor() as isize);
        let mut o = [0f32; 3];
        for j in 0..4 {
            for i in 0..4 {
                let p = self.px[(y + j - 1).clamp(0, self.h as isize - 1) as usize * self.w + (x + i - 1).clamp(0, self.w as isize - 1) as usize];
                (0..3).for_each(|c| o[c] += p[c] * bx[i as usize] * by[j as usize])
            }
        }
        o
    }
}
enum Back {
    Flat([f32; 4]),
    Soft(Soft),
}
/// The rows of a photo become those of the whole.
pub(super) struct Around {
    lay: Lay,
    back: Back,
    over: Option<Over>,
}
impl Around {
    /// `photo`: where the border is made of it (`Border::of_photo`).
    pub fn of(app: &App, p: &ProjectRef, b: &Border, lay: Lay, space: &str, rate: FrameRate, photo: Option<&pn_media::Image>) -> Result<Around> {
        let (w, h) = lay.size;
        let laid = |size: (u32, u32), clips: Vec<Clip>, clear: bool, take: &mut dyn FnMut(usize, &[[f32; 4]])| super::out::laid(app, p, Laid { size, space, rate, at: Time::ZERO, clear }, vec![], clips, take);
        let clip = |kind: ClipKind| Clip { kind, start: Time::ZERO, dur: rate.frame_dur() * 2, name: "Border".into(), ..Default::default() };
        let back = match (b.kind, photo) {
            (Kind::Blur, Some(i)) => Back::Soft(Soft::of(i)),
            (k, _) => {
                let v = match k {
                    Kind::Strip(true) | Kind::Plain(true) | Kind::Blur => [0.0, 0.0, 0.0, 1.0],
                    Kind::Instant => [0.965, 0.955, 0.93, 1.0],
                    _ => [1.0; 4],
                };
                // (what the program draws has the colours of the file: so has this)
                let mut c = clip(ClipKind::Generator);
                c.generator = "solid".into();
                c.gen_params.set(schemas::generator("solid").context("solid")?, "color", v, None)?;
                let mut got = v;
                laid((16, 16), vec![c], false, &mut |_, px| got = px[px.len() / 2])?;
                Back::Flat(got)
            }
        };
        let mut over = None;
        if !lay.words.is_empty() {
            let pt = 1080.0 / w.min(h) as f64;
            let clips = lay.words.iter().map(|x| {
                let mut c = clip(ClipKind::Title);
                c.gen_params.set_text("text", &x.text);
                let one = |v: f64| [v as f32, 0.0, 0.0, 0.0];
                for (id, v) in [("size", one((x.px * pt).clamp(1.0, 2000.0))), ("weight", one(if x.bold { 600.0 } else { 400.0 })), ("color", x.color), ("align", one(x.side as f64)), ("valign", one(1.0)), ("max_width", one(4.0)), ("position", [(x.at.0 / w as f64) as f32, (x.at.1 / h as f64) as f32, 0.0, 0.0])] {
                    c.gen_params.set(schemas::title(), id, v, None)?
                }
                Ok(c)
            }).collect::<Result<Vec<Clip>>>()?;
            let mut o = Over::new(w as usize);
            laid((w, h), clips, true, &mut |from, px| o.put(from, px))?;
            over = Some(o)
        }
        Ok(Around { lay, back, over })
    }
    /// Rows of the whole from `y` on, with those of the photo that lie in them.
    fn draw(&self, y: usize, n: usize, photo: Option<(usize, &[[f32; 4]])>) -> Vec<[f32; 4]> {
        let l = &self.lay;
        let (w, h) = (l.size.0 as usize, l.size.1 as usize);
        let (pw, ph) = (l.photo.0 as usize, l.photo.1 as usize);
        let (x0, y0) = (l.at.0 as usize, l.at.1 as usize);
        let mut out = vec![[0f32; 4]; w * n];
        // the photo covers all of the whole that a soft one is seen in, from its middle out
        let k = (w as f64 / pw as f64).max(h as f64 / ph as f64);
        let (uw, vh) = (pw as f64 * k, ph as f64 * k);
        // how far outside of the photo with its round corners, in pixels
        let far = |x: f32, y: f32, r: f32| {
            let (hw, hh) = (pw as f32 / 2.0, ph as f32 / 2.0);
            let (dx, dy) = ((x - x0 as f32 - hw).abs() - hw + r, (y - y0 as f32 - hh).abs() - hh + r);
            (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r
        };
        out.par_chunks_mut(w).enumerate().for_each(|(i, row)| {
            let y = y + i;
            let mine = photo.filter(|(from, px)| y >= y0 + from && y < y0 + from + px.len() / pw).map(|(from, px)| &px[(y - y0 - from) * pw..][..pw]);
            for (x, o) in row.iter_mut().enumerate() {
                let inside = mine.filter(|_| x >= x0 && x < x0 + pw).map(|r| r[x - x0]);
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cover = match inside { Some(_) if l.radius > 0.0 => (0.5 - far(cx, cy, l.radius)).clamp(0.0, 1.0), Some(_) => 1.0, None => 0.0 };
                let mut v = [0f32, 0.0, 0.0, 1.0];
                if cover < 1.0 {
                    v = match &self.back {
                        Back::Flat(v) => *v,
                        Back::Soft(s) => {
                            let c = s.at(0.5 + (x as f64 + 0.5 - w as f64 / 2.0) / uw, 0.5 + (y as f64 + 0.5 - h as f64 / 2.0) / vh);
                            // (less than a step of eight bits, so that it has none)
                            let dust = ((x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77)).wrapping_mul(0xc2b2_ae3d) >> 16;
                            let dust = (dust as f32 / 65536.0 - 0.5) / 255.0;
                            [c[0] * 0.7 + dust, c[1] * 0.7 + dust, c[2] * 0.7 + dust, 1.0]
                        }
                    };
                    if l.shade > 0.0 {
                        let d = far(cx, cy - l.shade * 0.2, l.radius).max(0.0) / l.shade;
                        let dark = 1.0 - 0.45 * (-2.5 * d * d).exp();
                        (0..3).for_each(|c| v[c] = v[c].max(0.0) * dark)
                    }
                }
                *o = match inside { Some(p) => [0, 1, 2, 3].map(|c| if c == 3 { 1.0 } else { p[c] * cover + v[c] * (1.0 - cover) }), None => v }
            }
        });
        if let Some(o) = &self.over {
            o.lie(y, &mut out)
        }
        out
    }
    /// Rows of the photo, behind those before them: those of the whole that can be drawn now go on.
    pub fn put(&self, from: usize, px: &[[f32; 4]], give: &mut dyn FnMut(usize, &[[f32; 4]])) {
        const ROWS: usize = 128;
        let l = &self.lay;
        let (y0, ph, h) = (l.at.1 as usize, l.photo.1 as usize, l.size.1 as usize);
        let rows = px.len() / l.photo.0 as usize;
        let mut go = |a: usize, b: usize, photo| (a..b).step_by(ROWS).for_each(|y| give(y, &self.draw(y, ROWS.min(b - y), photo)));
        if from == 0 {
            go(0, y0, None)
        }
        go(y0 + from, y0 + from + rows, Some((from, px)));
        if from + rows >= ph {
            go(y0 + ph, h, None)
        }
    }
    pub fn whole(&self, i: &pn_media::Image) -> pn_media::Image {
        let (w, h) = self.lay.size;
        let mut px = vec![[0f32; 4]; w as usize * h as usize];
        self.put(0, &i.px, &mut |from, rows| px[from * w as usize..][..rows.len()].copy_from_slice(rows));
        pn_media::Image { w, h, px, color_space: i.color_space.clone() }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn photo() -> MediaItem {
        let mut m = MediaItem { name: "DSC_0042.NEF".into(), ..Default::default() };
        for (k, v) in [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("lens", "NIKKOR Z 40mm f/2(SE)"), ("iso", "100"), ("shutter", "1/250"), ("aperture", "f/2"), ("focal_length", "40 mm"), ("date", "2026:12:10 16:41:22")] {
            m.info.meta.insert(k.into(), v.into());
        }
        m
    }
    fn asked(v: Value) -> Border {
        of(&Args::new(v).unwrap()).unwrap().unwrap()
    }
    #[test]
    fn cameras_are_called_as_people_call_them() {
        for (make, model, name) in [
            ("NIKON CORPORATION", "NIKON Z f", "Nikon Zf"), ("NIKON CORPORATION", "NIKON Z 8", "Nikon Z8"), ("NIKON CORPORATION", "NIKON Z6_3", "Nikon Z6III"), ("NIKON CORPORATION", "NIKON D850", "NIKON D850"),
            ("SONY", "ILCE-7RM5", "Sony α7R V"), ("SONY", "ILCE-7M4", "Sony α7 IV"), ("SONY", "ILCE-6700", "Sony α6700"), ("SONY", "ILCE-1", "Sony α1"), ("SONY", "DSC-RX100M7", "Sony DSC-RX100M7"),
            ("DJI", "FC8482", "DJI Mini 4 Pro"), ("Apple", "iPhone 17 Pro", "iPhone 17 Pro"), ("Canon", "Canon EOS R5", "Canon EOS R5"), ("FUJIFILM", "X-T5", "FUJIFILM X-T5"), ("", "X", "X"), ("Leica Camera AG", "", "Leica Camera AG"), ("", "", ""),
        ] {
            assert_eq!(camera(make, model), name)
        }
    }
    #[test]
    fn a_photo_says_how_it_was_taken() {
        let m = photo();
        assert_eq!(asked(json!({"border": "strip"})).says(&m), ["Nikon Zf", "NIKKOR Z 40mm f/2(SE)", "40mm  f/2  1/250s  ISO 100", "2026.12.10"]);
        assert_eq!(asked(json!({"border": "white"})).says(&m), ["Nikon Zf", "40mm  f/2  1/250s  ISO 100"]);
        assert_eq!(asked(json!({"border": "instant"})).says(&m), ["2026.12.10"]);
        assert_eq!(asked(json!({"border": "white", "border_words": "{name} · {time}"})).says(&m), ["DSC_0042 · 16:41"]);
        assert!(asked(json!({"border": "white", "border_words": "none"})).says(&m).is_empty());
        // one that does not say it: nothing, and no holes
        let mut m = photo();
        m.info.meta.remove("aperture");
        assert_eq!(asked(json!({"border": "white"})).says(&m)[1], "40mm  1/250s  ISO 100");
        assert!(asked(json!({"border": "strip"})).says(&MediaItem::default()).iter().all(String::is_empty));
        let bad = |v: Value| of(&Args::new(v).unwrap()).unwrap_err().to_string();
        assert!(bad(json!({"border": "gold"})).contains("strip_dark") && bad(json!({"border": "white", "border_shape": "wide"})).contains("16:9") && bad(json!({"border": "white", "border_words": "{nope}"})).contains("{camera}"));
        assert!(of(&Args::new(json!({})).unwrap()).unwrap().is_none() && of(&Args::new(json!({"border": "none"})).unwrap()).unwrap().is_none());
    }
    /// The photo is never made smaller by its border, nothing of it is covered, every word lies on the border, and the whole has the shape that is asked for.
    #[test]
    fn everything_has_its_place() {
        let m = photo();
        for kind in &KINDS[1..] {
            for shape in ["", "1:1", "4:5", "9:16", "16:9", "3:4"] {
                for (w, h) in [(6048u32, 4032u32), (4032, 6048), (3000, 3000), (9000, 3000), (40, 30)] {
                    let b = asked(json!({"border": kind, "border_shape": shape}));
                    let size = b.size(&m, w, h);
                    let l = b.lay(&m, w, h, size);
                    assert_eq!((l.size, l.photo), (size, (w, h)), "{kind} {shape} {w}x{h}");
                    assert!(l.at.0 + w <= size.0 && l.at.1 + h <= size.1);
                    if let Some((a, b)) = shape.split_once(':') {
                        let r = a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap();
                        assert!((size.0 as f64 - size.1 as f64 * r).abs() <= 1.0 + r, "{kind} {shape} {size:?}")
                    }
                    let mut ends = vec![];
                    for x in &l.words {
                        let long = wide(&x.text, x.bold) * x.px;
                        let from = x.at.0 - long * [0.0, 0.5, 1.0][x.side];
                        assert!(from >= l.at.0 as f64 - 1.0 && from + long <= (l.at.0 + w) as f64 + 1.0, "{kind} {shape} {w}x{h} {x:?}");
                        assert!(x.at.1 - x.px * 0.6 >= (l.at.1 + h) as f64 && x.at.1 + x.px * 0.6 <= size.1 as f64, "{kind} {shape} {w}x{h} {x:?} in {size:?}");
                        ends.push((x.side, from, from + long))
                    }
                    // the two sides of a strip do not meet
                    let left = ends.iter().filter(|e| e.0 == 0).map(|e| e.2).fold(0.0, f64::max);
                    assert!(ends.iter().filter(|e| e.0 == 2).all(|e| e.1 > left), "{kind} {shape} {w}x{h}");
                    // smaller: the whole is as large as it is asked for, and the photo fits into it
                    let small = ((size.0 / 3).max(1), (size.1 / 3).max(1));
                    let l = b.lay(&m, w, h, small);
                    assert!(l.size == small && l.at.0 + l.photo.0 <= small.0 && l.at.1 + l.photo.1 <= small.1)
                }
            }
        }
    }
    /// Rows that come some at a time become what they become at once; each pixel of the photo is where it belongs.
    #[test]
    fn the_photo_lies_in_it() {
        let m = photo();
        let (w, h) = (60u32, 40u32);
        let px: Vec<[f32; 4]> = (0..w * h).map(|i| [(i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.3, 1.0]).collect();
        let i = pn_media::Image { w, h, px, color_space: "srgb".into() };
        for (kind, flat) in [("white", true), ("blur", false)] {
            let b = asked(json!({"border": kind, "border_words": "none"}));
            let l = b.lay(&m, w, h, b.size(&m, w, h));
            let a = Around { back: if flat { Back::Flat([1.0; 4]) } else { Back::Soft(Soft::of(&i)) }, over: None, lay: l.clone() };
            let o = a.whole(&i);
            assert_eq!((o.w, o.h), l.size);
            let at = |x: u32, y: u32| o.px[(y * o.w + x) as usize];
            assert_eq!(at(l.at.0 + 30, l.at.1 + 20), i.px[20 * 60 + 30]);
            if flat {
                assert!(at(0, 0) == [1.0; 4] && at(o.w - 1, o.h - 1) == [1.0; 4] && at(l.at.0, l.at.1) == i.px[0])
            } else {
                // darker than the photo, and of its colours: red on the right
                assert!(at(o.w - 1, o.h / 2)[0] > at(0, o.h / 2)[0] && at(o.w - 1, o.h / 2)[0] < 0.8, "{:?}", at(o.w - 1, o.h / 2))
            }
            for n in [1, 7, 40] {
                let mut got = vec![];
                i.px.chunks(n * w as usize).enumerate().for_each(|(k, r)| a.put(k * n, r, &mut |from, px| {
                    assert_eq!(from * o.w as usize, got.len());
                    got.extend_from_slice(px)
                }));
                assert!(got == o.px, "{kind} {n}")
            }
        }
    }
}
