//! What people say of a photo beside its picture: title, artist and copyright as fields of the item, and all of it as other programs have them: in sidecars (XMP),
//! and in the file of the photo itself, where cameras and programs write it too.
use super::*;
use rayon::prelude::*;
use pn_interchange::xmp::{self, Xmp};
use pn_model::LabelColor as L;
use std::path::Path;

/// Fields of an item that go into the files that are made of it (IPTC: object name, by-line, copyright notice).
pub(super) const FIELDS: [&str; 3] = ["title", "artist", "copyright"];
/// The colours that programs for photographs share, by the names that they write in English and Chinese.
const COLOURS: [(L, &str, &str); 5] = [(L::Orange, "Red", "红色"), (L::Yellow, "Yellow", "黄色"), (L::Green, "Green", "绿色"), (L::Blue, "Blue", "蓝色"), (L::Purple, "Purple", "紫色")];

fn own(l: L) -> String {
    serde_json::to_value(l).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}
/// A colour as it is written for others; a colour that only Pounce has by its own name.
fn written(l: L) -> Option<String> {
    (l != L::None).then(|| COLOURS.iter().find(|c| c.0 == l).map_or_else(|| own(l), |c| c.1.into()))
}
pub(super) fn label(v: &str) -> Option<L> {
    COLOURS.iter().find(|c| c.1.eq_ignore_ascii_case(v) || c.2 == v).map(|c| c.0).or_else(|| serde_json::from_value(json!(v.to_lowercase())).ok())
}
/// The sidecar of a photo: DSC_1.xmp of DSC_1.NEF, as Adobe's programs name it, else DSC_1.NEF.xmp.
pub(super) fn beside(photo: &Path) -> Option<PathBuf> {
    let longer = PathBuf::from(format!("{}.xmp", photo.display()));
    [photo.with_extension("xmp"), photo.with_extension("XMP"), longer].into_iter().find(|f| f.is_file())
}
fn read(f: &Path) -> Result<Xmp> {
    let d = pn_base::bounded::read(f, 64 << 20).with_context(|| format!("cannot read {}", f.display()))?;
    xmp::read(&d).with_context(|| format!("{}", f.display()))
}
/// What a sidecar says comes in; what it does not say stays.
pub(super) fn take(m: &mut MediaItem, x: &Xmp) -> Vec<&'static str> {
    let mut v = vec![];
    if let Some(r) = x.rating.filter(|r| *r != m.rating) {
        m.rating = r;
        v.push("rating")
    }
    if let Some(l) = x.label.as_deref().and_then(label).filter(|l| *l != m.label) {
        m.label = l;
        v.push("label")
    }
    for k in x.keywords.iter().flatten().filter(|k| !k.is_empty()) {
        if !m.keywords.contains(k) {
            m.keywords.push(k.clone());
            if !v.contains(&"keywords") {
                v.push("keywords")
            }
        }
    }
    if let Some(t) = x.caption.as_ref().filter(|t| **t != m.notes) {
        m.notes = t.clone();
        v.push("notes")
    }
    if let Some(at) = x.place.filter(|a| m.located().is_none_or(|b| (a[0] - b[0]).abs() > 5e-5 || (a[1] - b[1]).abs() > 5e-5)) {
        super::place::set(m, Some(at));
        v.push("place")
    }
    for (k, t) in FIELDS.iter().zip([&x.title, &x.artist, &x.copyright]) {
        if let Some(t) = t.as_ref().filter(|t| t.as_str() != m.field(k)) {
            super::super::objects::set_field(m, k, t);
            v.push(k)
        }
    }
    v
}
/// Text that a camera writes where a person would write theirs.
fn filled_in(t: &str) -> bool {
    let camera = ["CAMERA", "SONY DSC", "PICTURE", "DCIM"];
    t.eq_ignore_ascii_case("default") || !t.contains(char::is_lowercase) && camera.iter().any(|c| t.contains(c)) || t.starts_with("Exif_JPEG")
}
/// Where the file of a photo says it was taken.
pub(super) fn file_place(photo: &Path) -> Option<[f64; 2]> {
    within(photo)?.place
}
/// What stands in the file of a photo itself: stars that its camera gave, and what was written into it since.
fn within(photo: &Path) -> Option<Xmp> {
    let mut x = xmp::read(&pn_media::xmp(photo).ok()?).ok()?;
    x.rating = x.rating.filter(|r| *r != 0);
    x.caption = x.caption.filter(|t| !filled_in(t));
    x.keywords = x.keywords.filter(|k| !k.is_empty());
    (x != Xmp::default()).then_some(x)
}
/// The same, where nobody has said anything else here.
fn fill(m: &mut MediaItem, x: &Xmp) -> Vec<&'static str> {
    let free = |k: &str| m.field(k).is_empty();
    let x = Xmp {
        rating: x.rating.filter(|_| m.rating == 0),
        label: x.label.clone().filter(|_| m.label == L::None),
        keywords: x.keywords.clone().filter(|_| m.keywords.is_empty()),
        caption: x.caption.clone().filter(|_| m.notes.is_empty()),
        title: x.title.clone().filter(|_| free("title")),
        artist: x.artist.clone().filter(|_| free("artist")),
        copyright: x.copyright.clone().filter(|_| free("copyright")),
        place: x.place.filter(|_| m.located().is_none()),
    };
    take(m, &x)
}
/// Photos that come into an album and of which nobody has said anything yet bring what they say themselves, and what their sidecars say. Where a photo was
/// taken, as its file says it, is the file's whatever was said of it (an import reads it; an item of an older version has it only in the file).
pub(super) fn came(p: &mut Project, new: &[Id]) -> Result<()> {
    let free = |m: &MediaItem| m.rating == 0 && m.keywords.is_empty() && m.label == L::None && m.notes.is_empty();
    let placed = |m: &MediaItem| m.info.meta.contains_key("gps");
    let all: Vec<(Id, PathBuf, bool)> = new.iter().filter_map(|i| p.media.get(i)).filter(|m| (free(m) || !placed(m)) && !m.offline).map(|m| (m.id, PathBuf::from(&m.path), free(m))).collect();
    // (a damaged one is told where somebody asks for it)
    let told: Vec<(Id, bool, Option<Xmp>, Option<Xmp>)> = all.into_par_iter().map(|(id, f, free)| (id, free, within(&f), beside(&f).filter(|_| free).and_then(|f| read(&f).ok()))).collect();
    for (id, free, own, side) in told.iter().filter(|t| t.2.is_some() || t.3.is_some()) {
        let m = p.media_mut(*id)?;
        if let Some(at) = own.as_ref().and_then(|x| x.place).filter(|_| !placed(&*m)) {
            m.info.meta.insert("gps".into(), pn_model::place_text(at));
            // (what an older version kept of it as told is the file's)
            if super::place::told(m).is_some_and(|t| (t[0] - at[0]).abs() <= super::place::SAME && (t[1] - at[1]).abs() <= super::place::SAME) {
                m.fields.remove("gps");
            }
        }
        if *free {
            // a sidecar is what was said last
            own.iter().for_each(|x| drop(fill(m, x)));
            side.iter().for_each(|x| drop(take(m, x)))
        }
    }
    Ok(())
}
pub(super) fn sidecar_read(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let ids = media(&p0, a)?;
    let mut found = vec![];
    let mut none = vec![];
    for id in &ids {
        let m = p0.media.get(id).with_context(|| format!("media:{id}"))?;
        // (where none lies beside it, what stands in the photo itself)
        match beside(Path::new(&m.path)) {
            Some(f) => found.push((*id, read(&f)?, f, true)),
            None => match within(Path::new(&m.path)) {
                Some(x) => found.push((*id, x, PathBuf::from(&m.path), false)),
                None => none.push(mid(*id)),
            },
        }
    }
    ensure!(!found.is_empty(), "no sidecar lies beside {}", if ids.len() == 1 { "this photo" } else { "these photos" });
    let (rows, info) = app.mutate(a, "Read sidecars", |p| {
        let one = |(id, x, f, side): &(Id, Xmp, PathBuf, bool)| -> Result<Value> {
            let m = p.media_mut(*id)?;
            let changed = if *side { take(m, x) } else { fill(m, x) };
            Ok(json!({"media": mid(*id), "path": f, "changed": changed}))
        };
        found.iter().map(one).collect::<Result<Vec<_>>>()
    })?;
    let mut o = json!({"photos": rows});
    if !none.is_empty() {
        o["without"] = json!(none)
    }
    Ok(with(info, o).into())
}
/// What Pounce knows of photos, beside their files. A sidecar of another program is never replaced: what else it says would be lost.
pub(super) fn sidecar_write(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let folder = a.str("folder").map(abs_path);
    let mut files: Vec<(Id, PathBuf, Vec<u8>)> = vec![];
    // (a file has one sidecar: what is said of its first photo, not of second copies)
    let mut first: std::collections::HashMap<&str, Id> = Default::default();
    p.media.values().filter(|m| m.info.is_still()).for_each(|m| drop(first.entry(&m.path).or_insert(m.id)));
    let (ids, copies): (Vec<Id>, Vec<Id>) = media(&p, a)?.into_iter().partition(|i| p.media.get(i).is_none_or(|m| first.get(m.path.as_str()) == Some(i)));
    ensure!(!ids.is_empty(), "these are second copies: the sidecar of a file says what is said of its first photo");
    for id in ids {
        let m = p.media.get(&id).with_context(|| format!("media:{id}"))?;
        let says = |k: &str| Some(m.field(k).to_string()).filter(|t| !t.is_empty());
        let x = Xmp { rating: Some(m.rating), label: written(m.label), keywords: Some(m.keywords.clone()), title: says("title"), caption: Some(m.notes.clone()).filter(|t| !t.is_empty()), artist: says("artist"), copyright: says("copyright"), place: super::place::told(m) };
        let name = Path::new(&m.path).with_extension("xmp");
        let f = match &folder {
            Some(d) => d.join(name.file_name().with_context(|| format!("'{}' has no name", m.name))?),
            None => name,
        };
        // a RAW file and the JPEG beside it have one sidecar
        match files.iter().find(|o| o.1 == f) {
            Some(o) if o.2 != xmp::write(&x) => bail!("{} would be the sidecar of two photos that say something else ({} and {}): give one of them, or a folder", f.display(), mid(o.0), mid(id)),
            Some(_) => {}
            None => files.push((id, f, xmp::write(&x))),
        }
    }
    for (_, f, _) in &files {
        ensure!(!f.is_file() || ours(f), "{} was written by another program, and what else it says would be lost: it is not replaced; folder writes it elsewhere", f.display());
    }
    for (id, f, _) in files.iter().filter(|_| folder.is_some()) {
        ensure!(!names::of_another_item(&p, *id, f), "{} is the sidecar of another photo of this name, and is not replaced; choose another folder", f.display())
    }
    // (one of Pounce's own is replaced: it says what is so now)
    let mut v = a.raw().clone();
    v["overwrite"] = json!(true);
    let a = Args::new(v)?;
    for f in &files {
        crate::files::may_put(app, &a, &f.1)?
    }
    if let Some(d) = &folder {
        pn_base::ground::folder(d)?
    }
    for (id, f, d) in &files {
        crate::files::put(app, &a, f, d)?;
        if folder.is_some() {
            names::note_item(&p, *id, f);
            crate::files::remember(app, f)
        }
    }
    let mut o = json!({"photos": files.iter().map(|(id, f, _)| json!({"media": mid(*id), "path": f})).collect::<Vec<_>>()});
    if !copies.is_empty() {
        o["second_copies_without"] = json!(copies.iter().map(|i| mid(*i)).collect::<Vec<_>>())
    }
    Ok(o.into())
}
fn ours(f: &Path) -> bool {
    pn_base::bounded::head(f, 4096).is_ok_and(|b| String::from_utf8_lossy(&b).contains(&format!("x:xmptk=\"{}\"", xmp::WRITER)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_go_out_and_come_back() {
        for l in [L::Orange, L::Yellow, L::Green, L::Blue, L::Purple, L::Teal, L::Pink] {
            assert_eq!(written(l).as_deref().and_then(label), Some(l))
        }
        assert_eq!((label("红色"), label("Select"), written(L::None)), (Some(L::Orange), None, None));
    }
}
