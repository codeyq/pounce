//! Photos that were worked on in Lightroom: what stands in sidecars, catalogues and presets comes in. Every file is made here; no real catalogue was ever opened.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn call(d: &Desk, v: Value) -> Value {
    d.f.call("photo", v)
}
fn state(d: &Desk) -> String {
    serde_json::to_string(&*d.f.app.project()).unwrap()
}
/// A sidecar with settings as attributes, and others as elements.
fn sidecar(settings: &str, inside: &str) -> String {
    format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:ProcessVersion="15.4" {settings}>{inside}</rdf:Description></rdf:RDF></x:xmpmeta>"#)
}
/// A picture of these colours (sRGB codes), as its file stores it; `lies`: EXIF orientation.
fn picture(d: &Desk, name: &str, (w, h): (u32, u32), lies: u8, px: impl Fn(f32, f32) -> [f32; 3]) -> PathBuf {
    let px = (0..w * h).map(|i| px(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
    let j = pn_media::encode_image(&Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
    let x = [b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".as_slice(), &[lies], &[0; 6]].concat();
    let p = d.dir.join(name);
    std::fs::write(&p, [&j[..2], &[0xff, 0xe1], &((x.len() + 2) as u16).to_be_bytes(), &x, &j[2..]].concat()).unwrap();
    p
}
/// The photo in an album of its own: its clip.
fn album(d: &Desk, p: &Path, name: &str) -> String {
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(d, json!({"op": "album", "name": name, "ids": [m]}))["added"][0]["clip"].as_str().unwrap().to_string()
}
/// What a photo looks like, as it is exported.
fn seen(d: &Desk, clip: &str) -> Image {
    let o = call(d, json!({"op": "export", "ids": [clip], "folder": d.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
    pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
}
/// The mean of a spot of it.
fn at(i: &Image, x: f32, y: f32) -> [f32; 3] {
    let (cx, cy) = ((x * i.w as f32) as i32, (y * i.h as f32) as i32);
    let mut s = [0.0; 4];
    for (u, v) in (-3..=3).flat_map(|u| (-3..=3).map(move |v| (cx + u, cy + v))).filter(|p| p.0 >= 0 && p.1 >= 0 && p.0 < i.w as i32 && p.1 < i.h as i32) {
        (0..3).for_each(|k| s[k] += i.px[(v * i.w as i32 + u) as usize][k]);
        s[3] += 1.0
    }
    [0, 1, 2].map(|k| s[k] / s[3])
}
fn light(i: &Image, x: f32, y: f32) -> f64 {
    pn_color::Transfer::Srgb.decode(at(i, x, y)[1] as f64)
}
const GREY: fn(f32, f32) -> [f32; 3] = |_, _| [0.4; 3];

#[test]
fn edits_beside_a_photo_come_in() {
    let d = desk("moved-edit");
    let f = picture(&d, "a.jpg", (600, 400), 1, GREY);
    let c = album(&d, &f, "A");
    let was = (seen(&d, &c), state(&d));
    let no = d.f.no("photo", json!({"op": "take_over", "ids": [c]}));
    assert!(no.contains("Save Metadata"), "{no}");
    let side = f.with_extension("xmp");
    let text = sidecar(r#"crs:Exposure2012="+1.00" crs:Vibrance="+20" crs:HueAdjustmentBlue="-30" crs:PostCropVignetteAmount="-50" crs:GrainAmount="0" crs:Sharpness="75" crs:SharpenRadius="+1.4" crs:PerspectiveVertical="+12" crs:CameraProfile="Adobe Standard""#, "");
    std::fs::write(&side, &text).unwrap();
    let o = call(&d, json!({"op": "take_over", "ids": [c]}));
    assert_eq!((&o["edits"], &o["not_taken_over"]), (&json!(1), &json!({"perspective": 1})), "what has no setting here is named");
    let p = d.f.app.project();
    let k = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
    let n = k.grade.as_ref().unwrap().nodes.iter().find(|n| n.params.f(pn_model::schemas::node(), pn_model::schemas::np::EXPOSURE, pn_base::Time::ZERO) != 0.0).unwrap().clone();
    let v = |id: &str| { let s = pn_model::schemas::node(); n.params.get(s, s.find(id).unwrap(), pn_base::Time::ZERO) };
    assert_eq!((v("exposure")[0], v("color_boost")[0], v("slice_blue")[2]), (1.0, 20.0, -30.0));
    let fx = |k2: &str| pn_commands::tools::photo_effects::value(&k.fx, k2);
    assert_eq!((fx("vignette"), fx("sharpening"), (fx("sharpening_radius") * 100.0).round()), (50.0, 50.0, 140.0));
    let now = seen(&d, &c);
    let (a, b) = (light(&was.0, 0.5, 0.5), light(&now, 0.5, 0.5));
    assert!(b > a * 1.6, "a stop more light: {a} {b}");
    assert!(light(&now, 0.02, 0.02) < 0.7 * b, "its corners are darker");
    // a second time changes nothing, and one step takes it back; its file is as it was
    let s = serde_json::to_value(&*d.f.app.project()).unwrap()["sequences"].clone();
    call(&d, json!({"op": "take_over", "ids": [c]}));
    let t = serde_json::to_value(&*d.f.app.project()).unwrap()["sequences"].clone();
    assert_eq!(count(&s), count(&t), "nodes and effects that came twice");
    d.f.undo();
    d.f.undo();
    assert!(serde_json::to_value(&*d.f.app.project()).unwrap()["sequences"] == serde_json::from_str::<Value>(&was.1).unwrap()["sequences"]);
    assert_eq!(std::fs::read_to_string(&side).unwrap(), text);
}
/// Nodes and effects.
fn count(v: &Value) -> (usize, usize) {
    let t = v.to_string();
    (t.matches("\"inputs\"").count(), t.matches("\"unsharp_mask\"").count())
}
/// What a program wrote into a picture that it made is done already.
#[test]
fn an_exported_picture_is_not_edited_twice() {
    let d = desk("moved-done");
    let f = picture(&d, "a.jpg", (600, 400), 1, GREY);
    let put = |done: &str| {
        let j = std::fs::read(picture(&d, "a.jpg", (600, 400), 1, GREY)).unwrap();
        let x = [b"http://ns.adobe.com/xap/1.0/\0", sidecar(&format!(r#"crs:Exposure2012="+1.00" crs:AlreadyApplied="{done}""#), "").as_bytes()].concat();
        std::fs::write(&f, [&j[..2], &[0xff, 0xe1], &((x.len() + 2) as u16).to_be_bytes(), &x, &j[2..]].concat()).unwrap()
    };
    let c = album(&d, &f, "A");
    put("True");
    d.f.no("photo", json!({"op": "take_over", "ids": [c]}));
    put("False");
    assert_eq!(call(&d, json!({"op": "take_over", "ids": [c]}))["edits"], 1, "settings within a file");
}
/// Camera RAW: the light that it is developed for, settings within a DNG, masks among them. Sharpening that every RAW file has there is no edit.
#[test]
fn camera_raw_with_its_settings_inside() {
    let d = desk("moved-dng");
    let f = d.dir.join("a.dng");
    let mask = r#"<crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description crs:What="Correction" crs:LocalExposure2012="0.25"><crs:CorrectionMasks><rdf:Seq><rdf:li crs:What="Mask/Gradient" crs:ZeroX="0.5" crs:ZeroY="0.6" crs:FullX="0.5" crs:FullY="0.3"/></rdf:Seq></crs:CorrectionMasks></rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>"#;
    let x = sidecar(r#"crs:WhiteBalance="Custom" crs:Temperature="4200" crs:Tint="+7" crs:Exposure2012="+0.50" crs:Sharpness="40" crs:ColorNoiseReduction="25""#, mask).into_bytes();
    dng::write_with(&f, 480, 320, "2026:09:03 06:45:12", |x, y| dng::chart(x, y, 480, 320), vec![(700, 1, x.len() as u32, x)]);
    let c = album(&d, &f, "A");
    let o = call(&d, json!({"op": "take_over", "ids": [c]}));
    assert_eq!((&o["edits"], &o["not_taken_over"]), (&json!(1), &json!({})), "{o}");
    let p = d.f.app.project();
    let k = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
    let m = &p.media[&k.media];
    assert_eq!((m.decode.raw.kelvin, m.decode.raw.tint), (4200, 70));
    let g = k.grade.as_ref().unwrap();
    assert_eq!(g.nodes.iter().filter(|n| pn_commands::tools::photo_parts::is_mask(n)).count(), 1, "masks come out of a file as well");
    assert_eq!(pn_commands::tools::photo_effects::value(&k.fx, "sharpening"), 0.0);
    assert!(g.nodes.len() >= 3, "how it began stays: {:?}", g.nodes.iter().map(|n| &n.label).collect::<Vec<_>>());
    // as it was shot: the light that its camera saw
    std::fs::write(f.with_extension("xmp"), sidecar(r#"crs:WhiteBalance="As Shot" crs:Temperature="4200" crs:Exposure2012="+0.50""#, "")).unwrap();
    call(&d, json!({"op": "take_over", "ids": [c]}));
    assert_eq!(d.f.app.project().media[&k.media].decode.raw.kelvin, 0);
}
/// Four colours stand at the corners of a rectangle that is turned: they are at the corners of what is left.
#[test]
fn a_crop_is_where_it_was() {
    let d = desk("moved-crop");
    const COLOURS: [[f32; 3]; 4] = [[0.9, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.9], [0.9, 0.9, 0.1]];
    // what is stored: 600 wide and 400 high. The rectangle: middle (330, 190), 280 by 180, turned 8 degrees clockwise
    let (w, h, mid, half, a) = (600.0f32, 400.0f32, [330.0f32, 190.0f32], [140.0f32, 90.0f32], 8f32.to_radians());
    let corner = |u: f32, v: f32| [mid[0] + u * half[0] * a.cos() - v * half[1] * a.sin(), mid[1] + u * half[0] * a.sin() + v * half[1] * a.cos()];
    let all = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    let px = move |x: f32, y: f32| all.iter().zip(COLOURS).find(|(p, _)| (p[0] - x * w).hypot(p[1] - y * h) < 34.0).map_or([0.5; 3], |c| c.1);
    let crop = format!(r#"crs:HasCrop="True" crs:CropLeft="{:.6}" crs:CropTop="{:.6}" crs:CropRight="{:.6}" crs:CropBottom="{:.6}" crs:CropAngle="8""#, all[0][0] / w, all[0][1] / h, all[2][0] / w, all[2][1] / h);
    // (as the camera held it, upside down, and on both sides: the settings are of what is stored)
    for (lies, first) in [(1, 0), (3, 2), (6, 3), (8, 1)] {
        let f = picture(&d, &format!("a{lies}.jpg"), (600, 400), lies, px);
        std::fs::write(f.with_extension("xmp"), sidecar(&crop, "")).unwrap();
        let c = album(&d, &f, &format!("A{lies}"));
        call(&d, json!({"op": "take_over", "ids": [c]}));
        let i = seen(&d, &c);
        let side = lies >= 5;
        let (iw, ih) = if side { (i.h, i.w) } else { (i.w, i.h) };
        assert!(iw.abs_diff(280) <= 4 && ih.abs_diff(180) <= 4, "{lies}: {}x{}", i.w, i.h);
        for (k, (x, y)) in [(0.03, 0.04), (0.97, 0.04), (0.97, 0.96), (0.03, 0.96)].into_iter().enumerate() {
            let (is, want) = (at(&i, x, y), COLOURS[(first + k) % 4]);
            assert!((0..3).all(|c| (is[c] - want[c]).abs() < 0.25), "{lies}, corner {k}: {is:?} {want:?}")
        }
        // somebody turned it in Lightroom: it lies here as it lay there
        std::fs::write(f.with_extension("xmp"), sidecar(&format!(r#"tiff:Orientation="6" {crop}"#), "")).unwrap();
        call(&d, json!({"op": "take_over", "ids": [c]}));
        let i = seen(&d, &c);
        assert!(i.w.abs_diff(180) <= 4 && i.h.abs_diff(280) <= 4, "{lies}, turned: {}x{}", i.w, i.h);
        let is = at(&i, 0.04, 0.03);
        assert!((0..3).all(|c| (is[c] - COLOURS[3][c]).abs() < 0.25), "{lies}, turned: {is:?}");
        // without a crop nothing is cut off
        std::fs::write(f.with_extension("xmp"), sidecar(&crop.replace("True", "False"), "")).unwrap();
        call(&d, json!({"op": "take_over", "ids": [c]}));
        assert_eq!({ let i = seen(&d, &c); i.w.max(i.h) }, 600);
    }
}
/// A tone that a curve takes to another is seen as that other one; what its sliders do is done as well.
#[test]
fn a_curve_is_as_it_was_drawn() {
    let d = desk("moved-curve");
    // five greys beside each other
    let f = picture(&d, "a.jpg", (600, 400), 1, |x, _| [((x * 5.0).floor() * 0.2 + 0.1); 3]);
    let c = album(&d, &f, "A");
    let was = seen(&d, &c);
    let put = |inside: &str| {
        std::fs::write(f.with_extension("xmp"), sidecar("", inside)).unwrap();
        call(&d, json!({"op": "take_over", "ids": [c]}));
        seen(&d, &c)
    };
    let curve = |k: &str, p: &[(u32, u32)]| format!("<crs:{k}><rdf:Seq>{}</rdf:Seq></crs:{k}>", p.iter().map(|p| format!("<rdf:li>{}, {}</rdf:li>", p.0, p.1)).collect::<String>());
    let i = put(&curve("ToneCurvePV2012", &[(0, 0), (77, 51), (128, 128), (179, 204), (255, 255)]));
    for (x, want) in [(0.3, 0.2), (0.5, 0.5), (0.7, 0.8)] {
        let is = at(&i, x, 0.5)[1];
        assert!((is - want).abs() < 0.03, "{x}: {is} for {want} (it was {})", at(&was, x, 0.5)[1])
    }
    // (a tone is named on the scale of sRGB, whatever the display of the project is)
    let i = put(&curve("ToneCurvePV2012", &[(0, 51), (255, 51)]));
    let is = at(&i, 0.5, 0.5)[1];
    assert!((is - 0.2).abs() < 0.02, "{is}");
    let i = put(&curve("ToneCurvePV2012Red", &[(0, 0), (128, 179), (255, 255)]));
    let is = at(&i, 0.5, 0.5);
    // (the red of a wide space, as theirs is: in sRGB it is more than that)
    assert!((0.66..0.9).contains(&is[0]) && is[1..].iter().all(|v| (v - 0.5).abs() < 0.06), "{is:?}");
    let i = put(&curve("ToneCurvePV2012", &[(0, 0), (255, 255)]));
    assert!((0..5).all(|k| (at(&i, 0.1 + k as f32 * 0.2, 0.5)[1] - at(&was, 0.1 + k as f32 * 0.2, 0.5)[1]).abs() < 0.01), "a straight line does nothing");
}
#[test]
fn masks_lie_where_they_lay() {
    let d = desk("moved-masks");
    let f = picture(&d, "a.jpg", (600, 400), 1, GREY);
    let c = album(&d, &f, "A");
    let was = light(&seen(&d, &c), 0.5, 0.5);
    let one = |masks: &str, more: &str| {
        let inside = format!(r#"<crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description crs:What="Correction" crs:CorrectionAmount="1" crs:CorrectionActive="true" crs:CorrectionName="Mask 1" {more}><crs:CorrectionMasks><rdf:Seq>{masks}</rdf:Seq></crs:CorrectionMasks></rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>"#);
        std::fs::write(f.with_extension("xmp"), sidecar("", &inside)).unwrap();
        let o = call(&d, json!({"op": "take_over", "ids": [c]}));
        (o, seen(&d, &c))
    };
    let up = r#"crs:LocalExposure2012="0.25""#;
    let more = |i: &Image, x: f32, y: f32| (light(i, x, y) / was).log2();
    // (0.25 is a stop)
    let (_, i) = one(r#"<rdf:li crs:What="Mask/Gradient" crs:ZeroX="0.5" crs:ZeroY="0.6" crs:FullX="0.5" crs:FullY="0.3"/>"#, up);
    assert!((0.6..1.2).contains(&more(&i, 0.5, 0.1)) && more(&i, 0.5, 0.9).abs() < 0.05, "above: {} {}", more(&i, 0.5, 0.1), more(&i, 0.5, 0.9));
    let round = r#"crs:What="Mask/CircularGradient" crs:Top="0.2" crs:Left="0.1" crs:Bottom="0.6" crs:Right="0.4" crs:Feather="20" crs:Flipped="true" crs:Version="2""#;
    let (_, i) = one(&format!("<rdf:li {round}/>"), up);
    assert!(more(&i, 0.25, 0.4) > 0.6 && more(&i, 0.7, 0.8).abs() < 0.05, "inside: {} {}", more(&i, 0.25, 0.4), more(&i, 0.7, 0.8));
    let (_, i) = one(&format!(r#"<rdf:li {round} crs:MaskInverted="true"/>"#), up);
    assert!(more(&i, 0.25, 0.4).abs() < 0.05 && more(&i, 0.7, 0.8) > 0.6, "inverted");
    let dabs: String = (0..20).map(|k| format!("<rdf:li>d {:.6} 0.750000</rdf:li>", 0.3 + k as f32 * 0.02)).collect();
    let (o, i) = one(&format!(r#"<rdf:li><rdf:Description crs:What="Mask/Paint" crs:MaskValue="1" crs:Radius="0.05" crs:Flow="1" crs:CenterWeight="0.5"><crs:Dabs><rdf:Seq>{dabs}</rdf:Seq></crs:Dabs></rdf:Description></rdf:li>"#), up);
    assert!(more(&i, 0.5, 0.75) > 0.6 && more(&i, 0.5, 0.3).abs() < 0.05, "painted: {} {}", more(&i, 0.5, 0.75), more(&i, 0.5, 0.3));
    assert_eq!(o["not_taken_over"], json!({}));
    // one of a kind that is not known is left out whole, and said
    let (o, i) = one(&format!(r#"<rdf:li {round}/><rdf:li crs:What="Mask/Other"/>"#), up);
    assert!(more(&i, 0.25, 0.4).abs() < 0.05 && o["not_taken_over"].as_object().unwrap().len() == 1, "{}", o["not_taken_over"]);
}
fn sql(f: &Path, t: &str) {
    let o = std::process::Command::new("/usr/bin/sqlite3").arg(f).arg(t).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr))
}
/// A catalogue as others describe it: albums in sets, a virtual copy, a stack, keywords, flags, labels, edits, and a photo that is gone.
fn catalogue(d: &Desk) -> PathBuf {
    let f = d.dir.join("My photos.lrcat");
    let root = d.dir.join("photos");
    std::fs::create_dir_all(root.join("2024/May")).unwrap();
    for (k, n) in ["a", "b", "c", "d"].iter().enumerate() {
        let p = picture(d, "x.jpg", (600, 400), 1, |_, _| [0.3 + 0.05 * k as f32; 3]);
        std::fs::rename(p, root.join(format!("2024/May/{n}.jpg"))).unwrap()
    }
    sql(&f, &format!(r#"
CREATE TABLE AgLibraryRootFolder(id_local INTEGER PRIMARY KEY, absolutePath, name, relativePathFromCatalog);
CREATE TABLE AgLibraryFolder(id_local INTEGER PRIMARY KEY, pathFromRoot, rootFolder);
CREATE TABLE AgLibraryFile(id_local INTEGER PRIMARY KEY, baseName, extension, folder);
CREATE TABLE Adobe_images(id_local INTEGER PRIMARY KEY, rootFile, masterImage, copyName, rating, pick, colorLabels, orientation, fileFormat, captureTime);
CREATE TABLE AgLibraryKeyword(id_local INTEGER PRIMARY KEY, name, parent);
CREATE TABLE AgLibraryKeywordImage(id_local INTEGER PRIMARY KEY, image, tag);
CREATE TABLE AgLibraryCollection(id_local INTEGER PRIMARY KEY, name, parent, creationId, systemOnly);
CREATE TABLE AgLibraryCollectionImage(id_local INTEGER PRIMARY KEY, collection, image, positionInCollection);
CREATE TABLE AgLibraryFolderStackImage(id_local INTEGER PRIMARY KEY, stack, image, position);
CREATE TABLE Adobe_imageDevelopSettings(id_local INTEGER PRIMARY KEY, image, text);
CREATE TABLE Adobe_AdditionalMetadata(id_local INTEGER PRIMARY KEY, image, xmp);
INSERT INTO AgLibraryRootFolder VALUES(1, '{}/', 'photos', NULL);
INSERT INTO AgLibraryFolder VALUES(2, '2024/May/', 1);
INSERT INTO AgLibraryFile VALUES(11,'a','jpg',2),(12,'b','jpg',2),(13,'c','jpg',2),(14,'d','jpg',2),(15,'gone','jpg',2),(16,'film','mov',2);
INSERT INTO Adobe_images VALUES(21,11,NULL,NULL,4,1.0,'Red','AB','JPG','2024-05-01'),(22,12,NULL,NULL,NULL,0.0,'','AB','JPG','2024-05-02'),(23,13,NULL,NULL,2,-1.0,'To print','AB','JPG','2024-05-03'),
 (24,14,NULL,NULL,NULL,0.0,'','AB','JPG','2024-05-04'),(25,15,NULL,NULL,5,0.0,'','AB','JPG','2024-05-05'),(26,11,21,'Copy 1',3,0.0,'','AB','JPG','2024-05-01'),(27,16,NULL,NULL,NULL,0,'',NULL,'VIDEO','2024-05-06');
INSERT INTO AgLibraryKeyword VALUES(30,NULL,NULL),(31,'travel',30),(32,'沙丘',31);
INSERT INTO AgLibraryKeywordImage VALUES(1,21,31),(2,21,32);
INSERT INTO AgLibraryCollection VALUES(40,'Trips',NULL,'com.adobe.ag.library.group',0.0),(41,'Dunes',40,'com.adobe.ag.library.collection',0.0),(42,'Five stars',NULL,'com.adobe.ag.library.smart_collection',0.0),(43,'quick collection',NULL,'com.adobe.ag.library.collection',1.0);
INSERT INTO AgLibraryCollectionImage VALUES(1,41,23,'2'),(2,41,21,'1'),(3,41,26,'3'),(4,43,22,'1');
INSERT INTO AgLibraryFolderStackImage VALUES(1,50,24,2),(2,50,22,1);
INSERT INTO Adobe_imageDevelopSettings VALUES(1,21,'s = {{ Exposure2012 = 1, ProcessVersion = "11.0" }}'),(2,26,'s = {{ ConvertToGrayscale = true, ProcessVersion = "11.0" }}'),(3,22,'s = {{ ProcessVersion = "11.0" }}');
"#, root.display()));
    // a packet as it is stored: its length, and a zlib stream (here one that only stores)
    let x = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/" crs:Contrast2012="+40" crs:ProcessVersion="11.0" exif:GPSLatitude="31,14.5N" exif:GPSLongitude="121,28.9E"><dc:description><rdf:Alt><rdf:li xml:lang="x-default">Morning</rdf:li></rdf:Alt></dc:description></rdf:Description></rdf:RDF></x:xmpmeta>"#.as_bytes();
    let n = x.len() as u16;
    let z = [&(n as u32).to_be_bytes()[..], &[0x78, 0x01, 1], &n.to_le_bytes(), &(!n).to_le_bytes(), x, &[0; 4]].concat();
    let hex: String = z.iter().map(|b| format!("{b:02x}")).collect();
    sql(&f, &format!("INSERT INTO Adobe_AdditionalMetadata VALUES(1,21,x'{hex}'),(2,24,x'{hex}')"));
    f
}
#[test]
fn a_catalogue_comes_in() {
    let d = desk("moved-cat");
    let f = catalogue(&d);
    let bytes = std::fs::read(&f).unwrap();
    let was = state(&d);
    let o = call(&d, json!({"op": "take_over", "path": f, "dry_run": true}));
    assert!(state(&d) == was, "a look at it changes nothing");
    assert_eq!((&o["photos"], &o["virtual_copies"], &o["missing"]["files"], &o["smart_albums_not_taken_over"], &o["films_not_taken_over"]), (&json!(5), &json!(1), &json!(1), &json!(["Five stars"]), &json!(1)), "{o}");
    assert!(o["missing"]["first"][0].as_str().unwrap().ends_with("gone.jpg"));
    let o = call(&d, json!({"op": "take_over", "path": f}));
    assert_eq!((&o["came"], &o["edits"], &o["sets"], &o["labels_not_known"]), (&json!(5), &json!(3), &json!(1), &json!(["To print"])), "{o}");
    let p = d.f.app.project();
    let album = |n: &str| p.sequences.values().find(|s| s.album && s.name == n).unwrap_or_else(|| panic!("no album {n}")).clone();
    let dunes = album("Dunes");
    let of = |c: &pn_model::Clip| p.media[&c.media].clone();
    let names: Vec<String> = dunes.video[0].clips.iter().map(|c| of(c).name.clone()).collect();
    assert_eq!((names, dunes.video[0].clips.iter().map(|c| c.enabled).collect::<Vec<_>>()), (["a.jpg", "c.jpg", "a.jpg"].map(String::from).to_vec(), vec![true, false, true]), "in their order; what was rejected is out");
    let set = p.bins.iter().find(|b| b.id == dunes.bin).unwrap();
    assert_eq!((set.name.as_str(), p.bins.iter().find(|b| b.id == set.parent).unwrap().name.as_str()), ("Trips", "My photos"), "albums lie in their sets");
    let rest = album("May");
    assert_eq!(rest.video[0].clips.iter().map(|c| of(c).name.clone()).collect::<Vec<_>>(), ["b.jpg", "d.jpg"], "what was in no album lies in one of its folder");
    assert!(rest.video[0].clips[0].group != 0 && rest.video[0].clips.iter().all(|c| c.group == rest.video[0].clips[0].group), "what lay on each other is a set");
    let (a, b) = (of(&dunes.video[0].clips[0]), of(&dunes.video[0].clips[2]));
    assert_eq!((a.rating, a.label, &a.keywords, a.notes.as_str(), &a.flags), (4, pn_model::LabelColor::Orange, &vec!["travel".to_string(), "沙丘".into()], "Morning", &vec![pn_model::LabelColor::Green]));
    assert_eq!((b.rating, a.id != b.id, of(&dunes.video[0].clips[1]).rating), (3, true, 2), "a virtual copy is a photo of its own; a rejected one keeps its stars");
    // where it was put on the map of Lightroom
    assert!(a.located().is_some_and(|p| (p[0] - 31.241_667).abs() < 1e-5 && (p[1] - 121.481_667).abs() < 1e-5), "{:?}", a.located());
    // the table of settings decides over the packet, which is as old as it is
    let (i, k) = (seen(&d, &format!("clip:{}", dunes.video[0].clips[0].id)), seen(&d, &format!("clip:{}", dunes.video[0].clips[2].id)));
    assert!(light(&i, 0.5, 0.5) > 1.6 * light(&k, 0.5, 0.5), "a stop more than its copy");
    assert!(p.groups.len() == 1 && std::fs::read(&f).unwrap() == bytes, "the catalogue was changed");
    assert_eq!(std::fs::read_dir(&d.dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("lrcat")).count(), 1, "something was made beside it");
    // a second time: nothing comes twice, and what was missing comes
    let n = (p.media.len(), p.sequences.len());
    let gone = picture(&d, "x.jpg", (600, 400), 1, GREY);
    std::fs::rename(gone, d.dir.join("photos/2024/May/gone.jpg")).unwrap();
    let o = call(&d, json!({"op": "take_over", "path": f}));
    let p = d.f.app.project();
    assert_eq!((&o["came"], p.media.len(), p.sequences.len()), (&json!(1), n.0 + 1, n.1), "{o}");
    d.f.undo();
    d.f.undo();
    let left: Value = serde_json::from_str(&state(&d)).unwrap();
    let before: Value = serde_json::from_str(&was).unwrap();
    assert!(left["media"] == before["media"] && left["sequences"] == before["sequences"], "one step takes all of it back");
}
/// The light that camera RAW is developed for is an edit: what makes the photo look as its camera showed it does not take it back.
#[test]
fn white_balance_is_not_taken_back() {
    let start = |d: &Desk| {
        let p = d.f.app.project();
        let k = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
        let n = k.grade.as_ref().unwrap().nodes.iter().find(|n| n.label == pn_engine::photos::CAMERA).expect("it begins as its camera showed it").clone();
        (serde_json::to_value((&n.params, &n.curves)).unwrap(), p.media[&k.media].decode.raw.kelvin)
    };
    let taken = |d: &Desk, f: &Path| dng::write(f, 480, 320, "2026:09:03 06:45:12", |x, y| dng::chart(x, y, 480, 320));
    let one = desk("moved-white-a");
    let f = one.dir.join("a.dng");
    taken(&one, &f);
    album(&one, &f, "A");
    let d = desk("moved-white-b");
    let root = d.dir.join("photos");
    std::fs::create_dir_all(&root).unwrap();
    taken(&d, &root.join("a.dng"));
    let c = d.dir.join("a.lrcat");
    sql(&c, &format!("CREATE TABLE AgLibraryRootFolder(id_local, absolutePath); CREATE TABLE AgLibraryFolder(id_local, pathFromRoot, rootFolder); CREATE TABLE AgLibraryFile(id_local, baseName, extension, folder); CREATE TABLE Adobe_images(id_local, rootFile); CREATE TABLE Adobe_imageDevelopSettings(image, text);
INSERT INTO AgLibraryRootFolder VALUES(1,'{}/'); INSERT INTO AgLibraryFolder VALUES(2,'',1); INSERT INTO AgLibraryFile VALUES(3,'a','dng',2); INSERT INTO Adobe_images VALUES(4,3); INSERT INTO Adobe_imageDevelopSettings VALUES(4,'s = {{ WhiteBalance = \"Custom\", Temperature = 3000, Tint = 5 }}');", root.display()).replace('\\', ""));
    assert_eq!(call(&d, json!({"op": "take_over", "path": c}))["edits"], 1);
    let ((was, _), (now, kelvin)) = (start(&one), start(&d));
    assert!(was == now && kelvin == 3000, "it was fitted to another light: {kelvin}\n{was}\n{now}");
}
/// Somebody stops it: nothing came.
#[test]
fn a_catalogue_that_is_stopped() {
    let d = desk("moved-stop");
    let f = catalogue(&d);
    let was = state(&d);
    let n = std::sync::atomic::AtomicUsize::new(0);
    let stop = || n.load(std::sync::atomic::Ordering::Relaxed) > 0;
    let progress = |_: f64, t: &str| if t == "reading photos" { n.store(1, std::sync::atomic::Ordering::Relaxed) };
    let c = pn_commands::Ctx { actor: "person", cancelled: &stop, progress: &progress };
    let e = d.f.app.call(&c, "photo", json!({"op": "take_over", "path": f})).map(|_| ()).unwrap_err().to_string();
    assert!(e.contains("cancelled") && state(&d) == was, "{e}");
}
/// The photos are elsewhere by now.
#[test]
fn photos_that_were_moved() {
    let d = desk("moved-away");
    let f = catalogue(&d);
    std::fs::rename(d.dir.join("photos"), d.dir.join("disk")).unwrap();
    let no = d.f.no("photo", json!({"op": "take_over", "path": f}));
    assert!(no.contains("folder"), "{no}");
    assert_eq!(call(&d, json!({"op": "take_over", "path": f, "folder": d.dir.join("disk")}))["came"], 5);
}
#[test]
fn what_is_no_catalogue() {
    let d = desk("moved-none");
    let f = d.dir.join("a.lrcat");
    std::fs::write(&f, "no").unwrap();
    assert!(d.f.no("photo", json!({"op": "take_over", "path": f})).contains("no catalogue"));
    std::fs::remove_file(&f).unwrap();
    sql(&f, "CREATE TABLE notes(a)");
    assert!(d.f.no("photo", json!({"op": "take_over", "path": f})).contains("no tables of photos"));
    assert!(d.f.no("photo", json!({"op": "take_over", "path": d.dir.join("none.lrcat")})).contains("there is no"));
}
#[test]
fn presets_become_saved_looks() {
    let d = desk("moved-presets");
    let home = pn_base::own_home().unwrap();
    let f = picture(&d, "a.jpg", (600, 400), 1, GREY);
    let c = album(&d, &f, "A");
    let dir = d.dir.join("presets/Film");
    std::fs::create_dir_all(&dir).unwrap();
    let name = |n: &str, g: &str| format!(r#"<crs:Name><rdf:Alt><rdf:li xml:lang="x-default">{n}</rdf:li></rdf:Alt></crs:Name><crs:Group><rdf:Alt><rdf:li xml:lang="x-default">{g}</rdf:li></rdf:Alt></crs:Group>"#);
    std::fs::write(dir.join("1.xmp"), sidecar(r#"crs:PresetType="Normal" crs:Exposure2012="+1.00" crs:Clarity2012="+30" crs:LensManualDistortionAmount="5""#, &name("Bright / warm", "Mine"))).unwrap();
    std::fs::write(dir.join("2.xmp"), "broken").unwrap();
    let o = call(&d, json!({"op": "take_over", "path": d.dir.join("presets")}));
    assert_eq!((&o["presets"], &o["failed_count"], &o["kept"][0]["name"], &o["kept"][0]["album"], &o["not_taken_over"]), (&json!(1), &json!(1), &json!("Bright / warm"), &json!("Mine"), &json!({"lens corrections by hand": 1})), "{o}");
    let path = o["kept"][0]["path"].as_str().unwrap();
    assert!(Path::new(path).starts_with(&home), "never the real library: {path}");
    let was = light(&seen(&d, &c), 0.5, 0.5);
    let tl = format!("timeline:{}", d.f.app.project().sequences.values().find(|s| s.album).unwrap().id);
    d.f.call("grade", json!({"op": "load", "path": path, "clips": [c], "timeline": tl}));
    assert!(light(&seen(&d, &c), 0.5, 0.5) > 1.6 * was);
    let p = d.f.app.project();
    let k = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
    assert_eq!(pn_commands::tools::photo_effects::value(&k.fx, "clarity"), 30.0, "effects come with it");
    // the same one is there once
    call(&d, json!({"op": "take_over", "path": d.dir.join("presets")}));
    assert_eq!(std::fs::read_dir(Path::new(path).parent().unwrap()).unwrap().count(), 1);
}
/// Tones that come in go by what is seen, as those of an edit do: also onto a photo that was edited before there was that, in masks, and in presets.
#[test]
fn tones_come_in_as_they_are_now() {
    let d = desk("moved-tones");
    let f = picture(&d, "a.jpg", (600, 400), 1, GREY);
    let c = album(&d, &f, "A");
    let all = || -> Vec<(bool, bool)> {
        let p = d.f.app.project();
        let g = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].grade.clone().unwrap();
        g.nodes.iter().filter(|n| ["highlights", "shadows", "whites", "blacks"].iter().any(|k| !n.params.is_default(k))).map(|n| (!n.windows.is_empty(), n.params.b(pn_model::schemas::node(), pn_model::schemas::np::TONE_SEEN, pn_base::Time::ZERO))).collect()
    };
    call(&d, json!({"op": "edit", "ids": [c], "values": {"whites": 20}}));
    let tl = format!("timeline:{}", d.f.app.project().sequences.values().find(|s| s.album).unwrap().id);
    d.f.call("param_set", json!({"target": format!("node:{}/1", c.trim_start_matches("clip:")), "timeline": tl, "values": {"tone_seen": false}}));
    assert_eq!(all(), [(false, false)]);
    let mask = r#"<crs:MaskGroupBasedCorrections><rdf:Seq><rdf:li><rdf:Description crs:What="Correction" crs:CorrectionAmount="1" crs:CorrectionActive="true" crs:CorrectionName="Mask 1" crs:LocalHighlights2012="-0.4"><crs:CorrectionMasks><rdf:Seq><rdf:li crs:What="Mask/Gradient" crs:ZeroX="0.5" crs:ZeroY="0.6" crs:FullX="0.5" crs:FullY="0.3"/></rdf:Seq></crs:CorrectionMasks></rdf:Description></rdf:li></rdf:Seq></crs:MaskGroupBasedCorrections>"#;
    std::fs::write(f.with_extension("xmp"), sidecar(r#"crs:Highlights2012="-60" crs:Shadows2012="+40""#, mask)).unwrap();
    call(&d, json!({"op": "take_over", "ids": [c]}));
    assert_eq!(all(), [(false, true), (true, true)]);
    let dir = d.dir.join("presets");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("1.xmp"), sidecar(r#"crs:PresetType="Normal" crs:Highlights2012="-30""#, "")).unwrap();
    let o = call(&d, json!({"op": "take_over", "path": dir}));
    d.f.call("grade", json!({"op": "load", "path": o["kept"][0]["path"], "clips": [c], "timeline": tl}));
    assert_eq!(all(), [(false, true)]);
}
/// How long a large catalogue takes (run by hand: POUNCE_MANY=20000).
#[test]
#[ignore]
fn many_photos() {
    let n: usize = std::env::var("POUNCE_MANY").ok().and_then(|v| v.parse().ok()).unwrap_or(5000);
    let d = desk("moved-many");
    let root = d.dir.join("photos");
    let one = std::fs::read(picture(&d, "x.jpg", (60, 40), 1, GREY)).unwrap();
    let mut t = String::from("BEGIN; CREATE TABLE AgLibraryRootFolder(id_local INTEGER PRIMARY KEY, absolutePath, name); CREATE TABLE AgLibraryFolder(id_local INTEGER PRIMARY KEY, pathFromRoot, rootFolder); CREATE TABLE AgLibraryFile(id_local INTEGER PRIMARY KEY, baseName, extension, folder); CREATE TABLE Adobe_images(id_local INTEGER PRIMARY KEY, rootFile, rating); CREATE TABLE AgLibraryCollection(id_local INTEGER PRIMARY KEY, name, parent, creationId); CREATE TABLE AgLibraryCollectionImage(id_local INTEGER PRIMARY KEY, collection, image, positionInCollection); CREATE TABLE Adobe_imageDevelopSettings(id_local INTEGER PRIMARY KEY, image, text);\n");
    t += &format!("INSERT INTO AgLibraryRootFolder VALUES(1,'{}/','photos');", root.display());
    for i in 0..n {
        let dir = i / 500;
        if i % 500 == 0 {
            std::fs::create_dir_all(root.join(format!("{dir}"))).unwrap();
            t += &format!("INSERT INTO AgLibraryFolder VALUES({}, '{dir}/', 1);INSERT INTO AgLibraryCollection VALUES({}, 'C{dir}', NULL, 'com.adobe.ag.library.collection');", dir + 2, dir + 1);
        }
        std::fs::write(root.join(format!("{dir}/{i}.jpg")), [&one[..], i.to_string().as_bytes()].concat()).unwrap();
        t += &format!("INSERT INTO AgLibraryFile VALUES({i}, '{i}', 'jpg', {});INSERT INTO Adobe_images VALUES({i}, {i}, {});INSERT INTO Adobe_imageDevelopSettings VALUES({i},{i},'s = {{ Exposure2012 = 0.5, Contrast2012 = 20, HueAdjustmentBlue = 5, ToneCurvePV2012 = {{ 0, 0, 64, 56, 255, 255 }} }}');", dir + 2, i % 6);
        if i % 2 == 0 {
            t += &format!("INSERT INTO AgLibraryCollectionImage VALUES({i},{},{i},{i});\n", dir + 1)
        }
    }
    t += "COMMIT;";
    let (f, script) = (d.dir.join("Many.lrcat"), d.dir.join("many.sql"));
    std::fs::write(&script, t).unwrap();
    sql(&f, &format!(".read '{}'", script.display()));
    let last = std::sync::Mutex::new((String::new(), std::time::Instant::now()));
    let progress = |_: f64, t: &str| {
        let mut l = last.lock().unwrap();
        if l.0 != t {
            println!("{:6.1} s {}", l.1.elapsed().as_secs_f64(), l.0);
            *l = (t.into(), std::time::Instant::now())
        }
    };
    let began = std::time::Instant::now();
    let o = d.f.app.call(&pn_commands::Ctx { actor: "person", cancelled: &|| false, progress: &progress }, "photo", json!({"op": "take_over", "path": f})).map(|o| o.json).map_err(|e| e.to_string()).unwrap();
    progress(1.0, "");
    println!("{n} photos: {:.1} s; {} edits, {} albums", began.elapsed().as_secs_f64(), o["edits"], o["albums_count"]);
    assert_eq!(o["came"], n);
}
