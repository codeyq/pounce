//! The library of looks: LUT files in the library folders, camera makers' LUTs recognised by what is in them (or, with less to say for it, by
//! name), the built-in looks and camera conversions; which LUT fits a camera, and where a missing official one comes from
//!  1.2 to 1.7).
use crate::lazy::{Lazy, Wake};
use pn_base::*;
use pn_color::{Category, SPACES, closed, find_space, guess_input, guess_unpublished, input_space};
use pn_model::{MediaItem, Project};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RootKind {
    /// ~/Library/Application Support/Pounce/LUTs
    Library,
    /// Folders of the project.
    Project,
    /// LUT folders of other applications on this Mac.
    System,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Root {
    pub path: String,
    pub name: String,
    #[serde(skip)]
    kind: u8,
}
impl Root {
    pub fn kind(&self) -> RootKind {
        [RootKind::Library, RootKind::Project, RootKind::System][self.kind.min(2) as usize]
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LutFile {
    pub path: Arc<str>,
    /// File name without extension.
    pub name: Arc<str>,
    /// Folder below its root, "" = the root itself.
    pub folder: Arc<str>,
    pub root: usize,
    /// 33 for 33³, entries for 1D.
    pub size: u32,
    pub one_d: bool,
    pub title: String,
    /// Camera space it expects: known from its content, else judged from its name; "" = a look for finished pictures.
    pub input: &'static str,
    pub vendor: &'static str,
    /// Why it may be called its maker's.
    pub origin: Origin,
    /// The published file it is, when its content is known.
    pub known: Option<&'static Known>,
}
/// Why a LUT may be called its maker's. Anybody can give a file an official name.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Unknown,
    /// Named as the maker names its LUTs; nothing is known about the content.
    Name,
    /// Byte for byte a file that the maker published.
    Content,
}
/// A file as its maker published it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Known {
    pub sha256: &'static str,
    pub bytes: u64,
    pub vendor: &'static str,
    /// Space it expects, "" = not a conversion from a camera space.
    pub space: &'static str,
    /// Cameras for which it is published.
    pub models: &'static [&'static str],
    pub name: &'static str,
    /// 0 = the conversion to use, more = older or more vivid ones.
    pub rank: u8,
}
const fn k(sha256: &'static str, bytes: u64, space: &'static str, models: &'static [&'static str], name: &'static str, rank: u8) -> Known {
    Known { sha256, bytes, vendor: "DJI", space, models, name, rank }
}
/// Files of https://www.dji.com  1.7). Only their fingerprints are part of Pounce.
pub const KNOWN: &[Known] = &[
    k(
        "b18162854ab47702068410c33afa98a8cb6eef159fc5a04ce0e65fad0fd8947e",
        1_042_315,
        "dlogm",
        &["Mini 4 Pro", "Air 3", "Air 3S", "Avata 2", "Flip", "Mavic 3", "Mavic 3 Pro", "O4 Air Unit", "Osmo 360", "Osmo Action 5 Pro", "Osmo Nano", "Osmo Pocket 3"],
        "DJI Mini 4 Pro D-Log M to Rec.709 V1",
        0,
    ),
    k("d029a958519a41f3fb98ce9ad11cc1f3fe9c7c8c48a91955136363bcc19847b9", 1_401_638, "dlog-dgamut", &["Osmo Pocket 4", "Osmo Pocket 4P"], "DJI OSMO Pocket 4 D-Log to Rec.709 V2.0", 0),
    k("ca8bc7d3bf382512ed9501137c8b88d1829ae9b22a84965d7d2e1339f615de72", 1_401_638, "dlog-dgamut", &["Osmo Pocket 4", "Osmo Pocket 4P", "Mavic 4 Pro"], "DJI OSMO Pocket 4 D-Log to Rec.709 V1.0", 1),
    k("95afff501afd0343c3c1a5f1cf7bc34c8d5ed5765474444b58e9db8a8b7e58fb", 1_401_638, "dlog-dgamut", &["Osmo Pocket 4"], "DJI OSMO Pocket 4 D-Log to Rec.709 vivid V2.0", 2),
    k("bb3c9b282c21e2974e67d73c9b62ef6c3bc9092d63b713c44ecc4e0de3eccfad", 1_401_638, "dlog-dgamut", &["Osmo Pocket 4"], "DJI OSMO Pocket 4 D-Log to Rec.709 vivid V1.0", 3),
    k("ca19fb2da9ddb82261a6baa86a511ce22bb46a1d6ca5bf50ca4c4dbbd71eb1a1", 858_398, "dlog2", &["Osmo Pocket 4P"], "DJI OSMO Pocket 4P D-Log2 to Rec.709 V1.0 (33)", 1),
    k("fa6537da3235c281da6e361806d3e9ee93f5532ad95471878c5d6c05157caa9c", 6_566_125, "dlog2", &["Osmo Pocket 4P"], "DJI OSMO Pocket 4P D-Log2 to Rec.709 V1.0 (65)", 0),
    k("f00d2f8621d8fe3edcfc77a4d4969a8361aaf0a5804196df7d37dcaa2e925fed", 1_401_638, "dlogm", &["Mavic 4 Pro"], "DJI Mavic 4 Pro D-Log M to Rec.709 V1", 0),
    k("4f6a8b09849b09af3faf8af0fd7646b5c68658bd9f27170480fd4074cb7fbfbe", 1_401_638, "dlog-dgamut", &["Mavic 4 Pro"], "DJI Mavic 4 Pro D-Log to Rec.709 vivid V1", 2),
    k("1972eb9b05699ba19d4aaa67aaa5fb00b46935c60ba9219183289f79e044cbb2", 753_738, "dlogm", &["Osmo Action 6"], "DJI OSMO Action 6 D-LogM to Rec.709 LUT-11.17", 0),
    k("ac3e114ba6467d27f97295bf91532428bddc05fb61922635d9271d57ecbc9d48", 1_401_631, "dlogm", &["Mavic 2 Pro", "Air 2S"], "DLog-M to Rec709 (Mavic 2 Pro, Air 2S)", 1),
    k("5e21b78dc23af8287b14301ec2c3803e6707385681ad348f4754aae2fd4562ee", 1_401_690, "dlog-dgamut", &["Mavic 3"], "DJI Mavic 3 D-Log to Rec.709 V1", 0),
    k("5cd863a4776a6c2c6adea662d5ff1f06a032a6853506f1b1cd5b5bd910270a90", 1_401_630, "dlog-dgamut", &["Mavic 3"], "DJI Mavic 3 D-Log to Rec.709 vivid V1", 2),
    k("0a576b299d8c7b9310a41fcbcac983bfaaf626e8bc3d4acc6cc15fb33972dab8", 1_401_640, "dlog-dgamut", &["Zenmuse X7"], "D-Log to Rec709 (Zenmuse X7, 2017)", 0),
    k("4be0a4b14b5af8e68afa76de8f0995a2bc52e2dc34599c42367e4a3267e68ab5", 159_843, "", &["Zenmuse X7"], "Linear to D-Log (Zenmuse X7)", 0),
];
#[cfg(test)]
const MORE: &[Known] = &[k("f9d723d3e2fb59c8e45ad7ca833c4dc77f09008b026815c0a3bc718f013eaf4b", 14, "dlogm", &["Mini 4 Pro"], "DJI test LUT", 0)];
#[cfg(not(test))]
const MORE: &[Known] = &[];
/// The published file with this content. The size is compared first: hardly any file has to be read.
fn known(p: &Path, bytes: u64) -> Option<&'static Known> {
    let table = |f: &dyn Fn(&Known) -> bool| KNOWN.iter().chain(MORE).find(|x| x.bytes == bytes && f(x));
    table(&|_| true)?;
    let h = crate::hash::sha256(&pn_base::bounded::read(p, bytes).ok()?);
    table(&|x| x.sha256 == h)
}
impl LutFile {
    /// The content is known: it is the maker's file.
    pub fn official(&self) -> bool {
        self.origin == Origin::Content
    }
    /// One LUT file on its own, read here (commands).
    pub fn read(p: &Path) -> LutFile {
        describe(p, p.parent().map(|d| file_name(&d.to_string_lossy()).to_string()).unwrap_or_default(), 0)
    }
    /// Converts camera log, rather than styling a finished picture.
    pub fn camera(&self) -> bool {
        input_space(self.input).is_some_and(|s| s.cat == Category::Camera)
    }
    /// "33³"
    pub fn size_text(&self) -> String {
        if self.one_d { format!("{} × 1D", self.size) } else { format!("{}³", self.size) }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Library {
    pub roots: Vec<Root>,
    pub files: Vec<LutFile>,
}
/// A page of the web. It is made here only, from `OFFICIAL` and `UPLOADS`: nothing else is ever opened in the browser, and only when a button is pressed.
/// Pounce itself opens no connection.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct WebPage(&'static str);
impl WebPage {
    pub fn url(self) -> &'static str {
        self.0
    }
    pub fn host(self) -> &'static str {
        let s = self.0.split_once("://").map_or(self.0, |x| x.1);
        s.split('/').next().unwrap_or(s)
    }
}
/// Where a platform takes films (out-upload): the page that the person opens, with the film and its words in hand. Nothing is sent to it: what goes there the person chooses
/// on the page, signed in with their own account.
#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub struct Upload {
    pub id: &'static str,
    pub name: &'static str,
    pub page: WebPage,
    /// The presets that are made for it begin so.
    pub preset: &'static str,
}
pub const UPLOADS: [Upload; 6] = [
    Upload { id: "youtube", name: "YouTube", page: WebPage("https://studio.youtube.com/"), preset: "youtube" },
    Upload { id: "bilibili", name: "Bilibili", page: WebPage("https://member.bilibili.com/platform/upload/video/frame"), preset: "bilibili" },
    Upload { id: "vimeo", name: "Vimeo", page: WebPage("https://vimeo.com/upload"), preset: "vimeo" },
    Upload { id: "tiktok", name: "TikTok", page: WebPage("https://www.tiktok.com/upload"), preset: "tiktok" },
    // places where people look at versions and write to them (collab-review-services): what is written there comes back as the list that they let one download
    Upload { id: "frameio", name: "Frame.io", page: WebPage("https://app.frame.io/"), preset: "h264_1080" },
    Upload { id: "dropbox_replay", name: "Dropbox Replay", page: WebPage("https://replay.dropbox.com/"), preset: "h264_1080" },
];
/// Those of them where versions are reviewed.
pub const REVIEWS: [&str; 3] = ["frameio", "dropbox_replay", "vimeo"];
/// A host whose pages can be opened in the browser.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Host {
    pub host: &'static str,
    /// Whose LUTs are there, or who takes films.
    pub vendor: &'static str,
    pub pages: Vec<WebPage>,
}
/// Every host, with the pages that the buttons open.
pub fn hosts() -> Vec<Host> {
    let mut v: Vec<Host> = vec![];
    for (vendor, page) in OFFICIAL.iter().filter_map(|x| x.page.map(|p| (x.vendor, p))).chain(UPLOADS.iter().map(|u| (u.name, u.page))) {
        let i = v.iter().position(|h| h.host == page.host()).unwrap_or_else(|| {
            v.push(Host { host: page.host(), vendor, pages: vec![] });
            v.len() - 1
        });
        if !v[i].pages.contains(&page) {
            v[i].pages.push(page)
        }
    }
    v.sort_by_key(|h| h.vendor);
    v
}
/// LUTs a camera maker publishes: what they are called and where they are offered.
#[derive(Copy, Clone, Debug, PartialEq, Serialize)]
pub struct Official {
    pub space: &'static str,
    pub vendor: &'static str,
    pub example: &'static str,
    /// None: it is named, and nothing is opened.
    pub page: Option<WebPage>,
}
const fn o(space: &'static str, vendor: &'static str, example: &'static str, page: &'static str) -> Official {
    Official { space, vendor, example, page: if page.is_empty() { None } else { Some(WebPage(page)) } }
}
pub const OFFICIAL: &[Official] = &[
    o("nlog", "Nikon", "N-Log_BT2020_to_REC709_BT1886_size_33.cube", "https://downloadcenter.nikonimglib.com/en/download/sw/258.html"),
    o("slog3-sgamut3cine", "Sony", "SLog3SGamut3.CineToLC-709.cube", "https://sony-cinematography.com/resources/luts/"),
    o("dlogm", "DJI", "DJI Mini 4 Pro D-Log M to Rec.709 V1_.cube", "https://www.dji.com/mini-4-pro/downloads"),
    o("dlog-dgamut", "DJI", "DJI OSMO Pocket 4 D-Log to Rec.709 V2.0.cube", "https://www.dji.com/uk/downloads/products/osmo-pocket-4"),
    o("dlog2", "DJI", "DJI OSMO Pocket 4P D-Log2 to Rec.709 V1.0 size33.cube", "https://www.dji.com/uk/downloads/products/osmo-pocket-4"),
    o("applelog", "Apple", "AppleLogToRec709-v1.0.cube", "https://developer.apple.com/download/all/?q=Apple%20log%20profile"),
    o("applelog2", "Apple", "AppleLog2ToRec709-v1.0.cube", "https://developer.apple.com/download/all/?q=Apple%20log%20profile"),
    // curves without a formula: their makers have the LUTs on their own pages
    o("bmdfilm4", "Blackmagic", "Blackmagic Pocket 4K Film to Video v4.cube", ""),
    o("bmdfilm3", "Blackmagic", "Blackmagic 4.6K Film to Video v3.cube", ""),
    o("bmdfilm6", "Blackmagic", "Blackmagic Gen 6 Film to Video.cube", ""),
    o("zlog2", "Z CAM", "Z-Log2 to Rec709.cube", ""),
    o("omlog400", "OM System", "OM-Log400 to Rec709.cube", ""),
];
pub fn official(space: &str) -> Option<&'static Official> {
    OFFICIAL.iter().find(|x| x.space == space)
}
fn plain(s: &str) -> String {
    s.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}
/// Is this the kind of name the maker of `space` gives to its own LUTs?
pub fn is_official(name: &str, space: &str) -> bool {
    let n = plain(name);
    if closed(space).is_some() {
        return guess_unpublished(name).is_some_and(|u| u.id == space) && ["709", "tovideo", "toextendedvideo"].iter().any(|d| n.contains(d));
    }
    if !n.contains("709") {
        return false;
    }
    match space {
        "nlog" => n.contains("nlogbt2020") || n.contains("nlogfull") || n.contains("rec2020nlog"),
        "slog3-sgamut3cine" => n.contains("slog3sgamut3cineto") || n.contains("sgamut3cineslog3to"),
        "dlogm" | "dlog-dgamut" | "dlog2" => n.contains("dji") || n.contains("dlogto") || n.contains("dlogmto") || n.contains("dlog2to"),
        "applelog" | "applelog2" => n.starts_with("applelog"),
        _ => false,
    }
}
/// How many words of a camera's model the name of a LUT has.
fn named_for(file: &str, model: &str) -> usize {
    let w = words(file);
    // what is in every name says nothing
    model_words(model).iter().filter(|m| !matches!(m.as_str(), "blackmagic" | "design" | "camera" | "cinema" | "z" | "cam" | "vivo" | "om") && w.contains(m)).count()
}
/// The LUT of the maker that is in the library for footage of a curve without a formula: named as the maker names it, for this camera before others,
/// for a display of Rec.709 before others, the first by name.
pub fn closed_lut<'a>(lib: &'a Library, space: &str, model: &str) -> Option<&'a LutFile> {
    closed(space)?;
    let to = |f: &LutFile| {
        let n = plain(&f.name);
        (n.contains("extended") || ["2020", "pq", "hlg", "p3", "dci"].iter().any(|x| n.contains(x))) as u8
    };
    lib.files.iter().filter(|f| f.input == space && f.origin >= Origin::Name && !f.one_d).min_by(|a, b| {
        (std::cmp::Reverse(named_for(&a.name, model)), to(a)).cmp(&(std::cmp::Reverse(named_for(&b.name, model)), to(b))).then_with(|| crate::files::natural_cmp(&a.name, &b.name))
    })
}
/// How a recording of a curve without a formula is shown: through this LUT, in the codes of the camera. None: it is none, or there is no LUT for it.
pub fn closed_pipeline(lib: &Library, m: &MediaItem) -> Option<pn_model::ColorPipeline> {
    let f = closed_lut(lib, m.color_space(), m.info.camera())?;
    Some(pn_model::ColorPipeline { mode: pn_model::PipelineMode::Lut, lut: f.path.to_string(), lut_input: "native".into(), look: m.pipeline.look.clone(), look_mix: m.pipeline.look_mix, ..Default::default() })
}
/// One way to see a camera's picture.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suggestion {
    /// Path or "builtin:<id>".
    pub lut: String,
    pub name: String,
    pub origin: Origin,
    pub builtin: bool,
    /// Published for this camera, or named for it.
    pub model: bool,
    /// The published file it is, when its content is known.
    pub known: Option<&'static str>,
}
/// Words of a name in order: "Osmo Pocket 4P" does not contain "Pocket 4".
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect()
}
/// Model without the maker: "NIKON Z f" → z f.
fn model_words(s: &str) -> Vec<String> {
    words(s).into_iter().filter(|w| !matches!(w.as_str(), "nikon" | "corporation" | "sony" | "dji" | "apple" | "osmo")).collect()
}
/// LUTs for a camera space, best first: published for this camera, published for another one, named like the maker's, anybody's; the built-in
/// conversion is always the last. Files with the same known content are offered once.
pub fn suggest(lib: &Library, space: &str, model: &str) -> Vec<Suggestion> {
    let (want, model_name) = (model_words(model), model);
    let named = |n: &str| !want.is_empty() && words(n).windows(want.len()).any(|w| *w == want[..]);
    let mut v: Vec<(u8, usize, u8, Suggestion)> = lib
        .files
        .iter()
        .filter(|f| f.input == space)
        .map(|f| {
            let here = f.known.is_some_and(|k| k.models.iter().any(|m| model_words(m) == want));
            let model = here || f.known.is_none() && named(&f.name);
            let class = match f.origin {
                Origin::Content if model => 0,
                Origin::Content => 1,
                Origin::Name => 2,
                Origin::Unknown => 3,
            };
            // (names of LUTs for curves without a formula say the camera in fewer words)
            let model = model || closed(space).is_some() && named_for(&f.name, model_name) > 0;
            let s = Suggestion { lut: f.path.to_string(), name: f.name.to_string(), origin: f.origin, builtin: false, model, known: f.known.map(|k| k.name) };
            // among equals the one that is named for the camera
            let words = if closed(space).is_some() { named_for(&f.name, model_name) } else { (model || named(&f.name)) as usize };
            (class, 100usize.saturating_sub(words), f.known.map_or(0, |k| k.rank), s)
        })
        .collect();
    v.sort_by(|a, b| (a.0, a.2, a.1).cmp(&(b.0, b.2, b.1)).then_with(|| crate::files::natural_cmp(&a.3.name, &b.3.name)));
    let mut seen = std::collections::HashSet::new();
    let mut v: Vec<Suggestion> = v.into_iter().map(|x| x.3).filter(|s| s.known.is_none_or(|k| seen.insert(k))).collect();
    if let Some(s) = find_space(space).filter(|s| s.space.scene_referred()) {
        v.push(Suggestion { lut: format!("builtin:{}_to_rec709", s.id), name: format!("{} → Rec.709", s.name), origin: Origin::Unknown, builtin: true, model: false, known: None });
    }
    v
}
/// The official LUT of a camera space that is not in the library: what to look for, where it is offered and the folder to put it in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hint {
    pub vendor: &'static str,
    pub example: &'static str,
    pub page: Option<WebPage>,
    pub folder: String,
}
/// The official LUT of a camera space, if it is in the library.
pub fn official_file<'a>(lib: &'a Library, space: &str) -> Option<&'a LutFile> {
    // where the content of the maker's files is known, a name is not enough
    let enough = if KNOWN.iter().any(|k| k.space == space) { Origin::Content } else { Origin::Name };
    lib.files.iter().filter(|f| f.input == space && f.origin >= enough).max_by_key(|f| f.origin)
}
pub fn hint(lib: &Library, space: &str) -> Option<Hint> {
    let x = official(space)?;
    if official_file(lib, space).is_some() {
        return None;
    }
    Some(Hint { vendor: x.vendor, example: x.example, page: x.page, folder: library_folder().join(x.vendor).to_string_lossy().into_owned() })
}
/// Camera and input space of media: what one camera rule applies to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct CameraKey {
    pub model: String,
    pub space: String,
}
impl CameraKey {
    /// The same for the same camera and space, in every project: what automatic bins are addressed by ("bin:camera-1a2b").
    pub fn number(&self) -> u64 {
        hash64(format!("{}\n{}", self.model, self.space).as_bytes(), 0) & ((1 << 40) - 1)
    }
    pub fn of(m: &MediaItem) -> Option<CameraKey> {
        m.info.has_video().then(|| CameraKey { model: m.info.camera().to_string(), space: m.color_space().to_string() })
    }
    /// Space name as people write it: "N-Log" rather than "Nikon N-Log / N-Gamut".
    pub fn space_name(&self) -> String {
        short_space(&self.space)
    }
}
/// "Sony S-Log3 / S-Gamut3.Cine" → "S-Log3", "Rec.709 Gamma 2.4 (BT.1886)" → "Rec.709".
pub fn short_space(id: &str) -> String {
    let Some(d) = input_space(id) else { return id.to_string() };
    if closed(id).is_some() {
        return d.name.to_string();
    }
    let n = d.name.strip_prefix(d.vendor).unwrap_or(d.name).trim();
    // "Apple Log", not "Log"
    let n = if n.starts_with("Log") || n.starts_with("Film") { d.name } else { n };
    let n = n.split(" / ").next().unwrap_or(n);
    let n = n.split(" (").next().unwrap_or(n);
    n.split(" Gamma").next().unwrap_or(n).trim().to_string()
}
/// Where Pounce keeps LUTs.
pub fn library_folder() -> PathBuf {
    support_dir().join("LUTs")
}
/// Folders that are searched: Pounce's own, the project's, those of other applications that exist.
pub fn roots(p: &Project) -> Vec<Root> {
    let mut v = vec![Root { path: library_folder().to_string_lossy().into_owned(), name: "Pounce".into(), kind: 0 }];
    for d in &p.lut_dirs {
        let path = abs_path(d).to_string_lossy().into_owned();
        v.push(Root { name: file_name(&path).into(), path, kind: 1 });
    }
    // a sandbox for tests and agents sees its own folders only
    if sandbox().is_none() {
        let home = home_dir();
        let mut add = |path: PathBuf, name: &str| v.push(Root { path: path.to_string_lossy().into_owned(), name: name.into(), kind: 2 });
        add(home.join("Library/Application Support/ProApps/Camera LUTs"), "Final Cut Pro");
        add("/Library/Application Support/Blackmagic Design/DaVinci Resolve/LUT".into(), "DaVinci Resolve");
        add(home.join("Library/Application Support/Blackmagic Design/DaVinci Resolve/LUT"), "DaVinci Resolve");
        add("/Library/Application Support/Adobe/Common/LUTs".into(), "Adobe");
        add(home.join("Library/Application Support/Adobe/Common/LUTs"), "Adobe");
    }
    v
}
const EXT: [&str; 11] = pn_color::lut_text::FILES;
pub fn scan(roots: &[Root]) -> Library {
    let mut lib = Library::default();
    for r in roots {
        let root = PathBuf::from(&r.path);
        if r.kind != 0 && !root.is_dir() {
            continue;
        }
        let n = lib.roots.len();
        lib.roots.push(r.clone());
        walk(&root, &root, n, &mut lib.files, 0);
    }
    lib.files.sort_by(|a, b| (a.root, &a.folder).cmp(&(b.root, &b.folder)).then_with(|| crate::files::natural_cmp(&a.name, &b.name)));
    lib
}
fn walk(root: &Path, d: &Path, n: usize, out: &mut Vec<LutFile>, depth: u32) {
    if depth > 6 || out.len() > 5000 {
        return;
    }
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk(root, &p, n, out, depth + 1);
        } else if EXT.contains(&file_ext(&name).as_str()) {
            let folder = p.parent().and_then(|x| x.strip_prefix(root).ok()).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(describe(&p, folder, n));
        }
    }
}
/// What a file says about itself; kept while the file stays as it is.
#[derive(Clone)]
struct Facts {
    title: String,
    size: u32,
    one_d: bool,
    known: Option<&'static Known>,
}
fn facts(p: &Path) -> Facts {
    type Seen = std::collections::HashMap<PathBuf, (u64, Option<std::time::SystemTime>, Facts)>;
    static SEEN: parking_lot::Mutex<Option<Seen>> = parking_lot::Mutex::new(None);
    let (bytes, at) = std::fs::metadata(p).map(|m| (m.len(), m.modified().ok())).unwrap_or_default();
    if let Some((b, t, f)) = SEEN.lock().get_or_insert_default().get(p) {
        if *b == bytes && *t == at {
            return f.clone();
        }
    }
    let (title, size, one_d) = head(p);
    let f = Facts { title, size, one_d, known: known(p, bytes) };
    let mut g = SEEN.lock();
    let g = g.get_or_insert_default();
    if g.len() > 20_000 {
        g.clear();
    }
    g.insert(p.to_path_buf(), (bytes, at, f.clone()));
    f
}
fn describe(p: &Path, folder: String, root: usize) -> LutFile {
    let path = p.to_string_lossy().into_owned();
    // (a camera profile says what it is)
    if pn_color::dcp::is(&path) {
        let title = pn_color::dcp::Profile::open(p).map(|p| p.name).unwrap_or_default();
        return LutFile { origin: Origin::Unknown, known: None, name: file_stem(&path).into(), path: path.into(), folder: folder.into(), root, size: 65, one_d: false, title, input: pn_color::dcp::INPUT, vendor: "" };
    }
    let name = file_stem(&path).to_string();
    let Facts { title, size, one_d, known } = facts(p);
    // the folder often names the camera when the file does not; what is known about the content is stronger than any name
    let of = |n: &str| guess_unpublished(n).map(|u| u.id).or_else(|| guess_input(n));
    let guess = || of(&name).or_else(|| of(&title)).or_else(|| of(&folder)).unwrap_or("");
    let input = known.map_or_else(guess, |k| k.space);
    let vendor = known.map(|k| k.vendor).unwrap_or_else(|| input_space(input).map_or("", |s| s.vendor));
    let origin = match known {
        Some(_) => Origin::Content,
        None if is_official(&name, input) => Origin::Name,
        None => Origin::Unknown,
    };
    LutFile { origin, known, path: path.into(), name: name.into(), folder: folder.into(), root, size, one_d, title, input, vendor }
}
/// Title and size from the first lines; the table is not read.
fn head(p: &Path) -> (String, u32, bool) {
    let text = String::from_utf8_lossy(&pn_base::bounded::head(p, 4096).unwrap_or_default()).into_owned();
    let ext = file_ext(&p.to_string_lossy());
    let (mut title, mut size, mut one) = (String::new(), 0, false);
    for l in text.lines().take(60) {
        let l = l.trim();
        let mut w = l.split_whitespace();
        match w.next().map(str::to_ascii_uppercase).as_deref() {
            Some("TITLE") => title = l[5..].trim().trim_matches('"').to_string(),
            Some("LUT_3D_SIZE") => (size, one) = (w.next().and_then(|x| x.parse().ok()).unwrap_or(0), false),
            Some("LUT_1D_SIZE") if size == 0 => (size, one) = (w.next().and_then(|x| x.parse().ok()).unwrap_or(0), true),
            _ => {}
        }
    }
    if size == 0 && ext == "3dl" {
        // the first row of numbers is the input axis
        let row = text.lines().find(|l| l.split_whitespace().filter(|w| w.parse::<f32>().is_ok()).count() > 3);
        size = row.map_or(0, |l| l.split_whitespace().count() as u32);
    }
    if size == 0 && ext == "spi3d" {
        size = text.lines().nth(2).and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap_or(0);
    }
    // the others do not say it in one way at their beginning: they are read
    if size == 0 && matches!(ext.as_str(), "dat" | "mga" | "m3d" | "vlt" | "clf" | "ctf")
        && let Ok(l) = pn_color::Lut::load(p)
    {
        let (size, one) = if l.is_3d() { (l.n as u32, false) } else { (l.shaper.len() as u32, true) };
        return (l.title, size, one);
    }
    (title, size, one || ext == "spi1d")
}
pub struct Looks {
    lib: Lazy<Vec<Root>, Library>,
    loaded: Lazy<String, bool>,
    wake: Wake,
}
impl Default for Looks {
    fn default() -> Looks {
        let wake = Wake::default();
        Looks {
            lib: Lazy::new("looks", 1, Some(Duration::from_secs(4)), wake.clone(), |r: &Vec<Root>| scan(r)).cap(4),
            loaded: Lazy::new("lut", 2, Some(Duration::from_secs(10)), wake.clone(), |id: &String| pn_render::luts::LutStore::global().texture(id).is_ok()),
            wake,
        }
    }
}
impl Looks {
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.wake.set(f)
    }
    /// What is in the LUT folders; None while it is read for the first time.
    pub fn library(&self, p: &Project) -> Option<Arc<Library>> {
        self.lib.get(&roots(p))
    }
    /// What is known already, without asking for anything.
    pub fn library_seen(&self, p: &Project) -> Option<Arc<Library>> {
        self.lib.peek(&roots(p))
    }
    /// Reads the folders here (commands).
    pub fn library_now(&self, p: &Project) -> Arc<Library> {
        self.lib.now(&roots(p))
    }
    pub fn refresh(&self, p: &Project) {
        self.lib.expire(&roots(p))
    }
    /// Reads a LUT in the background; Some(true) when it can be used without waiting for the disk.
    pub fn ready(&self, id: &str) -> Option<bool> {
        self.loaded.get(&id.to_string()).map(|b| *b)
    }
}
/// Built-in conversions from every camera space.
pub fn conversions() -> impl Iterator<Item = (&'static pn_color::SpaceDef, String)> {
    SPACES.iter().filter(|s| s.cat == Category::Camera && s.space.scene_referred()).map(|s| (s, format!("builtin:{}_to_rec709", s.id)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> LutFile {
        describe(Path::new(&format!("/no/{name}.cube")), String::new(), 0)
    }
    /// Everything that can be opened in the browser is in one list, with its host.
    #[test]
    fn the_pages_are_few_and_named() {
        let v = hosts();
        assert_eq!(v.iter().map(|h| h.vendor).collect::<Vec<_>>(), ["Apple", "Bilibili", "DJI", "Dropbox Replay", "Frame.io", "Nikon", "Sony", "TikTok", "Vimeo", "YouTube"]);
        for (x, page) in OFFICIAL.iter().filter_map(|x| x.page.map(|p| (x, p))) {
            assert!(page.url().starts_with(&format!("https://{}/", page.host())), "{}", page.url());
            assert_eq!(v.iter().filter(|h| h.host == page.host() && h.vendor == x.vendor && h.pages.contains(&page)).count(), 1, "{}", page.url());
        }
        assert_eq!(serde_json::to_value(v[0].pages[0]).unwrap(), v[0].pages[0].url(), "agents read it as before");
    }
    #[test]
    fn names_of_makers_are_recognised_as_names() {
        for (n, space, named) in [
            ("DJI Mini 4 Pro D-Log M to Rec.709 V1_", "dlogm", true),
            ("DJI OSMO Pocket 4 D-Log to Rec.709 V2.0", "dlog-dgamut", true),
            ("N-Log_BT2020_to_REC709_BT1886_size_33", "nlog", true),
            ("Z_f_N-Log-Full_to_REC709-Full_33_V01-00", "nlog", true),
            ("SLog3SGamut3.CineToLC-709", "slog3-sgamut3cine", true),
            ("1_SGamut3CineSLog3_To_s709", "slog3-sgamut3cine", true),
            ("AppleLogToRec709-v1.0", "applelog", true),
            ("My S-Log3 film emulation", "slog3-sgamut3cine", false),
            ("Teal Orange", "", false),
        ] {
            let f = file(n);
            // a name alone never makes a file official
            assert_eq!((f.input, f.origin, f.official()), (space, if named { Origin::Name } else { Origin::Unknown }, false), "{n}");
        }
    }
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pounce-looks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn content_makes_a_file_official() {
        let d = dir("known");
        let (real, fake, other) = (d.join("renamed by somebody.cube"), d.join("DJI Mini 4 Pro D-Log M to Rec.709 V1_.cube"), d.join("DJI Air 3 D-Log M to Rec.709 V1_.cube"));
        std::fs::write(&real, "LUT_3D_SIZE 2\n").unwrap();
        // the maker's name on somebody else's content, of the same size
        std::fs::write(&fake, "LUT_3D_SIZE 3\n").unwrap();
        std::fs::write(&other, "LUT_3D_SIZE 17\n").unwrap();
        let f = LutFile::read(&real);
        assert_eq!((f.origin, f.input, f.vendor, f.official()), (Origin::Content, "dlogm", "DJI", true));
        let i = LutFile::read(&fake);
        assert_eq!((i.origin, i.input, i.official()), (Origin::Name, "dlogm", false));
        let mut lib = Library { roots: vec![], files: vec![i, LutFile::read(&other)] };
        // DJI's files are known: one that only has the name does not count as the official one
        assert_eq!(hint(&lib, "dlogm").unwrap().vendor, "DJI");
        lib.files.push(f);
        assert!(hint(&lib, "dlogm").is_none());
        let v = suggest(&lib, "dlogm", "Mini 4 Pro");
        assert_eq!(v.iter().map(|s| (s.name.as_str(), s.origin)).collect::<Vec<_>>()[..3], [
            ("renamed by somebody", Origin::Content),
            ("DJI Mini 4 Pro D-Log M to Rec.709 V1_", Origin::Name),
            ("DJI Air 3 D-Log M to Rec.709 V1_", Origin::Name)
        ]);
        assert_eq!((v[0].known, v[0].model, v[1].known), (Some("DJI test LUT"), true, None));
        // a copy with the same content is offered once
        std::fs::write(d.join("copy.cube"), "LUT_3D_SIZE 2\n").unwrap();
        lib.files.push(LutFile::read(&d.join("copy.cube")));
        assert_eq!(suggest(&lib, "dlogm", "Mini 4 Pro").len(), v.len());
        // changed under the same name: what was known about it is forgotten
        std::fs::write(&real, "LUT_3D_SIZE 65\n").unwrap();
        assert_eq!(LutFile::read(&real).origin, Origin::Unknown);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn table_of_known_files_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for k in KNOWN {
            assert!(k.sha256.len() == 64 && k.sha256.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{}", k.name);
            assert!(seen.insert(k.sha256) && k.bytes > 100_000 && !k.models.is_empty(), "{}", k.name);
            assert!(k.space.is_empty() || find_space(k.space).is_some_and(|s| s.cat == Category::Camera && s.vendor == k.vendor), "{}", k.name);
        }
        // cameras that come first have a LUT whose content is known
        for m in ["Mini 4 Pro", "Osmo Pocket 4"] {
            assert!(KNOWN.iter().any(|k| k.rank == 0 && k.models.contains(&m)), "{m}");
        }
    }
    #[test]
    fn best_lut_first_and_hint_when_missing() {
        let mut lib = Library::default();
        assert_eq!(hint(&lib, "dlogm").unwrap().vendor, "DJI");
        assert!(hint(&lib, "rec709").is_none());
        let v = suggest(&lib, "dlogm", "Mini 4 Pro");
        assert_eq!((v.len(), v[0].builtin), (1, true));
        lib.files = vec![file("film D-Log M look"), file("DJI Air 3 D-Log M to Rec.709"), file("DJI Mini 4 Pro D-Log M to Rec.709 V1_"), file("N-Log_BT2020_to_REC709")];
        let v = suggest(&lib, "dlogm", "Mini 4 Pro");
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>()[..2], ["DJI Mini 4 Pro D-Log M to Rec.709 V1_", "DJI Air 3 D-Log M to Rec.709"]);
        assert!(v[0].origin == Origin::Name && v[0].model && v.last().unwrap().builtin);
        // Nikon's files are not known by content: the name has to do, and is called a name
        assert!(hint(&lib, "nlog").is_none());
        // "Pocket 4" is not "Pocket 4P"
        lib.files = vec![file("DJI OSMO Pocket 4P D-Log to Rec.709 V2.0 size33"), file("DJI OSMO Pocket 4 D-Log to Rec.709 V2.0")];
        let v = suggest(&lib, "dlog-dgamut", "Osmo Pocket 4");
        assert_eq!((v[0].name.as_str(), v[0].model, v[1].model), ("DJI OSMO Pocket 4 D-Log to Rec.709 V2.0", true, false));
    }
    #[test]
    fn short_names() {
        assert_eq!(short_space("nlog"), "N-Log");
        assert_eq!(short_space("slog3-sgamut3cine"), "S-Log3");
        assert_eq!(short_space("dlogm"), "D-Log M");
        assert_eq!(short_space("rec709"), "Rec.709");
        assert_eq!(short_space("applelog"), "Apple Log");
    }
    #[test]
    fn scanning() {
        let d = std::env::temp_dir().join(format!("pounce-looks-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Nikon")).unwrap();
        std::fs::write(d.join("Nikon/N-Log_BT2020_to_REC709_BT1886.cube"), "TITLE \"x\"\nLUT_3D_SIZE 33\n").unwrap();
        std::fs::write(d.join("Film.cube"), "LUT_1D_SIZE 4096\n").unwrap();
        let lib = scan(&[Root { path: d.to_string_lossy().into_owned(), name: "t".into(), kind: 0 }]);
        assert_eq!(lib.files.len(), 2);
        let n = lib.files.iter().find(|f| f.input == "nlog").unwrap();
        assert_eq!((n.size, n.one_d, &*n.folder, n.vendor, n.origin), (33, false, "Nikon", "Nikon", Origin::Name));
        let f = lib.files.iter().find(|f| &*f.name == "Film").unwrap();
        assert_eq!((f.size, f.one_d, f.camera()), (4096, true, false));
    }
}
