//! Files that only the program reads that wrote them (xchg-proprietary, fmt-affinity, fmt-dts): projects of other editors, documents, sound. Each is refused with
//! what that program can write instead and Pounce opens. The names of programs stand here to say what Pounce opens, for nothing else.
use pn_base::*;
use std::path::Path;

/// What a program writes that Pounce opens.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// The timeline, in these formats.
    Timeline(&'static str),
    /// No timeline: the finished movie, captions.
    Movie,
}
#[derive(Debug)]
pub struct Native {
    /// Endings of its files, without the dot.
    pub exts: &'static [&'static str],
    pub program: &'static str,
    pub way: Way,
}
const fn n(exts: &'static [&'static str], program: &'static str, way: Way) -> Native {
    Native { exts, program, way }
}
use Way::*;
/// Projects of other editors. What each of them exports is what its own documentation says.
pub const NATIVES: &[Native] = &[
    n(&["prproj"], "Premiere Pro", Timeline("XML, AAF, EDL")),
    n(&["drp", "drt", "dra"], "DaVinci Resolve", Timeline("FCPXML, AAF, OpenTimelineIO, EDL")),
    n(&["fcpbundle", "fcpproject"], "Final Cut Pro", Timeline("FCPXML")),
    n(&["fcp"], "Final Cut Pro 7", Timeline("XML")),
    n(&["avb", "avp"], "Media Composer", Timeline("AAF, EDL")),
    n(&["veg", "vf"], "VEGAS Pro", Timeline("XML, AAF, EDL")),
    n(&["ezp"], "EDIUS", Timeline("AAF, EDL")),
    n(&["kdenlive"], "Kdenlive", Timeline("OpenTimelineIO")),
    n(&["mlt"], "Shotcut", Timeline("EDL")),
    n(&["osp"], "OpenShot", Timeline("XML, EDL")),
    n(&["ptx", "ptf"], "Pro Tools", Timeline("AAF")),
    n(&["logicx"], "Logic Pro", Timeline("FCPXML, AAF")),
    n(&["cpr"], "Cubase", Timeline("AAF")),
    n(&["npr"], "Nuendo", Timeline("AAF")),
    n(&["sesx"], "Audition", Timeline("XML")),
    n(&["imovielibrary", "imovieproject", "rcproject"], "iMovie", Movie),
    n(&["aep", "aepx"], "After Effects", Movie),
    n(&["motn"], "Motion", Movie),
    n(&["wfp"], "Filmora", Movie),
    n(&["pds"], "PowerDirector", Movie),
    n(&["tscproj", "cmproj", "camproj"], "Camtasia", Movie),
    n(&["hfp"], "HitFilm", Movie),
];
/// Endings of projects that are folders on the disk and one document for people.
pub const FOLDERS: [&str; 8] = ["fcpbundle", "fcpproject", "imovielibrary", "imovieproject", "rcproject", "logicx", "dra", "cmproj"];
/// The project of another program lies here: a file, or a folder that is one document for people. (Of every other folder the name says nothing.)
pub fn lies(f: &Path) -> bool {
    native(f).is_some() && (f.is_file() || folder(f))
}
/// A folder that is the project of another program as a whole: what lies in it is that program's, what it rendered among it.
pub fn folder(f: &Path) -> bool {
    FOLDERS.contains(&file_ext(&f.to_string_lossy()).as_str()) && f.is_dir()
}
/// The program whose project a file is, by its ending.
pub fn native(f: &Path) -> Option<&'static Native> {
    let ext = file_ext(&f.to_string_lossy());
    NATIVES.iter().find(|n| n.exts.contains(&ext.as_str()))
}
/// Documents of Affinity.
pub const AFFINITY: [&str; 4] = ["af", "afphoto", "afdesign", "afpub"];
/// Streams of DTS that stand for themselves.
pub const DTS: [&str; 3] = ["dts", "dtshd", "dtsma"];
/// What nothing but the program reads that wrote it, and what to bring instead of it.
pub fn way_round(f: &Path) -> Option<String> {
    let name = f.file_name()?.to_string_lossy();
    let ext = file_ext(&name);
    if AFFINITY.contains(&ext.as_str()) {
        return Some(format!("{name} is a document that only Affinity reads: export it there as PSD, which keeps its layers, or as PDF, SVG or TIFF, and import that file"));
    }
    if DTS.contains(&ext.as_str()) {
        return Some(format!("{name} is sound in DTS, for which there is no decoder: make WAV or FLAC of it, and import that file"));
    }
    let n = native(f)?;
    Some(match n.way {
        Timeline(formats) => format!("{name} is a project that only {} reads: export its timeline there ({formats}), and import that file", n.program),
        Movie => format!("{name} is a project that only {} reads: export the movie there, its captions as SRT, and import that file", n.program),
    })
}

/// The document of a draft of JianYing or CapCut: a file that is called as it is, or the one in a folder.
pub use pn_interchange::draft_in as draft;
/// The document is metadata of Dolby Vision, by its beginning.
pub fn dolby(f: &Path) -> bool {
    file_ext(&f.to_string_lossy()) == "xml" && bounded::head(f, 8192).is_ok_and(|b| String::from_utf8_lossy(&b).contains("<DolbyLabsMDF"))
}
/// Why a file is no medium, and what is done with it instead.
pub fn instead(f: &Path) -> Option<String> {
    let draft = || draft(f).map(|_| format!("{} is a draft of JianYing or CapCut: interchange(op=import) makes a timeline of it", file_name(&f.to_string_lossy())));
    way_round(f).or_else(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_ending_once_and_none_that_is_opened() {
        let all: Vec<&str> = NATIVES.iter().flat_map(|n| n.exts).chain(&AFFINITY).chain(&DTS).copied().collect();
        for (i, e) in all.iter().enumerate() {
            assert!(!all[..i].contains(e) && e.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{e}");
            assert!(!crate::import::importable(Path::new(&format!("/x/a.{e}"))), "{e} is opened");
            assert!(pn_interchange::FORMATS.iter().all(|f| !f.exts.contains(e)), "{e} is a format that is read");
            let w = way_round(Path::new(&format!("/x/Cut.{}", e.to_uppercase()))).unwrap();
            assert!(w.starts_with(&format!("Cut.{} is ", e.to_uppercase())) && w.ends_with("import that file"), "{w}");
        }
        // what is exported there is what is read here
        for n in NATIVES {
            if let Timeline(l) = n.way {
                for f in l.split(", ") {
                    let id = match f { "XML" => "xmeml".to_string(), "OpenTimelineIO" => "otio".to_string(), f => f.to_lowercase() };
                    assert!(pn_interchange::FORMATS.iter().any(|x| x.id == id && x.import), "{f}");
                }
            }
        }
        assert!(FOLDERS.iter().all(|e| NATIVES.iter().any(|n| n.exts.contains(e))));
        assert!(way_round(Path::new("/x/a.mov")).is_none() && way_round(Path::new("/x/prproj")).is_none());
    }
}
