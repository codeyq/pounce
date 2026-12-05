//! Preset files of VST 3 plug-ins (.vstpreset), where the SDK's documentation says they lie: Library/Audio/Presets/<maker>/<plug-in>/ of the
//! person and of the system (`POUNCE_VST3_PRESETS` names other folders, for tests). The format: the comment at the head of
//! public.sdk/source/vst/vstpresetfile.h of the VST 3 SDK 3.8.1 (MIT): "VST3", version (int32), the class id as 32 ASCII characters, the
//! offset of the chunk list (int64); the list: "List", count (int32), then id (4), offset (int64), size (int64) for each; little endian.
use pn_base::{Context, Result, ensure};
use std::path::{Path, PathBuf};

pub fn folders() -> Vec<PathBuf> {
    let mut v = super::folders_of("POUNCE_VST3_PRESETS", "Library/Audio/Presets");
    // (those of the person first)
    v.reverse();
    v
}
/// Names stand for themselves in paths: what would be another folder is not.
fn part(s: &str) -> String {
    s.chars().map(|c| if c == '/' || c == ':' { '_' } else { c }).collect()
}
/// The preset files of a class, by name; files of another class are left out.
pub fn files(vendor: &str, name: &str, cid: &str) -> Vec<(String, PathBuf)> {
    let mut v = vec![];
    for f in folders() {
        let d = f.join(part(vendor)).join(part(name));
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for p in rd.filter_map(|e| e.ok().map(|e| e.path())) {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vstpreset")) && class_of(&p).is_ok_and(|c| c.eq_ignore_ascii_case(cid))
            {
                v.push((p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), p));
            }
        }
    }
    v.sort();
    v
}
const MOST: u64 = 64 << 20;
fn class_of(p: &Path) -> Result<String> {
    let h = pn_base::bounded::head(p, 48)?;
    ensure!(h.len() == 48 && &h[..4] == b"VST3", "no VST3 preset");
    Ok(String::from_utf8_lossy(&h[8..40]).into_owned())
}
/// The state of the component and of the controller that a preset file holds.
#[derive(Debug, PartialEq)]
pub struct Parts {
    pub cid: String,
    pub component: Vec<u8>,
    pub controller: Option<Vec<u8>>,
}
pub fn read(p: &Path) -> Result<Parts> {
    let bytes = pn_base::bounded::read(p, MOST).with_context(|| format!("{} cannot be read", p.display()))?;
    parse(&bytes).with_context(|| format!("{} is no VST3 preset that can be read", p.display()))
}
pub fn parse(b: &[u8]) -> Result<Parts> {
    let word =
        |at: usize| -> Result<i32> { Ok(i32::from_le_bytes(*b.get(at..at + 4).context("short")?.first_chunk::<4>().context("short")?)) };
    let long =
        |at: usize| -> Result<i64> { Ok(i64::from_le_bytes(*b.get(at..at + 8).context("short")?.first_chunk::<8>().context("short")?)) };
    ensure!(b.get(..4) == Some(b"VST3"), "it does not begin with VST3");
    ensure!(word(4)? >= 1, "version {}", word(4)?);
    let cid = String::from_utf8(b.get(8..40).context("short")?.to_vec()).context("the class id is no text")?;
    let list = usize::try_from(long(40)?).context("the list is before the file")?;
    ensure!(b.get(list..list + 4) == Some(b"List"), "there is no list of chunks");
    let count = word(list + 4)?;
    ensure!((0..=1024).contains(&count), "{count} chunks");
    let (mut component, mut controller) = (None, None);
    for i in 0..count as usize {
        let at = list + 8 + i * 20;
        let id = b.get(at..at + 4).context("short")?;
        let (off, size) = (usize::try_from(long(at + 4)?)?, usize::try_from(long(at + 12)?)?);
        let data = b.get(off..off.checked_add(size).context("too long")?).context("a chunk beyond the end")?.to_vec();
        match id {
            b"Comp" => component = Some(data),
            b"Cont" => controller = Some(data),
            _ => {}
        }
    }
    Ok(Parts { cid, component: component.context("it holds no state of the component")?, controller })
}
/// A preset file of these parts (for tests and for what is saved).
pub fn write(cid: &str, component: &[u8], controller: Option<&[u8]>) -> Vec<u8> {
    let mut v = b"VST3".to_vec();
    v.extend(1i32.to_le_bytes());
    let mut id = cid.as_bytes().to_vec();
    id.resize(32, b'0');
    v.extend(&id);
    v.extend(0i64.to_le_bytes());
    let mut chunks = vec![(*b"Comp", v.len(), component.len())];
    v.extend(component);
    if let Some(c) = controller {
        chunks.push((*b"Cont", v.len(), c.len()));
        v.extend(c);
    }
    let list = v.len() as i64;
    v[40..48].copy_from_slice(&list.to_le_bytes());
    v.extend(b"List");
    v.extend((chunks.len() as i32).to_le_bytes());
    for (id, off, size) in chunks {
        v.extend(id);
        v.extend((off as i64).to_le_bytes());
        v.extend((size as i64).to_le_bytes());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_read_as_written_and_damage_is_refused() {
        let cid = "50A0C001111122223333444400000002";
        let f = write(cid, b"comp", Some(b"cont"));
        assert_eq!(parse(&f).unwrap(), Parts { cid: cid.into(), component: b"comp".to_vec(), controller: Some(b"cont".to_vec()) });
        assert_eq!(parse(&write(cid, b"x", None)).unwrap().controller, None);
        assert!(parse(&f[..f.len() - 1]).is_err() && parse(b"VST2").is_err());
        let mut bad = f.clone();
        bad[40..48].copy_from_slice(&(f.len() as i64 + 10).to_le_bytes());
        assert!(parse(&bad).is_err());
        let mut far = f.clone();
        let at = f.len() - 20 + 4;
        far[at..at + 8].copy_from_slice(&(1i64 << 40).to_le_bytes());
        assert!(parse(&far).is_err(), "a chunk beyond the end");
    }
}
