//! Saved interface state: a flat string map (splitter sizes, columns, scroll modes, workspaces) the application stores with its settings.
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Persist {
    map: BTreeMap<String, String>,
    /// Set by every change; the application clears it after saving.
    pub dirty: bool,
}
impl Persist {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.map.get(k).map(String::as_str)
    }
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        if self.map.get(k) != Some(&v) {
            self.map.insert(k.into(), v);
            self.dirty = true;
        }
    }
    pub fn remove(&mut self, k: &str) {
        self.dirty |= self.map.remove(k).is_some()
    }
    pub fn f32(&self, k: &str) -> Option<f32> {
        self.get(k)?.parse().ok().filter(|v: &f32| v.is_finite())
    }
    pub fn set_f32(&mut self, k: &str, v: f32) {
        self.set(k, format!("{v}"))
    }
    /// Is there any key that begins so?
    pub fn has_prefix(&self, p: &str) -> bool {
        self.map.range::<str, _>((std::ops::Bound::Included(p), std::ops::Bound::Unbounded)).next().is_some_and(|(k, _)| k.starts_with(p))
    }
    pub fn bool(&self, k: &str) -> Option<bool> {
        self.get(k).map(|s| s == "1")
    }
    pub fn set_bool(&mut self, k: &str, v: bool) {
        self.set(k, if v { "1" } else { "0" })
    }
    pub fn floats(&self, k: &str) -> Option<Vec<f32>> {
        self.get(k)?.split(' ').map(|s| s.parse().ok()).collect()
    }
    pub fn set_floats(&mut self, k: &str, v: &[f32]) {
        self.set(k, v.iter().map(f32::to_string).collect::<Vec<_>>().join(" "))
    }
    /// Remove every key with a prefix (reset a page layout).
    pub fn remove_prefix(&mut self, p: &str) {
        let n = self.map.len();
        self.map.retain(|k, _| !k.starts_with(p));
        self.dirty |= self.map.len() != n;
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(String::as_str)
    }
    /// One `key=value` line per entry.
    pub fn save(&self) -> String {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n").replace('=', "\\e");
        self.map.iter().map(|(k, v)| format!("{}={}\n", esc(k), esc(v))).collect()
    }
    pub fn load(text: &str) -> Persist {
        let un = |s: &str| {
            let mut o = String::new();
            let mut it = s.chars();
            while let Some(c) = it.next() {
                if c != '\\' {
                    o.push(c);
                    continue;
                }
                match it.next() {
                    Some('n') => o.push('\n'),
                    Some('e') => o.push('='),
                    Some(c) => o.push(c),
                    None => {}
                }
            }
            o
        };
        Persist { map: text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (un(k), un(v))).collect(), dirty: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut p = Persist::default();
        p.set("a=b\\c", "line1\nline2=x\\n");
        p.set_f32("w", 123.5);
        p.set_floats("cols", &[1.0, 2.5]);
        p.set_bool("on", true);
        assert!(p.dirty);
        let q = Persist::load(&p.save());
        assert_eq!(q.get("a=b\\c"), Some("line1\nline2=x\\n"));
        assert_eq!((q.f32("w"), q.floats("cols"), q.bool("on")), (Some(123.5), Some(vec![1.0, 2.5]), Some(true)));
        let mut q = q;
        q.remove_prefix("co");
        assert!(q.floats("cols").is_none() && q.dirty);
    }
}
