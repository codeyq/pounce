//! Cryptomatte: pictures that say which things a pixel shows and how much of it each covers (Cryptomatte Specification 1.2, Psyop: metadata
//! `cryptomatte/<key>/name` and `/manifest`, layers `<name>00`, `<name>01`, ... whose red and blue are ids, green and alpha coverages).
use super::layers::inflate;
use crate::*;
use pn_image::exr::Exr;
use std::collections::HashSet;

/// What a file holds of them.
#[derive(Clone, Debug, Default)]
pub struct Cryptomatte {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<CryptoLayer>,
}
#[derive(Clone, Debug, Default)]
pub struct CryptoLayer {
    pub name: String,
    /// Names of things and their ids, as the file lists them; empty: it does not.
    pub names: Vec<(String, u32)>,
    /// Its ids are the numbers of names as the specification makes them.
    hashed: bool,
    /// Two ids and coverages of every pixel, as often as there are layers.
    ranks: Vec<Vec<[f32; 4]>>,
}
impl CryptoLayer {
    /// Things at a pixel, the one that covers most first.
    pub fn at(&self, i: usize) -> Vec<(u32, f32)> {
        let mut v: Vec<(u32, f32)> = self.ranks.iter().filter_map(|r| r.get(i)).flat_map(|p| [(p[0].to_bits(), p[1]), (p[2].to_bits(), p[3])]).filter(|x| x.1 > 0.0).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }
    /// How much of every pixel some things cover.
    pub fn coverage(&self, ids: &HashSet<u32>) -> Vec<f32> {
        let n = self.ranks.first().map_or(0, Vec::len);
        let mut out = vec![0.0f32; n];
        for r in &self.ranks {
            for (o, p) in out.iter_mut().zip(r) {
                if ids.contains(&p[0].to_bits()) {
                    *o += p[1]
                }
                if ids.contains(&p[2].to_bits()) {
                    *o += p[3]
                }
            }
        }
        out.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
        out
    }
    /// What an id is called.
    pub fn name_of(&self, id: u32) -> Option<&str> {
        self.names.iter().find(|n| n.1 == id).map(|n| n.0.as_str())
    }
    /// The id that a name, or eight hexadecimal digits, mean: by the manifest, else by the number of the name where the picture has it.
    pub fn id_of(&self, text: &str) -> Option<u32> {
        if let Some(n) = self.names.iter().find(|n| n.0 == text) {
            return Some(n.1);
        }
        if let Some(id) = (text.len() == 8).then(|| u32::from_str_radix(text, 16).ok()).flatten() {
            return Some(id);
        }
        let id = number_of(text);
        let there = || self.ranks.iter().flatten().any(|p| p[0].to_bits() == id && p[1] > 0.0 || p[2].to_bits() == id && p[3] > 0.0);
        (self.hashed && there()).then_some(id)
    }
}
/// The number of a name (Cryptomatte Specification 1.2, `hash` "MurmurHash3_32" and `conversion` "uint32_to_float32"): MurmurHash3_x86_32 with seed 0 (Austin
/// Appleby, in the public domain; its constants are those of that function), with an exponent that is neither all zeros nor all ones, so that the
/// number is an ordinary float.
pub fn number_of(name: &str) -> u32 {
    let d = name.as_bytes();
    let mix = |k: u32| k.wrapping_mul(0xcc9e_2d51).rotate_left(15).wrapping_mul(0x1b87_3593);
    let mut h = 0u32;
    for c in d.chunks(4) {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        h ^= mix(u32::from_le_bytes(w));
        if c.len() == 4 {
            h = h.rotate_left(13).wrapping_mul(5).wrapping_add(0xe654_6b64)
        }
    }
    h ^= d.len() as u32;
    h = (h ^ h >> 16).wrapping_mul(0x85eb_ca6b);
    h = (h ^ h >> 13).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    let e = h >> 23 & 0xff;
    if e == 0 || e == 0xff { h ^ 1 << 23 } else { h }
}
pub fn cryptomatte(path: &Path) -> Result<Cryptomatte> {
    let d = pn_base::bounded::read(path, pn_base::bounded::PICTURE).map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{}: {e}", path.display()))))?;
    ensure!(pn_image::exr::is_exr(&d), "{} is no OpenEXR file: Cryptomatte is kept in those", path.display());
    let damaged = |e: String| anyhow!(MediaError::new(Fault::Damaged, format!("{}: {e}", path.display())));
    let x = Exr::open(&d).map_err(|e| damaged(e.to_string()))?;
    let all = x.layers();
    let mut sets: Vec<(String, Vec<(String, u32)>, bool)> = vec![];
    for (k, name) in x.parts.iter().flat_map(|p| &p.mattes).filter(|m| m.0.ends_with("/name")) {
        let of = k.trim_end_matches("/name");
        let text = x.parts.iter().flat_map(|p| &p.mattes).find(|m| m.0 == format!("{of}/manifest")).map(|m| m.1.as_str()).unwrap_or("");
        let names = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text)
            .map(|m| m.into_iter().filter_map(|(n, v)| Some((n, u32::from_str_radix(v.as_str()?, 16).ok()?))).collect())
            .unwrap_or_default();
        let says = |what: &str, v: &str| x.parts.iter().flat_map(|p| &p.mattes).find(|m| m.0 == format!("{of}/{what}")).is_none_or(|m| m.1 == v);
        if !sets.iter().any(|s| s.0 == *name) {
            sets.push((name.clone(), names, says("hash", "MurmurHash3_32") && says("conversion", "uint32_to_float32")))
        }
    }
    // a file that does not say so: layers that are called so
    if sets.is_empty() {
        for l in &all {
            let base = l.name.trim_end_matches(|c: char| c.is_ascii_digit());
            if base.len() + 2 == l.name.len() && base.to_ascii_lowercase().contains("crypto") && !sets.iter().any(|s| s.0 == base) {
                sets.push((base.into(), vec![], true))
            }
        }
    }
    ensure!(!sets.is_empty(), "{} holds no Cryptomatte", path.display());
    let mut out = Cryptomatte::default();
    for (name, names, hashed) in sets {
        let mut ranks = vec![];
        for i in 0..16 {
            let Some(l) = all.iter().find(|l| l.name == format!("{name}{i:02}")) else { break };
            let p = x.pixels(l, &inflate).map_err(|e| damaged(format!("layer '{}': {e}", l.name)))?;
            (out.width, out.height) = (p.width, p.height);
            ranks.push(p.px)
        }
        if !ranks.is_empty() {
            out.layers.push(CryptoLayer { name, names, hashed, ranks })
        }
    }
    ensure!(!out.layers.is_empty(), "{}: the layers of its Cryptomatte are not there", path.display());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Numbers of names that are published for the function (and what is no ordinary float is made one).
    #[test]
    fn names_have_their_numbers() {
        let ordinary = |h: u32| if matches!(h >> 23 & 0xff, 0 | 0xff) { h ^ 1 << 23 } else { h };
        for (n, h) in [("hello", 0x248b_fa47u32), ("hello, world", 0x149b_bb7f), ("The quick brown fox jumps over the lazy dog", 0x2e4f_f723)] {
            assert_eq!(number_of(n), ordinary(h), "{n}");
        }
        for i in 0..2000 {
            let v = f32::from_bits(number_of(&format!("thing {i}")));
            assert!(v.is_normal(), "{i}")
        }
        let l = CryptoLayer { hashed: true, ranks: vec![vec![[f32::from_bits(number_of("ball")), 0.7, f32::from_bits(number_of("floor")), 0.3]]], ..Default::default() };
        assert_eq!((l.id_of("ball"), l.id_of("floor"), l.id_of("wall")), (Some(number_of("ball")), Some(number_of("floor")), None));
        assert_eq!(CryptoLayer { hashed: false, ..l }.id_of("ball"), None);
    }
}
