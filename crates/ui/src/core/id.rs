//! Widget identity: 64-bit ids derived from a stack of keys, and labels that carry a key besides their text.
use crate::i18n::Tr;
use pn_base::hash64;

#[derive(Copy, Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Id(pub u64);
impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "#{:016x}", self.0)
    }
}
impl Id {
    pub const NONE: Id = Id(0);
    /// Global id that does not depend on the id stack.
    pub fn new(k: impl IdKey) -> Id {
        Id(k.id_hash(0x1d))
    }
    pub fn child(self, k: impl IdKey) -> Id {
        Id(k.id_hash(self.0))
    }
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}
/// Anything that can name a widget inside its parent.
pub trait IdKey {
    fn id_hash(&self, seed: u64) -> u64;
    /// Append the human-readable path segment.
    fn write_seg(&self, out: &mut String);
}
impl IdKey for &str {
    fn id_hash(&self, seed: u64) -> u64 {
        hash64(key_of(self).as_bytes(), seed) | 1
    }
    fn write_seg(&self, out: &mut String) {
        // '/' separates path segments.
        for c in key_of(self).chars() {
            out.push(if c == '/' { '∕' } else { c });
        }
    }
}
impl IdKey for &String {
    fn id_hash(&self, seed: u64) -> u64 {
        self.as_str().id_hash(seed)
    }
    fn write_seg(&self, out: &mut String) {
        self.as_str().write_seg(out)
    }
}
impl IdKey for String {
    fn id_hash(&self, seed: u64) -> u64 {
        self.as_str().id_hash(seed)
    }
    fn write_seg(&self, out: &mut String) {
        self.as_str().write_seg(out)
    }
}
impl IdKey for Tr {
    fn id_hash(&self, seed: u64) -> u64 {
        self.key.id_hash(seed)
    }
    fn write_seg(&self, out: &mut String) {
        self.key.write_seg(out)
    }
}
macro_rules! int_key {
    ($($t:ty),*) => { $(impl IdKey for $t {
        fn id_hash(&self, seed: u64) -> u64 { hash64(&(*self as u64).to_le_bytes(), seed ^ 0x69) | 1 }
        fn write_seg(&self, out: &mut String) { use std::fmt::Write; let _ = write!(out, "{}", self); }
    })* };
}
int_key!(u8, u16, u32, u64, usize, i32, i64);
impl IdKey for Id {
    fn id_hash(&self, seed: u64) -> u64 {
        hash64(&self.0.to_le_bytes(), seed ^ 0x1d1d) | 1
    }
    fn write_seg(&self, out: &mut String) {
        use std::fmt::Write;
        let _ = write!(out, "{:x}", self.0);
    }
}
impl<A: IdKey, B: IdKey> IdKey for (A, B) {
    fn id_hash(&self, seed: u64) -> u64 {
        self.1.id_hash(self.0.id_hash(seed))
    }
    fn write_seg(&self, out: &mut String) {
        self.0.write_seg(out);
        out.push('.');
        self.1.write_seg(out);
    }
}
fn key_of(s: &str) -> &str {
    s.split_once("##").map_or(s, |(_, k)| k)
}

/// Visible text plus a stable key (the name of a control). "Items (5)##items" shows "Items (5)" and is identified by "items"; `tr("key")` is identified by its key.
#[derive(Copy, Clone, Debug)]
pub struct Caption<'a> {
    pub text: &'a str,
    pub key: &'a str,
}
impl<'a> From<&'a str> for Caption<'a> {
    fn from(s: &'a str) -> Self {
        match s.split_once("##") {
            Some((t, k)) => Caption { text: t, key: k },
            None => Caption { text: s, key: s },
        }
    }
}
impl<'a> From<&'a String> for Caption<'a> {
    fn from(s: &'a String) -> Self {
        s.as_str().into()
    }
}
impl<'a> From<Tr> for Caption<'a> {
    fn from(t: Tr) -> Self {
        Caption { text: t.text, key: t.key }
    }
}
impl<'a> Caption<'a> {
    pub fn keyed(key: &'a str, text: &'a str) -> Caption<'a> {
        Caption { text, key }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids() {
        let a = Id::new("x");
        assert_eq!(a, Id::new("Title##x"));
        assert_ne!(a.child(1u32), a.child(2u32));
        assert_ne!(a.child("b").child("c"), a.child("c").child("b"));
        let l: Caption = "Items (5)##items".into();
        assert_eq!((l.text, l.key), ("Items (5)", "items"));
        let mut s = String::new();
        ("a/b", 3u32).write_seg(&mut s);
        assert_eq!(s, "a∕b.3");
    }
}
