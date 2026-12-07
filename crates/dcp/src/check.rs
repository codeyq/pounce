//! What a package says of itself, checked against what it holds: every file of the asset map is there with its length; every asset of the
//! packing list has its size and SHA-1; the lists are what their schemas say (`lists`) and have the ids that the asset map has for them; every track file that a playlist names is in the
//! package and in its packing list (or, of a supplemental package, said to be elsewhere); an output profile list is of a composition that is there; the id of every MXF is the material number of its top-level file package (ST 429-3 9.3, ST 2067-2); durations and entry
//! points stay inside of the files. Findings are sentences; none, and the package is whole.
use crate::xml::{self, Element};
use crate::{Id, base64, lists, unbase64};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

/// Documents of packages: a playlist with the descriptors of hundreds of files has some megabytes.
const DOCUMENT: u64 = 64 << 20;
/// A file of the package in `dir` by the path that its asset map has. A path says nothing that is believed: what lies outside of the folder (by `..`, from the
/// root, over a link) is nobody's business who asks about a package, and what is no file is never read.
pub fn inside(dir: &Path, path: &str) -> Result<PathBuf, String> {
    let leaves = || format!("the path {path} leaves the package");
    if path.is_empty() || Path::new(path).components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(leaves());
    }
    let gone = |_| format!("{path} of the asset map is not there");
    let (root, p) = (dir.canonicalize().map_err(gone)?, dir.join(path));
    if !p.canonicalize().map_err(gone)?.starts_with(root) {
        return Err(leaves());
    }
    if p.is_file() { Ok(p) } else { Err(format!("{path} of the asset map is not there")) }
}
/// A document of the package in `dir`.
pub fn document(dir: &Path, path: &str) -> Result<String, String> {
    pn_base::bounded::text(&inside(dir, path)?, DOCUMENT).map_err(|e| e.to_string())
}
/// The UMID of the top-level file package of an MXF: its material number (the last 16 bytes of the first UMID of the header partition whose
/// UL is that of ST 330), as a package names the file. None: not found in the header.
pub fn mxf_id(file: &Path) -> Option<Id> {
    let head = pn_base::bounded::head(file, 256 * 1024).ok()?;
    // the file package's UMID is the one referred to by the essence container data (tag 2701h, 32 bytes)
    let at = head.windows(4).position(|w| w == [0x27, 0x01, 0x00, 0x20])?;
    let umid = head.get(at + 4..at + 36)?;
    let mut id = [0u8; 16];
    id.copy_from_slice(&umid[16..]);
    Some(Id(id))
}
/// The asset map of a package: id → path.
pub fn asset_map(dir: &Path) -> Result<(Element, HashMap<Id, String>), String> {
    let name = ["ASSETMAP.xml", "ASSETMAP"].into_iter().find(|n| dir.join(n).is_file()).ok_or("no ASSETMAP.xml (nor ASSETMAP)")?;
    let am = document(dir, name).and_then(|t| xml::parse(&t)).map_err(|e| format!("the asset map: {e}"))?;
    let mut ids = HashMap::new();
    for a in am.child("AssetList").map(|l| l.all("Asset").collect::<Vec<_>>()).unwrap_or_default() {
        let id = Id::parse(&a.text_of("Id")).ok_or("an asset of the asset map without a UUID")?;
        let path = a.child("ChunkList").and_then(|c| c.child("Chunk")).map(|c| c.text_of("Path")).unwrap_or_default();
        ids.insert(id, path);
    }
    Ok((am, ids))
}
/// Every finding of the package in `dir`; `elsewhere`: track files of a supplemental package's base are not looked for.
pub fn package(dir: &Path, elsewhere: bool) -> Vec<String> {
    watched(dir, elsewhere, &mut |_, _| true)
}
/// The same for who waits: `on` is told how many bytes of how many have their digest (an hour for a film of 170 GB), and says whether it goes on.
pub fn watched(dir: &Path, elsewhere: bool, on: &mut dyn FnMut(u64, u64) -> bool) -> Vec<String> {
    let mut v = vec![];
    if crate::place::unfinished(dir) {
        v.push("the package is being written, or was not finished".into());
    }
    let (map, paths) = match asset_map(dir) {
        Ok(x) => x,
        Err(e) => {
            v.push(e);
            return v;
        }
    };
    lists::map(dir, &map, &mut v);
    let mut pkls = vec![];
    let mut cpls = vec![];
    let mut opls = vec![];
    for (id, path) in &paths {
        let p = match inside(dir, path) {
            Ok(p) => p,
            Err(e) => {
                v.push(e);
                continue;
            }
        };
        if path.ends_with(".xml") {
            let list = document(dir, path).and_then(|t| xml::parse(&t));
            // ST 429-8 6.1, ST 2067-2 7.3.1 and Table 19: a list is known by the id that it has
            if let Ok(e) = &list
                && matches!(e.name.as_str(), "CompositionPlaylist" | "OutputProfileList" | "SidecarCompositionMap")
                && Id::parse(&e.text_of("Id")) != Some(*id)
            {
                v.push(format!("{path} says it is {}, the asset map {id}", e.text_of("Id")))
            }
            match list {
                Ok(e) if e.name == "PackingList" => pkls.push((*id, e)),
                Ok(e) if e.name == "CompositionPlaylist" => cpls.push((*id, e)),
                Ok(e) if e.name == "OutputProfileList" => opls.push((*id, e)),
                Ok(_) => {}
                Err(e) => v.push(format!("{path}: {e}")),
            }
        }
        if path.ends_with(".mxf") && mxf_id(&p) != Some(*id) {
            v.push(format!("{path}: its file package says {}, the asset map {id}", mxf_id(&p).map_or("nothing".into(), |x| x.to_string())));
        }
    }
    if pkls.is_empty() {
        v.push("no packing list".into());
    }
    let mut listed = HashMap::new();
    // (a list may name a file again and again: it is read once)
    let mut sums: HashMap<PathBuf, Result<[u8; 20], String>> = HashMap::new();
    let all = paths.values().filter_map(|p| inside(dir, p).ok()?.metadata().ok()).map(|m| m.len()).sum::<u64>().max(1);
    let mut done = 0;
    for (pid, pkl) in &pkls {
        lists::packing(pkl, &mut v);
        if Id::parse(&pkl.text_of("Id")) != Some(*pid) {
            v.push(format!("the packing list {pid} says it is {}", pkl.text_of("Id")));
        }
        for a in pkl.child("AssetList").map(|l| l.all("Asset").collect::<Vec<_>>()).unwrap_or_default() {
            let Some(id) = Id::parse(&a.text_of("Id")) else {
                v.push("an asset of the packing list without a UUID".into());
                continue;
            };
            listed.insert(id, ());
            let Some(path) = paths.get(&id) else {
                v.push(format!("{id} of the packing list is not in the asset map"));
                continue;
            };
            lists::kind(path, a, cpls.iter().chain(&opls).any(|c| c.0 == id), &mut v);
            // (why it is not looked at was said above)
            let Ok(p) = inside(dir, path) else { continue };
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if a.text_of("Size") != size.to_string() {
                // (another length is another file: its digest, which may take an hour, says nothing more)
                v.push(format!("{path}: {size} bytes, the packing list says {}", a.text_of("Size")));
                continue;
            }
            let sum = sums.entry(p).or_insert_with_key(|p| {
                let mut more = |n| {
                    done += n;
                    on(done.min(all), all)
                };
                crate::sha1::watched(p, &mut more).map_err(|e| e.to_string())
            });
            match (&*sum, unbase64(&a.text_of("Hash"))) {
                (Ok(h), Some(want)) if h.to_vec() == want => {}
                (Ok(h), _) => v.push(format!("{path}: its SHA-1 is {}, the packing list says {}", base64(h), a.text_of("Hash"))),
                (Err(e), _) => v.push(format!("{path}: {e}")),
            }
        }
    }
    for (id, opl) in &opls {
        if !listed.contains_key(id) {
            v.push(format!("the output profile list {id} is not in the packing list"));
        }
        // (one that comes with a supplement may be of a composition of what that supplements)
        let of = |c: &&(Id, Element)| [Some(c.0), Id::parse(&c.1.text_of("Id"))].contains(&Id::parse(&opl.text_of("CompositionPlaylistId")));
        let cpl = cpls.iter().find(of).map(|c| &c.1);
        if cpl.is_none() && !elsewhere {
            v.push(format!("the output profile list {id} is of the composition {}, which is not in the package (ST 2067-100 5.2.7)", opl.text_of("CompositionPlaylistId")));
        }
        lists::profile(&format!("the output profile list {id}"), opl, cpl, &mut v);
    }
    for (cid, cpl) in &cpls {
        if !listed.contains_key(cid) {
            v.push(format!("the playlist {cid} is not in the packing list"));
        }
        // the ids of reels and of the assets that are no track files (markers, composition metadata) are of nothing else (ST 429-7)
        let mut all = vec![];
        cpl.walk(&mut all);
        let own: Vec<String> = all
            .iter()
            .filter(|e| matches!(e.name.as_str(), "Reel" | "MainMarkers" | "CompositionMetadataAsset"))
            .map(|e| e.text_of("Id"))
            .collect();
        let mut every: HashMap<String, usize> = HashMap::new();
        all.iter().filter_map(|e| e.child("Id").map(|i| i.text.trim())).for_each(|i| *every.entry(i.to_string()).or_default() += 1);
        for id in own.iter().filter(|i| every.get(*i).is_some_and(|n| *n > 1)) {
            v.push(format!("the playlist {cid} has the id {id} twice"));
        }
        // of IMF, whose playlists have no reels: what is not in the packing list is not taken over, and nobody has its digest (ST 2067-2 8.3)
        let mut files: Vec<Id> = all.iter().filter_map(|e| Id::parse(&e.child("TrackFileId")?.text)).collect();
        files.sort_by_key(|i| i.0);
        files.dedup();
        for (id, path) in files.iter().filter_map(|i| Some((i, paths.get(i)?))).filter(|x| !listed.contains_key(x.0)) {
            v.push(format!("{path} ({id}) is in the asset map, not in the packing list"));
        }
        for r in all.iter().filter(|e| e.name == "Reel") {
            let mut assets = vec![];
            r.walk(&mut assets);
            let mut durations = vec![];
            for a in assets.iter().filter(|e| {
                matches!(
                    e.name.as_str(),
                    "MainPicture" | "MainSound" | "MainSubtitle" | "MainImageSequence" | "MainAudioSequence" | "Resource"
                )
            }) {
                let Some(id) = Id::parse(&a.text_of(if a.name == "Resource" { "TrackFileId" } else { "Id" })) else { continue };
                let intrinsic: i64 = a.text_of("IntrinsicDuration").parse().unwrap_or(-1);
                let entry: i64 = a.text_of("EntryPoint").parse().unwrap_or(0);
                let duration: i64 = a.text_of("Duration").parse().unwrap_or(intrinsic.saturating_sub(entry));
                if a.name == "Resource" && a.child("TrackFileId").is_none() {
                    continue;
                }
                if intrinsic < 0 || entry < 0 || duration < 1 || entry.saturating_add(duration) > intrinsic {
                    v.push(format!("{}: {id} plays {duration} from {entry} of {intrinsic}", a.name));
                }
                if a.name != "MainSubtitle" && matches!(a.name.as_str(), "MainPicture" | "MainSound") {
                    durations.push(duration);
                }
                match paths.get(&id) {
                    Some(_) if !listed.contains_key(&id) => v.push(format!("{} {id} is in the asset map, not in the packing list", a.name)),
                    Some(_) => {}
                    None if elsewhere => {}
                    None => v.push(format!("{} {id} is not in the package", a.name)),
                }
            }
            if durations.windows(2).any(|w| w[0] != w[1]) {
                v.push(format!("a reel whose assets last {durations:?} (ST 429-2 9.4: all the same)"));
            }
        }
    }
    v
}
