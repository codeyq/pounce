//! Icon set: `name|flags|path` lines on a 24×24 grid (assets/icons.txt).
use crate::text::ct::{PathLayer, Seg};
use std::collections::HashMap;

const BUILTIN: &str = include_str!("../../../../assets/icons.txt");
pub const GRID: f32 = 24.0;
const STROKE: f32 = 1.5;

pub struct Icons {
    names: HashMap<Box<str>, u32>,
    list: Vec<(Box<str>, Vec<PathLayer>)>,
}
impl Default for Icons {
    fn default() -> Self {
        let mut i = Icons { names: Default::default(), list: vec![] };
        i.add_table(BUILTIN);
        i
    }
}
impl Icons {
    /// Add or replace icons from a table in the icons.txt format. Malformed lines are skipped and returned.
    pub fn add_table(&mut self, text: &str) -> Vec<String> {
        let mut bad = vec![];
        let mut last: Option<u32> = None;
        for line in text.lines() {
            let line = line.trim_end();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut it = line.splitn(3, '|');
            let (Some(name), Some(flags), Some(path)) = (it.next(), it.next(), it.next()) else {
                bad.push(line.to_string());
                continue;
            };
            let (Ok(flags), Some(segs)) = (flags.parse::<u32>(), parse(path)) else {
                bad.push(line.to_string());
                continue;
            };
            let layer = PathLayer { fill: flags & 1 != 0, width: STROKE, segs };
            match last {
                Some(i) if &*self.list[i as usize].0 == name => self.list[i as usize].1.push(layer),
                _ => {
                    let i = match self.names.get(name) {
                        Some(i) => {
                            self.list[*i as usize].1.clear();
                            *i
                        }
                        None => {
                            let i = self.list.len() as u32;
                            self.names.insert(name.into(), i);
                            self.list.push((name.into(), vec![]));
                            i
                        }
                    };
                    self.list[i as usize].1.push(layer);
                    last = Some(i);
                }
            }
        }
        bad
    }
    pub fn find(&self, name: &str) -> Option<u32> {
        self.names.get(name).copied()
    }
    pub fn layers(&self, i: u32) -> &[PathLayer] {
        &self.list[i as usize].1
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|i| &*i.0)
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}
/// The drawn wordmark (1.2): box 80 x 24, stroke 2.
pub const WORDMARK: (f32, f32) = (80.0, 24.0);
pub fn wordmark() -> Vec<PathLayer> {
    const STROKE: &str = "M 2.5 19 L 2.5 5 M 2.5 5 L 7.25 5 C 9.597 5 11.5 6.903 11.5 9.25 C 11.5 11.597 9.597 13.5 7.25 13.5 L 2.5 13.5 M 24 14 C 24 16.761 21.761 19 19 19 C 16.239 19 14 16.761 14 14 C 14 11.239 16.239 9 19 9 C 21.761 9 24 11.239 24 14 Z M 28.2 9 L 28.2 14.6 C 28.2 17.03 30.17 19 32.6 19 C 35.03 19 37 17.03 37 14.6 L 37 9 M 37 14.6 L 37 19 M 42 19 L 42 9 M 42 13.4 C 42 10.97 43.97 9 46.4 9 C 48.83 9 50.8 10.97 50.8 13.4 L 50.8 19 M 62.946 10.284 C 60.944 8.482 57.874 8.589 56.003 10.527 C 54.132 12.464 54.132 15.536 56.003 17.473 C 57.874 19.411 60.944 19.518 62.946 17.716 M 67.6 14 L 77.4 14 M 77.4 14 C 77.4 11.639 75.749 9.6 73.44 9.109 C 71.13 8.618 68.792 9.81 67.832 11.966 C 66.872 14.123 67.551 16.657 69.461 18.045 C 71.371 19.433 73.991 19.295 75.746 17.716";
    const FILL: &str = "M 19 10.8 C 20.801 12.592 20.801 15.408 19 17.2 C 17.199 15.408 17.199 12.592 19 10.8 Z";
    let layer = |s: &str, fill| PathLayer { fill, width: 2.0, segs: parse(s).unwrap_or_default() };
    vec![layer(STROKE, false), layer(FILL, true)]
}
/// Absolute M L C Q Z path data.
pub fn parse(s: &str) -> Option<Vec<Seg>> {
    let mut t = s.split_ascii_whitespace().peekable();
    let mut out = vec![];
    while let Some(c) = t.next() {
        let mut n = || t.next()?.parse::<f32>().ok();
        out.push(match c {
            "M" => Seg::M(n()?, n()?),
            "L" => Seg::L(n()?, n()?),
            "Q" => Seg::Q(n()?, n()?, n()?, n()?),
            "C" => Seg::C(n()?, n()?, n()?, n()?, n()?, n()?),
            "Z" => Seg::Z,
            _ => return None,
        });
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_table_is_valid() {
        let mut i = Icons { names: Default::default(), list: vec![] };
        assert_eq!(i.add_table(BUILTIN), Vec::<String>::new());
        assert!(i.len() > 200);
        assert!(i.find("play").is_some() && i.find("nope").is_none());
        assert!(i.layers(i.find("pounce").unwrap()).len() >= 2);
        assert_eq!(parse("M 1 2 L 3 4 Z").unwrap(), [Seg::M(1., 2.), Seg::L(3., 4.), Seg::Z]);
        assert!(parse("M 1").is_none());
        assert!(wordmark().iter().all(|l| !l.segs.is_empty()));
    }
}
