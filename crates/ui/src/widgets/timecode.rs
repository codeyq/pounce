//! Timecode display (C-52), jog strip and shuttle (C-51).
use super::time::TimeBase;
use super::typed::Typed;
use super::*;
use crate::core::grammar;
use crate::core::{Cursor, EditPhase, Key, Mods, MouseButton, RectExt, Sense};
use crate::i18n::tr;
use crate::render::{Align, BoxStyle};
use crate::text::Font;
use crate::theme::*;
use pn_base::{FLICKS, rect, vec2};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum TimeFormat {
    #[default]
    Timecode,
    Frames,
    /// 35 mm, 16 frames per foot.
    FeetFrames,
    Seconds,
    Clock,
}
impl TimeFormat {
    pub const ALL: [TimeFormat; 5] =
        [TimeFormat::Timecode, TimeFormat::Frames, TimeFormat::FeetFrames, TimeFormat::Seconds, TimeFormat::Clock];
    pub fn name(self) -> &'static str {
        match self {
            TimeFormat::Timecode => tr("ui.tc").text,
            TimeFormat::Frames => tr("ui.tc_frames").text,
            TimeFormat::FeetFrames => tr("ui.tc_feet").text,
            TimeFormat::Seconds => tr("ui.tc_seconds").text,
            TimeFormat::Clock => tr("ui.tc_clock").text,
        }
    }
    pub fn show(self, b: &TimeBase, frame: i64) -> String {
        let f = frame + b.start;
        match self {
            TimeFormat::Timecode => b.timecode(frame),
            TimeFormat::Frames => f.to_string().replace('-', "−"),
            TimeFormat::FeetFrames => format!("{}{}+{:02}", if f < 0 { "−" } else { "" }, f.abs() / 16, f.abs() % 16),
            TimeFormat::Seconds => crate::i18n::digits(format!("{:.3}", b.rate.from_frame(f).0 as f64 / FLICKS as f64)).replace('-', "−"),
            TimeFormat::Clock => b.rate.from_frame(f).clock().replace('-', "−"),
        }
    }
}
/// Hours, minutes, seconds and frames as a timecode of this rate has them; digits without separators are counted on.
fn is_time(b: &TimeBase, text: &str) -> bool {
    let parts: Vec<i64> = text.split([':', ';', '.', ',']).map(|x| x.parse().unwrap_or(0)).collect();
    let most = [b.rate.nominal(), 60, 60, 24];
    parts.len() < 2 || parts.iter().rev().zip(most).all(|(x, m)| *x < m)
}
/// The last frame that a timecode of this rate can name.
fn last_of_day(b: &TimeBase) -> i64 {
    let s = if b.drop { ";" } else { ":" };
    b.rate.parse_timecode(&format!("23{s}59{s}59{s}{:02}", b.rate.nominal() - 1)).map_or(i64::MAX / 4, |x| x.0 - b.start)
}
/// Typed time as every number is typed (G-43): `+=12` is `+12`, and a time with more or less behind it is worked out (`1:00:00+12`, `4s-10f`); `*=2` and `/=2`
/// of a length. `read`: one of them by itself. None: it is none of these.
fn summed(b: &TimeBase, t: &str, cur: i64, read: &dyn Fn(&str, i64) -> Option<i64>) -> Option<Option<i64>> {
    if let Some(x) = t.strip_prefix("+=").or_else(|| t.strip_prefix("-=")) {
        return Some(read(&format!("{}{x}", &t[..1]), cur));
    }
    if t.starts_with("*=") || t.starts_with("/=") {
        // (a place has nothing that could be doubled)
        return Some(crate::core::value::parse_number(t, cur as f64, "").filter(|_| b.start == 0).map(|x| x.round() as i64));
    }
    let i = t.char_indices().skip(1).filter(|(_, c)| matches!(c, '+' | '-')).last()?.0;
    Some(read(&t[..i], cur).and_then(|x| read(&t[i..], x)))
}
/// Read typed time: digits fill from the right, `+` and `−` first make it relative. Err = why not.
pub fn parse_time(b: &TimeBase, text: &str, cur: i64) -> Option<i64> {
    let t: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '−' | '－' => '-',
            '＋' => '+',
            '：' => ':',
            '；' => ';',
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            c => c,
        })
        .collect();
    if let Some(x) = summed(b, &t, cur, &|t, cur| parse_time(b, t, cur)) {
        return x;
    }
    let (rel, body) = match t.chars().next()? {
        '+' => (1, &t[1..]),
        '-' => (-1, &t[1..]),
        _ => (0, t.as_str()),
    };
    if rel != 0 {
        // Relative: up to two digits are frames.
        let f = b.rate.parse_timecode(body).filter(|_| is_time(b, body))?.0;
        return Some(cur + rel * f);
    }
    let drop = b.drop;
    let body = if drop { body.replace(':', ";") } else { body.replace(';', ":") };
    if !is_time(b, &body) {
        return None;
    }
    // Plain digits fill from the right.
    let body = if drop && body.bytes().all(|c| c.is_ascii_digit()) && body.len() <= 9 {
        let d = format!("{body:0>8}");
        let l = d.len();
        format!("{};{};{};{}", &d[..l - 6], &d[l - 6..l - 4], &d[l - 4..l - 2], &d[l - 2..])
    } else {
        body
    };
    let (f, _) = b.rate.parse_timecode(&body)?;
    Some(f - b.start)
}
/// Read typed time in the format that is shown. A unit overrides it: `120f` frames, `4.5s` seconds; text with colons is a timecode.
pub fn read_time(b: &TimeBase, fmt: TimeFormat, text: &str, cur: i64) -> Option<i64> {
    let t: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '−' | '－' => '-',
            '＋' => '+',
            '。' | '．' => '.',
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            c => c,
        })
        .collect();
    // (feet and frames have a `+` of their own between them)
    let feet = fmt == TimeFormat::FeetFrames && t.contains('+') && !t.starts_with("+=");
    if let Some(x) = if feet { None } else { summed(b, &t, cur, &|t, cur| read_time(b, fmt, t, cur)) } {
        return x;
    }
    let (rel, body) = match t.chars().next()? {
        '+' => (1, &t[1..]),
        '-' => (-1, &t[1..]),
        _ => (0, t.as_str()),
    };
    let unit = |names: &[&str]| names.iter().find_map(|n| body.strip_suffix(n)).map(str::to_string);
    let frames = |n: i64| if rel != 0 { cur + rel * n } else { n - b.start };
    let seconds = |x: &str| {
        x.replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| frames(b.rate.to_frame_round(pn_base::Time::from_secs(v))))
    };
    if let Some(x) = unit(&["frames", "fr", "f", "帧"]) {
        return x.parse::<i64>().ok().map(frames);
    }
    if let Some(x) = unit(&["sec", "s", "秒"]) {
        return seconds(&x);
    }
    let colons = body.contains([':', ';', '：', '；']);
    match fmt {
        TimeFormat::Frames if !colons => body.parse::<i64>().ok().map(frames),
        TimeFormat::FeetFrames if !colons => {
            let (ft, fr) = body.split_once('+').unwrap_or((body, "0"));
            Some(frames(ft.parse::<i64>().ok()? * 16 + fr.parse::<i64>().ok()?))
        }
        TimeFormat::Seconds if !colons => seconds(body),
        TimeFormat::Clock => {
            // hours:minutes:seconds with a decimal part
            let mut v = 0.0;
            for (i, x) in body.split(':').enumerate() {
                v = v * 60.0 + x.parse::<f64>().ok().filter(|x| *x >= 0.0 && (i == 0 || *x < 60.0))?;
            }
            seconds(&v.to_string())
        }
        _ => parse_time(b, text, cur),
    }
}
/// The position of a time axis as a parameter: drag 4 pt per frame, ⇧ a tenth, ⌘ whole seconds, a click types.
pub struct Timecode<'a> {
    cap: Caption<'a>,
    base: TimeBase,
    range: (i64, i64),
    font: Font,
    driven: bool,
    a: Attr<'a>,
}
crate::attrs!(Timecode);
#[derive(Default)]
struct S {
    t: Typed,
    /// Opens in the next pass with this text (`open`).
    open: Option<String>,
    acc: f64,
    start: i64,
    began: bool,
    drag: bool,
    format: TimeFormat,
}
impl<'a> Timecode<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, base: TimeBase) -> Self {
        Timecode { cap: cap.into(), base, range: (0, i64::MAX / 4), font: N18, driven: true, a: Attr::default() }
    }
    /// First and last allowed frame.
    pub fn range(mut self, lo: i64, hi: i64) -> Self {
        self.range = (lo, hi);
        self
    }
    /// `N13` in panels narrower than 480, `N11` in rows.
    pub fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    /// The transport drives this axis.
    pub fn driven(mut self, on: bool) -> Self {
        self.driven = on;
        self
    }
    /// Open for typing (`go.timecode`), optionally with a first character ("+", "−").
    pub fn open(ui: &mut Ui, id: Id, first: &str) {
        let st = ui.state::<S>(id);
        st.open = Some(first.into());
        ui.relayout();
    }
    /// Id of a timecode with this key in the current scope (for `open`).
    pub fn id(ui: &Ui, key: &str) -> Id {
        ui.id_of(key)
    }
    /// `changed` with `began`/`ended`/`cancelled` per gesture.
    pub fn show(self, ui: &mut Ui, frame: &mut i64) -> Response {
        let t = ui.theme;
        let f = self.font;
        let widest = ui.draw.text.width("−00:00:00:00", f).ceil();
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, widest + 8.0, f.lh.max(20.0));
        let mut st = ui.remove_state::<S>(id).unwrap_or_default();
        let mut first = None;
        if let Some(text) = st.open.take().filter(|_| !ui.is_editing(id)) {
            ui.set_focus(id, false);
            first = Some(text);
        }
        let mut o;
        let dis = !ui.is_enabled();
        if ui.typed_open(id, &mut st.t) {
            if !st.t.live {
                st.t.begin(first.unwrap_or_else(|| st.format.show(&self.base, *frame)));
            }
            let all = !st.t.text.starts_with(['+', '−', '-']);
            let opts = EditOpts { font: f, color: t.text_1, select_all: all, whole: true, ..Default::default() };
            let (resp, e) = ui.typed_box(id, r, r.inset2(4.0, 0.0), &mut st.t, &opts);
            o = resp;
            let text = st.t.text.trim().to_string();
            if e.commit && !e.cancel && !text.is_empty() && text != st.format.show(&self.base, *frame) {
                let (lo, hi) = self.allowed();
                match read_time(&self.base, st.format, &text, *frame).filter(|x| *x >= lo && *x <= hi) {
                    Some(x) if x != *frame => {
                        *frame = x;
                        o.edit();
                    }
                    Some(_) => {}
                    None => {
                        let why = allowed(&format!("{} – {}", st.format.show(&self.base, lo), st.format.show(&self.base, hi)));
                        ui.typed_refuse(id, &mut st.t, &e, why);
                    }
                }
            }
        } else {
            o = ui.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::FIELD).cursor(ui, Cursor::ResizeH);
            // a number field: a click types it (G-43), a drag scrubs
            if o.clicked && o.button == MouseButton::Left && !dis {
                ui.set_focus(id, false);
            }
            self.scrub(ui, &mut o, &mut st, frame);
            let pick = ui.context_menu(&o, || {
                let mut m = Menu::new();
                for (i, k) in TimeFormat::ALL.iter().enumerate() {
                    m = m.item(&i.to_string(), k.name()).checked(st.format == *k);
                }
                m.sep().local("object.copy").local("object.paste")
            });
            match pick.as_deref() {
                Some("object.copy") => {
                    let s = st.format.show(&self.base, *frame);
                    ui.plat.set_clipboard_text(&s);
                }
                Some("object.paste") => {
                    let s = ui.plat.clipboard_text().unwrap_or_default();
                    let (lo, hi) = self.allowed();
                    match read_time(&self.base, st.format, &s, *frame).filter(|x| (lo..=hi).contains(x)) {
                        Some(x) => {
                            *frame = x;
                            o.edit();
                        }
                        None => ui.set_hint(tr("ui.wrong_type").text),
                    }
                }
                Some(i) => st.format = TimeFormat::ALL[i.parse::<usize>().unwrap_or(0).min(4)],
                None => {}
            }
            let drag = st.drag && st.began;
            let hair = ui.draw.hair();
            if (o.hovered || drag) && !dis {
                ui.draw.boxed(r, &BoxStyle::new(t.bg_well).radius(R3).border(hair, t.line_firm));
            }
            let ink = if dis {
                t.text_4
            } else if drag {
                t.accent
            } else if self.driven {
                t.text_1
            } else {
                t.text_2
            };
            let s = st.format.show(&self.base, *frame);
            ui.draw.text_in(r.inset2(4.0, 0.0), &s, f, ink, Align::Left);
        }
        ui.typed_end(id, r, self.cap.text, &mut st.t);
        let val = self.base.timecode(*frame);
        *ui.state::<S>(id) = st;
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Timecode, false, |n| {
            n.value(val);
        });
        o
    }
    /// First and last frame: of the axis, and of the day that a timecode of its rate can name.
    fn allowed(&self) -> (i64, i64) {
        (self.range.0, self.range.1.min(last_of_day(&self.base)))
    }
    fn scrub(&self, ui: &mut Ui, o: &mut Response, st: &mut S, frame: &mut i64) {
        let m = ui.input.mods;
        if o.drag_started && !grammar::makes_copy(m) {
            st.drag = true;
            st.began = false;
            st.acc = *frame as f64;
            st.start = *frame;
        }
        if !st.drag {
            return;
        }
        if ui.input.take(Mods::NONE, Key::Escape) {
            st.drag = false;
            ui.release();
            o.cancelled = st.began;
            o.changed = *frame != st.start;
            o.ended = st.began;
            *frame = st.start;
            return;
        }
        if !o.held {
            st.drag = false;
            o.ended = st.began;
            return;
        }
        ui.out.capture = true;
        let dx = o.travel().x;
        if dx == 0.0 {
            return;
        }
        let fps = self.base.rate.nominal();
        let speed = if grammar::careful(m) {
            0.025
        } else if grammar::stepped(m) {
            fps as f64 / 4.0 * 0.25
        } else {
            0.25
        };
        st.acc = (st.acc + dx as f64 * speed).clamp(self.range.0 as f64, self.range.1 as f64);
        let mut n = st.acc.round() as i64;
        if grammar::stepped(m) {
            n = ((n + self.base.start) as f64 / fps as f64).round() as i64 * fps - self.base.start;
        }
        let n = n.clamp(self.range.0, self.range.1);
        if n != *frame {
            *frame = n;
            o.changed = true;
            o.began = !st.began;
            st.began = true;
        }
    }
}
/// Frame-exact dial: 8 pt = 1 frame. Returns whole frames moved in this pass.
pub struct Jog<'a> {
    cap: Caption<'a>,
    a: Attr<'a>,
}
crate::attrs!(Jog);
impl<'a> Jog<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Jog { cap: cap.into(), a: Attr::default() }
    }
    pub fn show(self, ui: &mut Ui) -> (i64, Response) {
        let t = ui.theme;
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, 96.0, 18.0);
        // Horizontal scrolling over the strip jogs: it moves the position, not data.
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::SCROLL);
        let mut acc = *ui.state::<(f32, f32)>(id);
        let mut d = -o.scroll.x;
        if o.dragging {
            ui.out.capture = true;
            if !o.drag_started {
                d += o.delta.x * if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
            }
        }
        acc.0 += d;
        acc.1 += d;
        let n = (acc.0 / 8.0).trunc();
        acc.0 -= n * 8.0;
        *ui.state::<(f32, f32)>(id) = acc;
        ui.draw.rrect(r, R3, t.bg_well);
        ui.draw.push_clip_rounded(r, R3);
        let base = r.cx() - acc.1;
        let first = ((r.x - base) / 8.0).floor() as i32;
        for i in first..first + (r.w / 8.0) as i32 + 3 {
            let h = if i.rem_euclid(5) == 0 { 12.0 } else { 7.0 };
            ui.draw.boxed_free(rect(base + i as f32 * 8.0 - 0.5, r.cy() - h * 0.5, 1.0, h), &BoxStyle::new(t.line_strong));
        }
        ui.draw.pop_clip();
        ui.draw.rect(rect(r.cx() - 0.5, r.y + 1.0, 1.0, r.h - 2.0), if o.dragging { t.accent } else { t.text_1 });
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Custom, false, |n| {
            n.min_hit = 18.0;
        });
        (n as i64, o)
    }
}
/// Springs back to rest; returns the speed while held (±32×).
pub struct Shuttle<'a> {
    cap: Caption<'a>,
    a: Attr<'a>,
}
crate::attrs!(Shuttle);
/// Shuttle curve: −1..1 → ±32×.
pub fn shuttle_speed(x: f32) -> f32 {
    x.signum() * (33f32.powf(x.abs()) - 1.0)
}
impl<'a> Shuttle<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Shuttle { cap: cap.into(), a: Attr::default() }
    }
    /// Some(speed) while dragged, with `phase`; None at rest.
    pub fn show(self, ui: &mut Ui) -> (Option<(f32, EditPhase)>, Response) {
        let t = ui.theme;
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, 96.0, 18.0);
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let half = r.w * 0.5 - 6.0;
        let mut x = *ui.state::<f32>(id);
        let was = x != 0.0;
        let mut out = None;
        if o.dragging && o.held {
            if !o.drag_started {
                x = (x + o.delta.x * if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 } / half).clamp(-1.0, 1.0);
            }
            let mut s = shuttle_speed(x);
            if grammar::stepped(ui.input.mods) {
                s = s.round();
            }
            out = Some((s, if o.drag_started { EditPhase::Begin } else { EditPhase::Change }));
        } else {
            if was {
                out = Some((0.0, EditPhase::End));
            }
            x = 0.0;
        }
        *ui.state::<f32>(id) = x;
        ui.draw.rrect(r.mid_strip(3.0), 1.5, t.bg_well);
        ui.draw.rect(rect(r.cx() - 0.5, r.cy() - 4.0, 1.0, 8.0), t.line_strong);
        let p = vec2(r.cx() + x * half, r.cy());
        ui.draw.slit(p, 5.0, 13.0, if out.is_some() { t.accent } else { t.text_1 }, None);
        if let Some((s, EditPhase::Begin | EditPhase::Change)) = out {
            let s = crate::num!("{}{:.1}×", if s < 0.0 { "−" } else { "" }, s.abs());
            ui.drag_plate(&s, false);
        }
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Custom, false, |n| {
            n.min_hit = 18.0;
        });
        (out, o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::FrameRate;
    #[test]
    fn typing_time() {
        let b = TimeBase { rate: FrameRate::new(24, 1), drop: false, start: 86400 };
        assert_eq!(parse_time(&b, "01:00:01:00", 0), Some(24));
        assert_eq!(parse_time(&b, "01000012", 0), Some(12));
        assert_eq!(parse_time(&b, "+10", 5), Some(15));
        assert_eq!(parse_time(&b, "−1:00", 100), Some(76));
        assert_eq!(parse_time(&b, "０１：００：００：０５", 0), Some(5));
        assert_eq!(parse_time(&b, "abc", 0), None);
        // as every number: `+=`, and sums
        assert_eq!((parse_time(&b, "+=10", 5), parse_time(&b, "−=1:00", 100)), (Some(15), Some(76)));
        assert_eq!((parse_time(&b, "01:00:01:00+12", 0), parse_time(&b, "01:00:01:00−1:00+3", 0)), (Some(36), Some(3)));
        assert_eq!((parse_time(&b, "*=2", 5), parse_time(&b, "1:00+", 0), parse_time(&b, "+=", 0)), (None, None, None), "a place is not doubled");
        let d = TimeBase { rate: FrameRate::new(30000, 1001), drop: true, start: 0 };
        assert_eq!(parse_time(&d, "00010002", 0), Some(1800));
        assert_eq!(TimeFormat::FeetFrames.show(&TimeBase { start: 0, ..b }, 33), "2+01");
        assert_eq!(TimeFormat::Seconds.show(&TimeBase { start: 0, ..b }, 12), "0.500");
    }
    #[test]
    fn typing_in_every_format() {
        use TimeFormat::*;
        let b = TimeBase { rate: FrameRate::new(24, 1), drop: false, start: 0 };
        let r = |f, t: &str| read_time(&b, f, t, 100);
        // units work everywhere
        for f in TimeFormat::ALL {
            assert_eq!(
                (r(f, "120f"), r(f, "4.5s"), r(f, "+12f"), r(f, "−0.5 s"), r(f, "48 帧")),
                (Some(120), Some(108), Some(112), Some(88), Some(48)),
                "{f:?}"
            );
            assert_eq!(r(f, ""), None);
            assert_eq!(r(f, "x"), None);
            assert_eq!((r(f, "+=12f"), r(f, "-=0.5s"), r(f, "*=2"), r(f, "/=2")), (Some(112), Some(88), Some(200), Some(50)), "{f:?}");
        }
        assert_eq!((r(Timecode, "112"), r(Timecode, "+10")), (Some(36), Some(110)));
        assert_eq!((r(Timecode, "2s+12f"), r(Timecode, "4s-1:00"), r(Frames, "100+20-5"), r(Seconds, "2+1.5")), (Some(60), Some(72), Some(115), Some(84)));
        assert_eq!((r(Frames, "112"), r(Frames, "+10"), r(Frames, "00:00:01:00")), (Some(112), Some(110), Some(24)));
        assert_eq!((r(Seconds, "2"), r(Seconds, "-1.5")), (Some(48), Some(64)));
        assert_eq!((r(FeetFrames, "2+01"), r(FeetFrames, "3")), (Some(33), Some(48)));
        assert_eq!((r(Clock, "1:00.5"), r(Clock, "0:00:02")), (Some(1452), Some(48)));
        // what is shown reads back
        for f in TimeFormat::ALL {
            assert_eq!(read_time(&b, f, &f.show(&b, 1234), 0), Some(1234), "{f:?}");
        }
        let hour = TimeBase { start: 86400, ..b };
        assert_eq!(read_time(&hour, Frames, "86410", 0), Some(10));
        assert_eq!(read_time(&hour, Frames, "+10", 5), Some(15));
    }
    #[test]
    fn shuttle_ends() {
        assert_eq!(shuttle_speed(1.0), 32.0);
        assert_eq!(shuttle_speed(-1.0), -32.0);
        assert_eq!(shuttle_speed(0.0), 0.0);
    }
}
