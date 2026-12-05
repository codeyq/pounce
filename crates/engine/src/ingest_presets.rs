//! Presets of an ingest, one file each beside the other things of the library, and the names that they give: a pattern of words for the folder, the files and
//! the bin. What a preset does with media is `media_manage op=ingest` (commands).
use crate::ingest::Plan;
use crate::recording::{Key, medium, recordings};
use parking_lot::Mutex;
use pn_base::*;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const EXT: &str = "pounceingest";
const MARK: &str = "pounce_ingest_preset";
/// What a preset may hold.
pub const KEYS: &[&str] = &["to", "also", "name", "verify", "rename", "bin", "values", "transform", "rules", "proxy"];
/// Words of patterns, in braces.
pub const WORDS: &[&str] = &["name", "card", "camera", "reel", "date", "time", "year", "month", "day", "hour", "minute", "second", "counter"];
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub values: Map<String, Value>,
}
pub fn folder() -> PathBuf {
    support_dir().join("Ingest Presets")
}
fn file_of(name: &str) -> Result<PathBuf> {
    one_part("name", name.trim())?;
    Ok(folder().join(format!("{}.{EXT}", name.trim())))
}
/// Where a preset lies that was removed.
fn removed(name: &str) -> Result<PathBuf> {
    one_part("name", name.trim())?;
    Ok(folder().join("Removed").join(format!("{}.{EXT}", name.trim())))
}
fn read(f: &Path) -> Result<Preset> {
    let d = std::fs::read(f)?;
    ensure!(d.len() < 1 << 20, "the file is too large to be a preset");
    let v: Value = serde_json::from_slice(&d).context("it is not JSON")?;
    ensure!(v[MARK].is_number(), "no ingest preset is in the file");
    let values = v["values"].as_object().cloned().context("no values are in the file")?;
    Ok(Preset { name: file_stem(&f.to_string_lossy()).to_string(), values })
}
/// Every preset, by name, and files that are none, with the reason.
pub fn all() -> (Vec<Preset>, Vec<(String, String)>) {
    let (mut v, mut broken) = (vec![], vec![]);
    for e in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let f = e.path();
        if f.extension().is_some_and(|x| x == EXT) && !e.file_name().to_string_lossy().starts_with('.') {
            match read(&f) {
                Ok(p) => v.push(p),
                Err(e) => broken.push((f.to_string_lossy().into_owned(), format!("{e:#}"))),
            }
        }
    }
    v.sort_by(|a: &Preset, b| a.name.cmp(&b.name));
    (v, broken)
}
type Kept = (PathBuf, Instant, Arc<Vec<Preset>>);
static SHELF: Mutex<Option<Kept>> = Mutex::new(None);
/// The presets, as the folder was a second ago at most.
pub fn shelf() -> Arc<Vec<Preset>> {
    let dir = folder();
    let mut g = SHELF.lock();
    if let Some((d, at, v)) = g.as_ref()
        && *d == dir
        && at.elapsed() < Duration::from_secs(1)
    {
        return v.clone();
    }
    let v = Arc::new(all().0);
    *g = Some((dir, Instant::now(), v.clone()));
    v
}
/// Something was kept or removed.
pub fn look_again() {
    *SHELF.lock() = None
}
pub fn get(name: &str) -> Result<Preset> {
    let f = file_of(name)?;
    if !f.is_file() {
        let (all, _) = all();
        let names: Vec<&str> = all.iter().map(|p| &*p.name).collect();
        bail!("no preset of an ingest is called '{name}'. {}", if names.is_empty() { "There is none yet: op=ingest_save makes one".to_string() } else { format!("There are: {}", names.join(", ")) })
    }
    read(&f).with_context(|| format!("{}", f.display()))
}
pub fn save(p: &Preset, replace: bool) -> Result<PathBuf> {
    let f = file_of(&p.name)?;
    ensure!(replace || !f.exists(), "a preset of an ingest is called '{}' already; overwrite=true replaces it", p.name.trim());
    std::fs::create_dir_all(folder())?;
    write_own(&f, &serde_json::to_vec_pretty(&json!({MARK: 1, "values": p.values}))?, Taken::said(replace))?;
    Ok(f)
}
/// It is taken off the list and kept; what was removed before under its name stays beside it.
pub fn remove(name: &str) -> Result<()> {
    get(name)?;
    let to = removed(name)?;
    std::fs::create_dir_all(to.parent().context("no folder")?)?;
    if std::fs::symlink_metadata(&to).is_ok() {
        sys::rename_new(&to, &crate::job::free_path(&to))?
    }
    sys::rename_new(&file_of(name)?, &to)?;
    Ok(())
}
pub fn restore(name: &str) -> Result<Preset> {
    let (from, to) = (removed(name)?, file_of(name)?);
    ensure!(from.is_file(), "no preset of an ingest that was removed is called '{name}'");
    ensure!(!to.exists(), "a preset of an ingest is called '{name}' again");
    sys::rename_new(&from, &to)?;
    read(&to)
}
/// Every word that a pattern has is one that there is.
pub fn check(what: &str, pattern: &str) -> Result<()> {
    fill(what, pattern, &mut |w, _| Some(w.to_string())).map(drop)
}
/// A pattern with what its words stand for. `word`: its name, digits (of a counter).
pub fn fill(what: &str, pattern: &str, word: &mut dyn FnMut(&str, usize) -> Option<String>) -> Result<String> {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let j = rest[i..].find('}').with_context(|| format!("{what}: '{pattern}' has a brace that is not closed"))? + i;
        let (w, n) = rest[i + 1..j].split_once(':').unwrap_or((&rest[i + 1..j], ""));
        ensure!(WORDS.contains(&w), "{what}: there is no word {{{w}}}; there are {}", WORDS.iter().map(|w| format!("{{{w}}}")).collect::<Vec<_>>().join(", "));
        let digits = match n {
            "" => 3,
            n => n.parse().ok().filter(|n| w == "counter" && (1..=9).contains(n)).with_context(|| format!("{what}: {{{w}:{n}}} says nothing; {{counter:4}} is a counter of four digits"))?,
        };
        out.push_str(&word(w, digits).unwrap_or_default());
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}
/// What is known of a recording for its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub name: String,
    pub card: String,
    pub camera: String,
    pub reel: String,
    /// Year, month, day, hour, minute, second as digits.
    pub at: [String; 6],
}
impl Facts {
    pub fn word(&self, w: &str) -> Option<String> {
        let [y, mo, d, h, mi, s] = &self.at;
        Some(match w {
            "name" => self.name.clone(),
            "card" => self.card.clone(),
            "camera" => self.camera.clone(),
            "reel" => self.reel.clone(),
            "date" => format!("{y}{mo}{d}"),
            "time" => format!("{h}{mi}{s}"),
            "year" => y.clone(),
            "month" => mo.clone(),
            "day" => d.clone(),
            "hour" => h.clone(),
            "minute" => mi.clone(),
            "second" => s.clone(),
            _ => return None,
        })
    }
}
/// The digits of a date that a camera wrote ("2026-09-03T12:00:00+02:00", "2026:09:03 12:00:00").
pub fn digits(date: &str) -> Option<[String; 6]> {
    let n: Vec<&str> = date.split(|c: char| !c.is_ascii_digit()).take(6).collect();
    let ok = n.len() >= 3 && n[0].len() == 4 && n[1..].iter().all(|x| x.len() == 2);
    ok.then(|| std::array::from_fn(|i| n.get(i).copied().unwrap_or("00").to_string()))
}
fn local(t: SystemTime) -> [String; 6] {
    let s = sys::local_time(t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64));
    digits(&s).unwrap_or_default()
}
/// What a recording says of itself, else what the disk says. (Opening it takes time: only where a pattern asks.)
pub fn facts(from: &Path, modified: SystemTime, card: &str, open: bool) -> Facts {
    let mut f = Facts { name: file_stem(&from.to_string_lossy()).into(), card: card.into(), at: local(modified), ..Default::default() };
    if open && let Ok(m) = crate::import::item_as(from, pn_model::Decode { pictures: pn_model::Pictures::One, ..Default::default() }) {
        f.camera = m.info.camera().to_string();
        f.reel = m.info.reel.clone();
        if let Some(d) = m.info.meta.get("date").and_then(|d| digits(d)) {
            f.at = d
        }
    }
    f
}
fn opens(pattern: &str) -> bool {
    ["camera", "reel", "date", "time", "year", "month", "day", "hour", "minute", "second"].iter().any(|w| pattern.contains(&format!("{{{w}}}")))
}
/// The folder of a copy: the pattern filled by what was recorded first.
pub fn subfolder(pattern: &str, p: &Plan, card: &str) -> Result<String> {
    Ok(part_of(&by_first("name", pattern, p, card)?, card))
}
/// A pattern filled by what was recorded first. A / in what its words stand for is none of the pattern.
pub fn by_first(what: &str, pattern: &str, p: &Plan, card: &str) -> Result<String> {
    let first = p.items.iter().filter(|i| medium(&i.from)).min_by_key(|i| (i.modified, i.from.clone()));
    let f = first.map(|i| facts(&i.from, i.modified, card, opens(pattern))).unwrap_or(Facts { card: card.into(), at: local(SystemTime::now()), ..Default::default() });
    fill(what, pattern, &mut |w, n| f.word(w).map(|x| x.replace('/', "_")).or_else(|| Some(format!("{:0n$}", 1))))
}
/// Renames what will be copied, in the order it was recorded. What lies beside a recording follows it; a recording in several files keeps its names, since it
/// would be none under others. The answer: files that keep their names although the pattern means them, and why.
pub fn rename(p: &mut Plan, pattern: &str, card: &str) -> Result<Vec<(String, String)>> {
    rename_by(p, pattern, card, &pn_media::others)
}
/// `others`: further pieces of the recording that a file begins.
fn rename_by(p: &mut Plan, pattern: &str, card: &str, others: &dyn Fn(&Path) -> Vec<PathBuf>) -> Result<Vec<(String, String)>> {
    check("rename", pattern)?;
    let mut kept = vec![];
    let mut order: Vec<(Facts, Key, Vec<usize>)> = vec![];
    for r in recordings(&p.items, others) {
        if r.several {
            let why = "it is one recording in several files, which belong together by their names";
            kept.extend(r.own.iter().map(|i| (p.items[*i].from.to_string_lossy().into_owned(), why.to_string())));
            continue;
        }
        let Some(first) = r.own.iter().map(|n| &p.items[*n]).min_by_key(|i| i.from.clone()) else { continue };
        // (the order is that of the recordings, whatever the pattern has)
        let f = facts(&first.from, first.modified, card, opens(pattern));
        order.push((f, r.key, r.all))
    }
    order.sort_by(|a, b| (&a.0.at, &a.1).cmp(&(&b.0.at, &b.1)));
    let renamed: HashSet<usize> = order.iter().flat_map(|o| o.2.iter().copied()).collect();
    let low = |f: &Path| f.to_string_lossy().to_lowercase();
    let mut taken: HashSet<String> = p.items.iter().enumerate().filter(|(n, _)| !renamed.contains(n)).map(|(_, i)| low(&i.to)).collect();
    for (count, (f, k, v)) in order.iter().enumerate() {
        let want = fill("rename", pattern, &mut |w, n| f.word(w).or_else(|| Some(format!("{:0n$}", count + 1))))?;
        let want = part_of(&want, &f.name);
        let all = |stem: &str| -> Vec<(usize, PathBuf)> {
            v.iter()
                .map(|n| {
                    let i = &p.items[*n];
                    let its = file_stem(&i.from.to_string_lossy()).to_string();
                    let more = its.strip_prefix(&*k.1).unwrap_or("");
                    let ext = i.from.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
                    (*n, i.to.with_file_name(format!("{stem}{more}{ext}")))
                })
                .collect()
        };
        // (two recordings of one name both keep their copy, each with what belongs to it)
        let mut names = all(&want);
        let mut n = 2;
        while names.iter().any(|x| taken.contains(&low(&x.1))) {
            names = all(&format!("{want} {n}"));
            n += 1;
        }
        for (i, to) in names {
            taken.insert(low(&to));
            p.items[i].to = to
        }
    }
    kept.sort();
    Ok(kept)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::tmp;
    use std::time::Duration;
    fn put(d: &Path, n: &str, at: u64) {
        let f = d.join(n);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, n.as_bytes()).unwrap();
        let t = UNIX_EPOCH + Duration::from_secs(1_790_000_000 + at);
        std::fs::File::options().append(true).open(&f).unwrap().set_modified(t).unwrap();
    }
    fn names(p: &Plan) -> Vec<String> {
        let mut v: Vec<String> = p.items.iter().map(|i| format!("{} > {}", i.from.file_name().unwrap().to_string_lossy(), i.to.strip_prefix(&p.folder).unwrap().to_string_lossy())).collect();
        v.sort();
        v
    }
    /// What lies beside a recording goes with it, the counter is in the order of recording, nothing is lost by two names that are one.
    #[test]
    fn what_belongs_to_a_recording_follows_it() {
        let d = tmp("ingest-presets").join("CARD");
        for (n, at) in [
            ("M4ROOT/CLIP/C0002.MP4", 100), ("M4ROOT/CLIP/C0002M01.XML", 101), ("M4ROOT/THMBNL/C0002T01.JPG", 100), ("M4ROOT/SUB/C0002S03.MP4", 100),
            ("M4ROOT/CLIP/C0001.MP4", 300), ("M4ROOT/CLIP/C0001M01.XML", 300), ("M4ROOT/MEDIAPRO.XML", 300),
            ("DCIM/DJI_0007.MP4", 200), ("DCIM/DJI_0007.LRF", 200), ("DCIM/DJI_0007.SRT", 200), ("DCIM/GX010034.MP4", 250), ("DCIM/GL010034.LRV", 250),
        ] {
            put(&d, n, at)
        }
        let mut p = crate::ingest::plan(&[d.to_string_lossy().into_owned()], &d.parent().unwrap().join("to"), "A").unwrap();
        assert_eq!(rename(&mut p, "{card}_{counter}", "CARD 1").unwrap(), vec![]);
        let want = [
            "C0001.MP4 > CARD/M4ROOT/CLIP/CARD 1_004.MP4", "C0001M01.XML > CARD/M4ROOT/CLIP/CARD 1_004M01.XML", "C0002.MP4 > CARD/M4ROOT/CLIP/CARD 1_001.MP4",
            "C0002M01.XML > CARD/M4ROOT/CLIP/CARD 1_001M01.XML", "C0002S03.MP4 > CARD/M4ROOT/SUB/CARD 1_001S03.MP4", "C0002T01.JPG > CARD/M4ROOT/THMBNL/CARD 1_001T01.JPG",
            "DJI_0007.LRF > CARD/DCIM/CARD 1_002.LRF", "DJI_0007.MP4 > CARD/DCIM/CARD 1_002.MP4", "DJI_0007.SRT > CARD/DCIM/CARD 1_002.SRT",
            "GL010034.LRV > CARD/DCIM/CARD 1_003.LRV", "GX010034.MP4 > CARD/DCIM/CARD 1_003.MP4", "MEDIAPRO.XML > CARD/M4ROOT/MEDIAPRO.XML",
        ];
        assert_eq!(names(&p), want);
        // one name for all: each keeps its copy, and what belongs to it
        let mut p = crate::ingest::plan(&[d.join("DCIM").to_string_lossy().into_owned()], &d.parent().unwrap().join("to"), "A").unwrap();
        rename(&mut p, "take", "").unwrap();
        assert_eq!(names(&p), ["DJI_0007.LRF > DCIM/take.LRF", "DJI_0007.MP4 > DCIM/take.MP4", "DJI_0007.SRT > DCIM/take.SRT", "GL010034.LRV > DCIM/take 2.LRV", "GX010034.MP4 > DCIM/take 2.MP4"]);
        // chapters of one recording belong together by their names
        put(&d, "DCIM/GX020034.MP4", 260);
        let mut p = crate::ingest::plan(&[d.join("DCIM").to_string_lossy().into_owned()], &d.parent().unwrap().join("to"), "A").unwrap();
        let kept = rename_by(&mut p, "take {counter:2}", "", &|f| if f.ends_with("GX010034.MP4") { vec![f.with_file_name("GX020034.MP4")] } else { vec![] }).unwrap();
        assert!(kept.iter().all(|k| k.0.contains("GX0") && k.1.contains("several files")) && kept.len() == 2, "{kept:?}");
        assert!(names(&p).iter().any(|n| n == "GX020034.MP4 > DCIM/GX020034.MP4"), "the later pieces too: {:?}", names(&p));
        assert!(names(&p).iter().any(|n| n == "GX010034.MP4 > DCIM/GX010034.MP4") && names(&p).iter().any(|n| n == "DJI_0007.MP4 > DCIM/take 01.MP4"), "{:?}", names(&p));
    }
    #[test]
    fn patterns() {
        let f = Facts { name: "C0001".into(), card: "A7".into(), camera: "ILCE-7RM5".into(), at: digits("2026:09:03 12:05:09").unwrap(), ..Default::default() };
        let of = |p: &str| fill("rename", p, &mut |w, n| f.word(w).or_else(|| Some(format!("{:0n$}", 7))));
        assert_eq!(of("{date}_{time} {camera} {name}.{counter:4}").unwrap(), "20260903_120509 ILCE-7RM5 C0001.0007");
        for bad in ["{nope}", "{name", "{name:3}", "{counter:x}", "{counter:0}"] {
            assert!(of(bad).is_err(), "{bad}");
        }
        assert_eq!(digits("2026-09-03T12:00:00+02:00").unwrap()[..4], ["2026", "09", "03", "12"]);
        assert_eq!(digits("yesterday"), None);
    }
}
