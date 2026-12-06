//! What is seen in the pictures of a recording: text that can be read in them and things that they show, from when to when, where in the picture, and how
//! sure that is. Kept with the media item, as what is said is (`transcript`): a word on a sign is found by typing it, on every Mac that has the project.
//! The file holds a sight as `[from, to, "text", confidence, "x y w h"]`: an hour of streets is thousands of them.
use crate::model::{MediaItem, dflt};
use pn_base::*;
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// Sights that a media item has of a kind, at most: the surest stay.
pub const MOST: usize = 20_000;
/// Places of one sight: what moves has as many as its way has corners.
pub const PLACES: usize = 1000;
/// Shares of the picture are kept to a ten-thousandth of it.
const FINE: f32 = 10_000.0;

/// Where something is at a moment: x, y, width and height in shares of the picture as it is shown, from its upper left.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// Media time.
    pub t: Time,
    pub at: [f32; 4],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sight {
    /// Media time.
    pub from: Time,
    pub to: Time,
    /// What is written there, or what it is: "dog, animal".
    pub text: String,
    /// 0 to 1.
    pub sure: f32,
    /// At least one, in order; between two it is on the way from one to the other.
    pub places: Vec<Place>,
}
impl Sight {
    /// Where it is at a moment of its time.
    pub fn at(&self, t: Time) -> [f32; 4] {
        let i = self.places.partition_point(|p| p.t <= t);
        match (i.checked_sub(1).and_then(|i| self.places.get(i)), self.places.get(i)) {
            (Some(a), Some(b)) => {
                let k = (t - a.t).0 as f32 / (b.t - a.t).0.max(1) as f32;
                [0, 1, 2, 3].map(|n| a.at[n] + (b.at[n] - a.at[n]) * k)
            }
            (Some(p), None) | (None, Some(p)) => p.at,
            _ => [0.0, 0.0, 1.0, 1.0],
        }
    }
    /// It is of the whole picture: nothing in it has this place alone.
    pub fn everywhere(&self) -> bool {
        self.places.iter().all(|p| p.at == [0.0, 0.0, 1.0, 1.0])
    }
    fn sound(&self) -> bool {
        self.from.0 >= 0
            && self.from < self.to
            && !self.text.trim().is_empty()
            && (0.0..=1.0).contains(&self.sure)
            && (1..=PLACES).contains(&self.places.len())
            && self.places.windows(2).all(|w| w[0].t < w[1].t)
            && self.places.iter().all(|p| p.t >= self.from && p.t <= self.to && inside(&p.at))
    }
}
fn inside(b: &[f32; 4]) -> bool {
    b.iter().all(|x| (0.0..=1.0).contains(x)) && b[2] > 0.0 && b[3] > 0.0 && b[0] + b[2] <= 1.0 + 1e-3 && b[1] + b[3] <= 1.0 + 1e-3
}
/// "x y w h" in ten-thousandths of the picture; what moves goes on with ", time x y w h", the time in flicks behind the beginning.
fn written(s: &Sight) -> String {
    let mut o = String::with_capacity(20 * s.places.len());
    for (i, p) in s.places.iter().enumerate() {
        if i > 0 {
            o.push_str(", ");
            o.push_str(&(p.t - s.from).0.to_string());
            o.push(' ')
        }
        for (k, x) in p.at.iter().enumerate() {
            if k > 0 {
                o.push(' ')
            }
            o.push_str(&((x * FINE).round() as i64).to_string())
        }
    }
    o
}
fn read(from: Time, s: &str) -> Option<Vec<Place>> {
    let part = |(i, p): (usize, &str)| {
        let n: Vec<i64> = p.split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
        let (t, b) = if i == 0 { (0, &n[..]) } else { (*n.first()?, &n[1..]) };
        let b: [i64; 4] = b.try_into().ok()?;
        Some(Place { t: Time(from.0.checked_add(t)?), at: b.map(|x| x as f32 / FINE) })
    };
    // (one more than may be: `repair` says that there were too many)
    s.split(',').take(PLACES + 1).enumerate().map(part).collect()
}
impl Serialize for Sight {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut q = s.serialize_tuple(5)?;
        q.serialize_element(&self.from)?;
        q.serialize_element(&self.to)?;
        q.serialize_element(&self.text)?;
        q.serialize_element(&self.sure)?;
        q.serialize_element(&written(self))?;
        q.end()
    }
}
impl<'de> Deserialize<'de> for Sight {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Sight, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Sight;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("what is seen: [from, to, text, confidence, \"x y w h\"]")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut q: A) -> std::result::Result<Sight, A::Error> {
                let need = || A::Error::custom("what is seen needs from, to, text, confidence and place");
                let mut s = Sight {
                    from: q.next_element()?.ok_or_else(need)?,
                    to: q.next_element()?.ok_or_else(need)?,
                    text: q.next_element()?.ok_or_else(need)?,
                    sure: q.next_element()?.ok_or_else(need)?,
                    places: vec![],
                };
                let p: String = q.next_element()?.ok_or_else(need)?;
                s.places = read(s.from, &p).ok_or_else(|| A::Error::custom(format!("'{}' is no place in a picture", p.chars().take(40).collect::<String>())))?;
                while q.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(s)
            }
        }
        d.deserialize_seq(V)
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    #[default]
    Text,
    Things,
}
/// Everything of a kind that is seen in a recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub kind: What,
    /// What looked: "apple".
    #[serde(skip_serializing_if = "dflt")]
    pub source: String,
    /// The recording it was made from, as it lay then (`MediaItem::pictured`): turned by hand it has other places.
    #[serde(skip_serializing_if = "dflt")]
    pub fingerprint: u64,
    /// In the order of their beginning.
    pub sights: Vec<Sight>,
}
impl Seen {
    /// Orders what is there, brings it into the picture and leaves out what is none; at most `MOST`, the surest. How many had to go.
    pub fn tidy(&mut self) -> usize {
        for s in &mut self.sights {
            if s.text.contains(|c: char| c.is_control()) || s.text.trim().len() != s.text.len() {
                s.text = s.text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
            }
            s.sure = if s.sure.is_finite() { (s.sure.clamp(0.0, 1.0) * 1000.0).round() / 1000.0 } else { 0.0 };
            let (from, to) = (s.from, s.to);
            s.places.retain(|p| p.at.iter().all(|x| x.is_finite()));
            for p in &mut s.places {
                let [x, y, w, h] = p.at;
                let (x0, y0, x1, y1) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), (x + w).clamp(0.0, 1.0), (y + h).clamp(0.0, 1.0));
                // (in steps of the file, so that it comes back as it is)
                let r = |v: f32| (v * FINE).round() / FINE;
                p.at = [r(x0), r(y0), r(x1 - x0), r(y1 - y0)];
                p.t = p.t.clamp(from, to.max(from));
            }
            s.places.retain(|p| p.at[2] > 0.0 && p.at[3] > 0.0);
            s.places.sort_by_key(|p| p.t);
            s.places.dedup_by_key(|p| p.t);
            s.places.truncate(PLACES);
        }
        let n = self.sights.len();
        self.sights.retain(Sight::sound);
        if self.sights.len() > MOST {
            self.sights.sort_by(|a, b| b.sure.total_cmp(&a.sure).then(a.from.cmp(&b.from)));
            self.sights.truncate(MOST);
        }
        self.sights.sort_by(|a, b| (a.from, a.to).cmp(&(b.from, b.to)).then_with(|| a.text.cmp(&b.text)));
        n - self.sights.len()
    }
    fn sound(&self) -> bool {
        self.sights.len() <= MOST && self.sights.iter().all(Sight::sound) && self.sights.windows(2).all(|w| w[0].from <= w[1].from)
    }
    /// What is seen between two times, counted from the first one (of a file that was cut to this part).
    pub fn part(&mut self, from: Time, to: Time) {
        self.sights.retain(|s| s.to > from && s.from < to);
        for s in &mut self.sights {
            let (a, b) = (s.from.max(from), s.to.min(to));
            let ends = [Place { t: a, at: s.at(a) }, Place { t: b, at: s.at(b) }];
            if s.places.len() > 1 {
                s.places.retain(|p| p.t > a && p.t < b);
                s.places.insert(0, ends[0]);
                s.places.push(ends[1]);
            } else {
                s.places.iter_mut().for_each(|p| p.t = a)
            }
            s.places.iter_mut().for_each(|p| p.t -= from);
            (s.from, s.to) = (a - from, b - from);
        }
        self.fingerprint = 0;
        self.tidy();
    }
    /// What is there at a moment.
    pub fn at(&self, t: Time) -> impl Iterator<Item = &Sight> {
        self.sights[..self.sights.partition_point(|s| s.from <= t)].iter().filter(move |s| t < s.to)
    }
    /// It is of this recording as it lies, as far as either says what it is.
    pub fn is_of(&self, m: &MediaItem) -> bool {
        self.fingerprint == 0 || m.info.fingerprint == 0 || self.fingerprint == m.pictured()
    }
}
impl MediaItem {
    /// What is seen in the recording that lies there (one that was replaced has others in its item).
    pub fn sights(&self) -> impl Iterator<Item = (What, &Sight)> {
        self.seen.iter().filter(|s| s.is_of(self)).flat_map(|s| s.sights.iter().map(move |x| (s.kind, x)))
    }
    /// Somebody looked for this kind in the recording that lies there.
    pub fn looked_for(&self, kind: What) -> bool {
        self.seen.iter().any(|s| s.kind == kind && s.is_of(self))
    }
    /// Keeps what was found between two times in place of what was there of them. How many sights are not kept: there were too many.
    pub fn see(&mut self, new: Seen, from: Time, to: Time) -> usize {
        let i = self.seen.iter().position(|s| s.kind == new.kind);
        let mut all = new;
        if let Some(old) = i.map(|i| self.seen.remove(i)).filter(|o| o.is_of(self)) {
            all.sights.extend(old.sights.iter().filter(|s| s.to <= from || s.from >= to).cloned())
        }
        let gone = all.tidy();
        self.seen.push(Arc::new(all));
        self.seen.sort_by_key(|s| s.kind as u8);
        gone
    }
}
pub(crate) fn wrong(m: &MediaItem) -> Option<&'static str> {
    if m.seen.iter().enumerate().any(|(i, s)| m.seen[..i].iter().any(|o| o.kind == s.kind)) {
        return Some("a kind that was there twice");
    }
    m.seen.iter().any(|s| !s.sound()).then_some("places or times that cannot be")
}
pub(crate) fn mend(m: &mut MediaItem) {
    let mut seen = std::collections::HashSet::new();
    m.seen.retain(|s| seen.insert(s.kind));
    for s in m.seen.iter_mut().filter(|s| !s.sound()) {
        Arc::make_mut(s).tidy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(ms: i64) -> Time {
        Time::from_scale(ms, 1000)
    }
    fn sight(a: i64, b: i64, text: &str, at: &[(i64, [f32; 4])]) -> Sight {
        Sight { from: t(a), to: t(b), text: text.into(), sure: 0.9, places: at.iter().map(|(x, at)| Place { t: t(*x), at: *at }).collect() }
    }
    const SIGN: [f32; 4] = [0.1, 0.2, 0.3, 0.05];
    #[test]
    fn a_sight_is_short_in_files_and_comes_back() {
        let s = Seen { sights: vec![sight(0, 2000, "出口 EXIT", &[(0, SIGN), (1000, [0.5, 0.2, 0.3, 0.05])])], ..Default::default() };
        let j = serde_json::to_string(&s).unwrap();
        assert!(j.contains(r#"[0,1411200000,"出口 EXIT",0.9,"1000 2000 3000 500, 705600000 5000 2000 3000 500"]"#), "{j}");
        assert_eq!(serde_json::from_str::<Seen>(&j).unwrap(), s);
        // a newer file may say more
        assert!(serde_json::from_str::<Sight>(r#"[0, 5, "x", 0.5, "0 0 9 9", {"y": 1}]"#).is_ok());
        for bad in ["[]", "[0,5,\"x\",0.5]", "[0,5,\"x\",0.5,\"\"]", "[0,5,\"x\",0.5,\"1 2 3\"]", "[0,5,\"x\",0.5,\"1 2 3 4, 5 6 7 8\"]", "{}", "[0,5,\"x\",0.5,\"a b c d\"]"] {
            assert!(serde_json::from_str::<Sight>(bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn what_moves_is_between_its_places() {
        let s = sight(1000, 3000, "bus", &[(1000, [0.0, 0.5, 0.2, 0.2]), (2000, [0.4, 0.5, 0.2, 0.2])]);
        assert_eq!(s.at(t(1000)), [0.0, 0.5, 0.2, 0.2]);
        assert!((s.at(t(1250))[0] - 0.1).abs() < 1e-6, "{:?}", s.at(t(1250)));
        assert_eq!(s.at(t(2900))[0], 0.4);
        assert_eq!(s.at(t(0))[0], 0.0);
        // a part of the recording has its own beginning, and what moves is where it was
        let mut x = Seen { sights: vec![s, sight(0, 900, "gone", &[(0, SIGN)])], ..Default::default() };
        x.tidy();
        x.part(t(1500), t(2500));
        assert_eq!(x.sights.len(), 1);
        let s = &x.sights[0];
        assert_eq!((s.from, s.to), (t(0), t(1000)));
        assert!((s.at(t(0))[0] - 0.2).abs() < 1e-3 && (s.at(t(500))[0] - 0.4).abs() < 1e-3, "{s:?}");
    }
    #[test]
    fn tidy_leaves_what_can_be() {
        let many = |n: usize| (0..n).map(|i| Sight { sure: (i % 100) as f32 / 100.0, ..sight(i as i64, i as i64 + 10, "a", &[(i as i64, SIGN)]) }).collect::<Vec<_>>();
        let mut s = Seen { sights: many(MOST + 500), ..Default::default() };
        assert!(!s.sound());
        assert_eq!(s.tidy(), 500);
        assert!(s.sound() && s.sights.iter().all(|x| x.sure > 0.0), "the least sure go");
        let mut s = Seen {
            sights: vec![
                sight(500, 900, " b\n c ", &[(500, [0.9, 0.9, 0.4, 0.4])]),
                sight(0, 0, "no length", &[(0, SIGN)]),
                sight(0, 9, " ", &[(0, SIGN)]),
                sight(0, 9, "nowhere", &[]),
                sight(0, 9, "outside", &[(0, [1.2, 0.0, 0.1, 0.1])]),
                sight(0, 9, "no number", &[(0, [f32::NAN, 0.0, 0.1, 0.1])]),
                Sight { sure: 7.0, ..sight(0, 9, "sure", &[(0, SIGN)]) },
            ],
            ..Default::default()
        };
        assert_eq!(s.tidy(), 5);
        let v: Vec<_> = s.sights.iter().map(|s| (s.text.as_str(), s.sure, s.places[0].at[2])).collect();
        assert_eq!(v, [("sure", 1.0, 0.3), ("b c", 0.9, 0.1)]);
    }
    #[test]
    fn a_part_that_is_looked_at_again_takes_the_place_of_what_was_there() {
        let mut m = MediaItem::default();
        let seen = |v: Vec<Sight>, kind| Seen { kind, sights: v, ..Default::default() };
        m.see(seen(vec![sight(0, 100, "one", &[(0, SIGN)]), sight(500, 600, "two", &[(500, SIGN)])], What::Text), t(0), t(1000));
        m.see(seen(vec![sight(0, 100, "dog", &[(0, SIGN)])], What::Things), t(0), t(1000));
        m.see(seen(vec![sight(510, 620, "three", &[(510, SIGN)])], What::Text), t(400), t(1000));
        let v: Vec<_> = m.sights().map(|(k, s)| (k, s.text.as_str())).collect();
        assert_eq!(v, [(What::Text, "one"), (What::Text, "three"), (What::Things, "dog")]);
        // of another recording it is not read
        (m.info.fingerprint, Arc::make_mut(&mut m.seen[0]).fingerprint) = (5, 6);
        assert_eq!(m.sights().count(), 1);
        assert!(!m.looked_for(What::Text) && m.looked_for(What::Things));
        // nor when it was turned since: the places are of another picture
        Arc::make_mut(&mut m.seen[0]).fingerprint = 5;
        assert_eq!(m.sights().count(), 3);
        m.decode.turn = 90;
        assert_eq!(m.sights().count(), 1);
    }
}
