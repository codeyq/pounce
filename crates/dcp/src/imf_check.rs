//! What a composition of IMF says, checked against its track files and the standards: ST 2067-3 (segments, sequences, resources), ST 2067-2
//! (descriptors, sound), ST 2067-21 and RDD 45 (pictures). `check::package` checks the files, their sizes and digests. Findings are sentences.
use crate::Id;
use crate::regxml::Descriptor;
use crate::xml::{self, Element};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Frames or samples and their rate, as seconds that can be compared: (units × den, num).
fn same(a: (i64, (i64, i64)), b: (i64, (i64, i64))) -> bool {
    a.0 as i128 * a.1.1 as i128 * b.1.0 as i128 == b.0 as i128 * b.1.1 as i128 * a.1.0 as i128
}
fn rate(s: &str) -> Option<(i64, i64)> {
    let mut v = s.split([' ', '/']).filter_map(|x| x.parse::<i64>().ok());
    match (v.next(), v.next()) {
        (Some(n), Some(d)) if n > 0 && d > 0 => Some((n, d)),
        _ => None,
    }
}
/// The same element, names without prefixes: where the two differ, as a path. (Documents have an end to how deep they are: `xml::parse`.)
fn differ(a: &Element, b: &Element) -> Option<String> {
    if a.name != b.name {
        return Some(format!("{} in place of {}", b.name, a.name));
    }
    if a.children.is_empty() && b.children.is_empty() && a.text.trim() != b.text.trim() {
        return Some(format!("{} is {}, not {}", a.name, b.text.trim(), a.text.trim()));
    }
    let names = |e: &Element| {
        let mut v: Vec<String> = e.children.iter().map(|c| c.name.clone()).collect();
        v.sort();
        v
    };
    if names(a) != names(b) {
        return Some(format!("{} has other elements", a.name));
    }
    let mut of: HashMap<&str, std::collections::VecDeque<&Element>> = HashMap::new();
    b.children.iter().for_each(|y| of.entry(&y.name).or_default().push_back(y));
    a.children.iter().find_map(|x| of.get_mut(x.name.as_str())?.pop_front().and_then(|y| differ(x, y)))
}
/// Findings of every composition of the package in `dir`; track files that are in no folder of `others` (the packages it supplements) and not
/// in it are named.
pub fn compositions(dir: &Path, others: &[PathBuf]) -> Vec<String> {
    let mut v = vec![];
    let mut files: HashMap<Id, PathBuf> = HashMap::new();
    let mut cpls = vec![];
    for (k, d) in std::iter::once(dir).chain(others.iter().map(PathBuf::as_path)).enumerate() {
        let paths = match crate::check::asset_map(d) {
            Ok((_, p)) => p,
            Err(e) => return vec![format!("{}: {e}", d.display())],
        };
        for (id, p) in paths {
            // (what cannot be read is said by `check::package`)
            let Ok(file) = crate::check::inside(d, &p) else { continue };
            if k == 0 && p.ends_with(".xml") {
                match crate::check::document(d, &p).and_then(|t| xml::parse(&t)) {
                    Ok(e) if e.name == "CompositionPlaylist" => cpls.push(e),
                    Ok(_) => {}
                    Err(e) => v.push(format!("{p}: {e}")),
                }
            }
            files.insert(id, file);
        }
    }
    if cpls.is_empty() {
        v.push("no composition playlist".into());
    }
    for c in &cpls {
        composition(c, &files, &mut v);
    }
    v
}
fn composition(cpl: &Element, files: &HashMap<Id, PathBuf>, v: &mut Vec<String>) {
    let app = cpl.child("ExtensionProperties").map(|e| e.text_of("ApplicationIdentification")).unwrap_or_default();
    let (jpeg, prores) = (app.contains("/2067-21/"), app.contains("rdd45"));
    if !jpeg && !prores {
        v.push(format!("the application '{app}' is neither #2E (ST 2067-21) nor ProRes (RDD 45)"));
    }
    let Some(edit) = rate(&cpl.text_of("EditRate")) else {
        v.push("a composition without an edit rate".into());
        return;
    };
    let descriptors: HashMap<String, &Element> = cpl
        .child("EssenceDescriptorList")
        .map(|l| l.all("EssenceDescriptor").filter_map(|e| Some((e.text_of("Id"), e.children.iter().find(|c| c.name != "Id")?))).collect())
        .unwrap_or_default();
    let mut known: HashMap<Id, Option<Descriptor>> = HashMap::new();
    let mut sampling = None;
    for (k, seg) in cpl.child("SegmentList").map(|l| l.all("Segment").collect::<Vec<_>>()).unwrap_or_default().iter().enumerate() {
        let sequences: Vec<&Element> =
            seg.child("SequenceList").map(|l| l.children.iter().filter(|s| s.name != "MarkerSequence").collect()).unwrap_or_default();
        if sequences.iter().filter(|s| s.name == "MainImageSequence").count() != 1 {
            v.push(format!("segment {} has not one sequence of pictures", k + 1));
        }
        let mut lasts: Option<(i64, (i64, i64))> = None;
        for s in &sequences {
            let mut units = 0i64;
            let mut r = edit;
            for x in s.child("ResourceList").map(|l| l.all("Resource").collect::<Vec<_>>()).unwrap_or_default() {
                let n = |k: &str, other: i64| x.text_of(k).parse::<i64>().unwrap_or(other);
                let (whole, entry) = (n("IntrinsicDuration", -1), n("EntryPoint", 0));
                let (play, times) = (n("SourceDuration", whole.saturating_sub(entry)), n("RepeatCount", 1));
                r = rate(&x.text_of("EditRate")).unwrap_or(edit);
                units = units.saturating_add(play.saturating_mul(times));
                let Some(id) = Id::parse(&x.text_of("TrackFileId")) else {
                    v.push(format!("{}: a resource without a track file", s.name));
                    continue;
                };
                if play < 1 || entry < 0 || entry.saturating_add(play) > whole {
                    v.push(format!("{}: {id} plays {play} from {entry} of {whole}", s.name));
                }
                let Some(said) = descriptors.get(&x.text_of("SourceEncoding")) else {
                    v.push(format!("{}: {id} has no descriptor in the playlist", s.name));
                    continue;
                };
                let Some(path) = files.get(&id) else {
                    v.push(format!("{}: {id} is not in the package", s.name));
                    continue;
                };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let first = !known.contains_key(&id);
                let d = known.entry(id).or_insert_with(|| Descriptor::of(path).map_err(|e| v.push(format!("{name}: {e}"))).ok());
                let Some(d) = d else { continue };
                // (a header may leave the length to the index)
                if d.length >= 0 && d.length != whole {
                    v.push(format!("{name} has {} edit units, the playlist says {whole}", d.length));
                }
                if (d.rate.0 as i64, d.rate.1 as i64) != r && s.name != "SubtitlesSequence" {
                    v.push(format!("{name} is edited at {}/{}, the playlist says {}/{}", d.rate.0, d.rate.1, r.0, r.1));
                }
                if !first {
                    continue;
                }
                let mut w = xml::Writer::default();
                d.write(&mut w);
                match xml::parse(&w.finish()) {
                    Ok(is) => {
                        if let Some(x) = differ(&is, said) {
                            v.push(format!("{name}: the playlist's descriptor: {x}"));
                        }
                    }
                    Err(e) => v.push(format!("{name}: {e}")),
                }
                // ST 2067-5 5.2.1
                if d.pattern[8..15] != [0x0d, 0x01, 0x02, 0x01, 0x01, 0x01, 0x01] {
                    v.push(format!("{name} is not OP1a of one track"));
                }
                match s.name.as_str() {
                    "MainImageSequence" => picture(&name, d, jpeg, edit, v),
                    "MainAudioSequence" => sound(&name, d, &mut sampling, v),
                    _ => {}
                }
            }
            match lasts {
                None => lasts = Some((units, r)),
                Some(l) if !same(l, (units, r)) => {
                    v.push(format!("segment {}: {} lasts another time than the first sequence", k + 1, s.name))
                }
                _ => {}
            }
        }
        // ST 2067-21 8.3.2, which RDD 45 7.4 takes over
        if let (Some((units, r)), Some(hz)) = (lasts, sampling) {
            if r == edit && (hz as i64 * edit.1) % edit.0 != 0 && units % 5 != 0 {
                v.push(format!("segment {} lasts {units} frames: at this rate a multiple of five", k + 1));
            }
        }
    }
}
/// ST 2067-21 7.1.2, Tables 2, 7, 9, 11 and 13; RDD 45 6.4, 6.5.
fn picture(name: &str, d: &Descriptor, jpeg: bool, edit: (i64, i64), v: &mut Vec<String>) {
    let t = |s: &str| d.text(s).unwrap_or_default();
    let rgb = d.kind() == "RGBADescriptor";
    if !rgb && d.kind() != "CDCIDescriptor" {
        v.push(format!("{name}: pictures described by {}", d.kind()));
        return;
    }
    if !crate::imf::RATES.contains(&(edit.0 as u32, edit.1 as u32)) {
        v.push(format!("{name}: {}/{} frames a second are not of an IMF master", edit.0, edit.1));
    }
    let coding = t("PictureCompression");
    let want = if jpeg {
        (".04010202.0301", "JPEG2000SubDescriptor", "JPEG 2000")
    } else {
        (".04010202.0306", "ContainerConstraintsSubDescriptor", "ProRes")
    };
    if !coding.contains(want.0) || (!jpeg && coding.ends_with("03060100")) {
        v.push(format!("{name}: {coding} is not a coding of {} that the application has", want.2));
    }
    if !d.subs().contains(&want.1) {
        v.push(format!("{name}: no {}", want.1));
    }
    for e in ["TransferCharacteristic", "ColorPrimaries", "FrameLayout", "ImageAspectRatio"] {
        if t(e).is_empty() {
            v.push(format!("{name}: no {e}"));
        }
    }
    if !rgb && t("CodingEquations").is_empty() {
        v.push(format!("{name}: no CodingEquations"));
    }
    if rgb {
        let levels = (d.number("ComponentMinRef").unwrap_or(1), d.number("ComponentMaxRef").unwrap_or(0));
        let full = [255, 1023, 4095, 65535].map(|m| (0, m));
        let video = [(16, 235), (64, 940), (256, 3760), (4096, 60160)];
        if !full.contains(&levels) && !video.contains(&levels) {
            v.push(format!("{name}: codes from {} to {} are of no quantization of ST 2067-21", levels.0, levels.1));
        }
        if jpeg && t("ScanningDirection").is_empty() {
            v.push(format!("{name}: no ScanningDirection"));
        }
    }
    if jpeg && !t("ContainerFormat").ends_with(".0d010301.020c0600") && t("FrameLayout") == "FullFrame" {
        v.push(format!("{name}: progressive pictures are wrapped as ST 422 P1"));
    }
}
/// ST 2067-2 5.3 and Tables 4, 5 and 7.
fn sound(name: &str, d: &Descriptor, sampling: &mut Option<u64>, v: &mut Vec<String>) {
    let hz = d.rate.0 as u64;
    if d.kind() != "WAVEPCMDescriptor" || !matches!(hz, 48000 | 96000) || d.number("QuantizationBits") != Some(24) {
        v.push(format!(
            "{name}: {} of {hz} Hz and {} bits; IMF has wave sound of 48 or 96 kHz and 24 bits",
            d.kind(),
            d.number("QuantizationBits").unwrap_or(0)
        ));
    }
    if sampling.is_some_and(|s| s != hz) {
        v.push(format!("{name}: {hz} Hz beside another sampling rate"));
    }
    *sampling = Some(hz);
    if d.text("ChannelAssignment").as_deref() != Some("urn:smpte:ul:060e2b34.0401010d.04020210.04010000") {
        v.push(format!("{name}: no channel assignment of ST 2067-2"));
    }
    let subs = d.subs();
    let count = |k: &str| subs.iter().filter(|s| **s == k).count() as u64;
    if count("SoundfieldGroupLabelSubDescriptor") != 1 || Some(count("AudioChannelLabelSubDescriptor")) != d.number("ChannelCount") {
        v.push(format!("{name}: not one soundfield group with a label for each channel"));
    }
}
