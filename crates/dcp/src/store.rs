//! Documents of the packages that stores take films in, of those whose formats anybody can read:
//! the film package (an `.itmsp` folder with a metadata.xml of the schema film5.3: "Apple Transactional Film Specification" 5.3.23, help.apple.com/itc/filmspec, the
//! profile "Film Asset-Only New Delivery", its sound and pictures as the "Apple Video and Audio Asset Guide" has them), and the package of the Media Manifest
//! Core ("Media Manifest Core Metadata" TR-META-MMC 2.0a and the schema manifest 1.5 of MovieLabs, movielabs.com/md/mmc; fields and identifiers as "MMC
//! asset manifest" of videocentral.amazon.com asks for them). What a person has from a store (provider, title id) comes from them.
use crate::xml::Writer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The film with its sound.
    Movie,
    Subtitles,
}
/// A file of a package.
#[derive(Clone, Debug)]
pub struct File {
    pub role: Role,
    pub name: String,
    pub size: u64,
    /// Lower-case hex.
    pub md5: String,
    /// RFC 5646.
    pub language: String,
}
/// What the documents say beside their files.
#[derive(Clone, Debug, Default)]
pub struct Film {
    /// The short name of the one who delivers, as the store gave it.
    pub provider: String,
    /// The film's number at the store, or its EIDR.
    pub title_id: String,
    /// The picture has no burnt-in text (but titles and credits).
    pub textless: bool,
    pub rate: (u32, u32),
}
impl Film {
    /// What a person has to say first, in words.
    pub fn problem(&self, film5: bool) -> Option<String> {
        let sound = |s: &str| !s.trim().is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
        match () {
            _ if !sound(&self.provider) => Some("a store package names who delivers it: give store_provider, the short name that the store gave you".into()),
            _ if !sound(&self.title_id) => Some("a store package names its film: give store_title, the number that it has at the store (or its EIDR)".into()),
            _ if film5 && self.title_id.contains('/') => Some("the folder of a film package is called like its film's number: choose one without /".into()),
            // ("Native frame rate of original source": the Asset Guide, Film HD and 4K source profiles)
            _ if film5 && ![(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1)].contains(&self.rate) => {
                Some(format!("a film package plays 23.976, 24, 25, 29.97 or 30 frames a second, not {:.3}", self.rate.0 as f64 / self.rate.1.max(1) as f64))
            }
            _ => None,
        }
    }
}
/// metadata.xml of a film package: the files of a film whose description the store has already.
pub fn film5(f: &Film, files: &[File]) -> String {
    let mut w = Writer::default();
    w.open("package", &[("xmlns", "http://apple.com/itunes/importer"), ("version", "film5.3")]);
    w.leaf("provider", &f.provider);
    w.open("assets", &[("media_type", "video"), ("vendor_id", &f.title_id)]);
    w.open("asset", &[("type", "full")]);
    for x in files {
        let role = match x.role {
            Role::Movie => "source",
            Role::Subtitles => "subtitles",
        };
        w.open("data_file", &[("role", role)]);
        w.leaf_with("locale", &[("name", &x.language)], "");
        w.leaf("file_name", &x.name);
        w.leaf("size", &x.size.to_string());
        w.leaf_with("checksum", &[("type", "md5")], &x.md5);
        if x.role == Role::Movie {
            // (the whole picture: what is matted has other values)
            for side in ["crop.top", "crop.bottom", "crop.left", "crop.right"] {
                w.leaf_with("attribute", &[("name", side)], "0");
            }
            w.leaf_with("attribute", &[("name", "image.textless_master")], if f.textless { "true" } else { "false" });
        }
        w.close();
    }
    w.finish()
}
/// Identifiers of MMC ("Identifiers in MMC" of the same document): of an EIDR its suffix, then the one who delivers; else theirs, then the film's number.
fn id(f: &Film, kind: &str, more: &str) -> String {
    let more = if more.is_empty() { String::new() } else { format!(":{more}") };
    match f.title_id.strip_prefix("10.5240/") {
        Some(eidr) => format!("md:{kind}:eidr-x:{eidr}:{}{more}", f.provider),
        None => format!("md:{kind}:org:{}:{}{more}", f.provider, f.title_id),
    }
}
/// The manifest of a package of the Media Manifest Core: one film as it plays.
pub fn manifest(f: &Film, files: &[File]) -> String {
    const M: &str = "http://www.movielabs.com/schema/manifest/v1.5/manifest";
    let mut w = Writer::default();
    w.open("manifest:MediaManifest", &[("xmlns:manifest", M), ("xmlns:md", "http://www.movielabs.com/schema/md/v2.4/md"), ("ManifestID", &id(f, "manifestid", "")), ("updateNum", "1")]);
    w.open("manifest:Compatibility", &[]);
    w.leaf("manifest:SpecVersion", "1.5");
    w.leaf("manifest:Profile", "MMC-1");
    w.close();
    let place = |w: &mut Writer, x: &File| {
        w.open("manifest:ContainerReference", &[]);
        w.leaf("manifest:ContainerLocation", &x.name);
        w.leaf("manifest:Length", &x.size.to_string());
        w.leaf_with("manifest:Hash", &[("method", "MD5")], &x.md5);
        w.close();
    };
    let of = |r: Role| files.iter().filter(move |x| x.role == r);
    let (video, audio) = (id(f, "vidtrackid", "feature.video"), |x: &File| id(f, "audtrackid", &format!("feature.audio.{}", x.language)));
    let text = |x: &File| id(f, "subtrackid", &format!("feature.subtitle.{}", x.language));
    w.open("manifest:Inventory", &[]);
    // (the sound inside of the film is a track of the film's file)
    for x in of(Role::Movie) {
        w.open("manifest:Audio", &[("AudioTrackID", &audio(x))]);
        w.leaf("md:Type", "primary");
        w.leaf("md:Language", &x.language);
        place(&mut w, x);
        w.close();
    }
    for x in of(Role::Movie) {
        w.open("manifest:Video", &[("VideoTrackID", &video)]);
        w.leaf("md:Type", "primary");
        w.leaf("md:Picture", "");
        place(&mut w, x);
        w.close();
    }
    for x in of(Role::Subtitles) {
        w.open("manifest:Subtitle", &[("SubtitleTrackID", &text(x))]);
        w.leaf("md:Type", "normal");
        w.leaf("md:Language", &x.language);
        w.open("md:Encoding", &[]);
        let whole = ((f.rate.0 as f64 / f.rate.1.max(1) as f64).round() as u32).to_string();
        let mut a = vec![("timecode", "NonDrop")];
        if f.rate.1 == 1001 {
            a.push(("multiplier", "1000/1001"));
        }
        w.leaf_with("md:FrameRate", &a, &whole);
        w.close();
        place(&mut w, x);
        w.close();
    }
    w.close();
    let (presentation, experience, content) = (id(f, "presentationid", "feature.presentation"), id(f, "experienceid", "experience"), id(f, "cid", ""));
    w.open("manifest:Presentations", &[]);
    w.open("manifest:Presentation", &[("PresentationID", &presentation)]);
    w.open("manifest:TrackMetadata", &[]);
    w.leaf("manifest:TrackSelectionNumber", "0");
    w.open("manifest:VideoTrackReference", &[]);
    w.leaf("manifest:VideoTrackID", &video);
    w.close();
    for x in of(Role::Movie) {
        w.open("manifest:AudioTrackReference", &[]);
        w.leaf("manifest:AudioTrackID", &audio(x));
        w.close();
    }
    for x in of(Role::Subtitles) {
        w.open("manifest:SubtitleTrackReference", &[]);
        w.leaf("manifest:SubtitleTrackID", &text(x));
        w.close();
    }
    w.close();
    w.close();
    w.close();
    w.open("manifest:Experiences", &[]);
    w.open("manifest:Experience", &[("ExperienceID", &experience), ("version", "1.0")]);
    w.leaf("manifest:ContentID", &content);
    w.open("manifest:Audiovisual", &[("ContentID", &content)]);
    w.leaf("manifest:Type", "Main");
    w.leaf("manifest:SubType", "Feature");
    w.leaf("manifest:PresentationID", &presentation);
    w.close();
    w.close();
    w.close();
    w.open("manifest:ALIDExperienceMaps", &[]);
    w.open("manifest:ALIDExperienceMap", &[]);
    w.leaf("manifest:ALID", &id(f, "alid", ""));
    w.leaf("manifest:ExperienceID", &experience);
    w.finish()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn files() -> Vec<File> {
        let f = |role, name: &str, size| File { role, name: name.into(), size, md5: "2a793a8b46037fe8aa29dd739b49911a".into(), language: "en-US".into() };
        vec![f(Role::Movie, "09736156444-source.mov", 2_595_225_600), f(Role::Subtitles, "09736156444-en-US.itt", 100_259)]
    }
    fn film() -> Film {
        Film { provider: "Example".into(), title_id: "09736156444".into(), textless: true, rate: (24000, 1001) }
    }
    /// The document is that of the specification's "Film Asset-Only New Delivery Example", of these files: element for element.
    #[test]
    fn metadata_is_that_of_the_example() {
        let e = crate::xml::parse(&film5(&film(), &files())).unwrap();
        assert_eq!((e.name.as_str(), e.attr("xmlns"), e.attr("version")), ("package", Some("http://apple.com/itunes/importer"), Some("film5.3")));
        assert_eq!(e.text_of("provider"), "Example");
        let a = e.child("assets").unwrap();
        assert_eq!((a.attr("media_type"), a.attr("vendor_id")), (Some("video"), Some("09736156444")));
        let full = a.child("asset").unwrap();
        let f: Vec<_> = full.all("data_file").collect();
        assert_eq!((full.attr("type"), f[0].attr("role"), f[1].attr("role")), (Some("full"), Some("source"), Some("subtitles")));
        assert_eq!(f[0].children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["locale", "file_name", "size", "checksum", "attribute", "attribute", "attribute", "attribute", "attribute"]);
        assert_eq!((f[0].text_of("file_name"), f[0].text_of("size"), f[0].text_of("checksum")), ("09736156444-source.mov".into(), "2595225600".into(), "2a793a8b46037fe8aa29dd739b49911a".into()));
        assert_eq!(f[0].all("attribute").map(|x| (x.attr("name").unwrap(), x.text.trim())).collect::<Vec<_>>(), [("crop.top", "0"), ("crop.bottom", "0"), ("crop.left", "0"), ("crop.right", "0"), ("image.textless_master", "true")]);
        assert_eq!(f[1].child("locale").unwrap().attr("name"), Some("en-US"));
    }
    /// Identifiers as the document says them: of one's own number and of an EIDR; every track that plays is in the inventory.
    #[test]
    fn a_manifest_names_what_it_plays() {
        let x = manifest(&film(), &files());
        for want in ["md:vidtrackid:org:Example:09736156444:feature.video", "md:alid:org:Example:09736156444<", "<manifest:Hash method=\"MD5\">2a793a8b"] {
            assert!(x.contains(want), "{want}: {x}");
        }
        let x = manifest(&Film { title_id: "10.5240/8011-8DCB-38E0-BF71-83D2-U".into(), ..film() }, &files());
        assert!(x.contains("md:audtrackid:eidr-x:8011-8DCB-38E0-BF71-83D2-U:Example:feature.audio.en-US"), "{x}");
        let e = crate::xml::parse(&x).unwrap();
        let mut all = vec![];
        e.walk(&mut all);
        for (track, inventory) in [("VideoTrackID", "Video"), ("AudioTrackID", "Audio"), ("SubtitleTrackID", "Subtitle")] {
            let played: Vec<_> = all.iter().filter(|e| e.name == track).map(|e| e.text.trim()).collect();
            assert_eq!(played.len(), 1, "{track}");
            assert!(all.iter().any(|e| e.name == inventory && e.attr(track) == Some(played[0])), "{track}");
        }
    }
    /// What only a person knows is asked for.
    #[test]
    fn what_a_store_gave_is_asked_for() {
        let said = |f: Film, film5: bool| f.problem(film5).unwrap_or_default();
        assert_eq!(said(film(), true), "");
        assert!(said(Film { provider: String::new(), ..film() }, true).contains("store_provider"));
        assert!(said(Film { title_id: "a b".into(), ..film() }, false).contains("store_title"));
        assert!(said(Film { title_id: "10.5240/X".into(), ..film() }, true).contains("without /"));
        assert!(said(Film { rate: (50, 1), ..film() }, true).contains("not 50.000") && said(Film { rate: (50, 1), ..film() }, false).is_empty());
    }
}
