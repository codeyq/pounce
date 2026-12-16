//! Where photos were taken: told by hand or by a track of where one was, and what is done with it: get and the search say it, exports that keep the place write
//! it, sidecars carry it, and what was told can be taken back.
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};

fn call(d: &Desk, v: Value) -> Value {
    d.f.call("photo", v)
}
fn place(v: &Value) -> Option<[f64; 2]> {
    let a = v.as_array()?;
    Some([a[0].as_f64()?, a[1].as_f64()?])
}
fn near(a: Option<[f64; 2]>, b: [f64; 2]) -> bool {
    a.is_some_and(|a| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6)
}
/// Three photos of a camera whose clock goes two hours ahead of UTC, and a walk of ten minutes that a phone recorded: the first where it began, the second half way,
/// the third, half an hour after it ended, nowhere.
#[test]
fn photos_are_placed_by_a_track() {
    let d = desk("places-track");
    let ids: Vec<String> = [0u32, 300, 2400].iter().enumerate().map(|(i, at)| d.photo(&format!("DSC_{i}.jpg"), Taken { at: *at, ..USUAL })).collect();
    call(&d, json!({"op": "album", "name": "Paris", "ids": ids}));
    let gpx = d.dir.join("walk.gpx");
    std::fs::write(&gpx, r#"<?xml version="1.0"?><gpx version="1.1" creator="a phone" xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>
<trkpt lat="48.8584" lon="2.2945"><time>2026-05-04T08:00:00Z</time></trkpt>
<trkpt lat="48.8606" lon="2.3376"><time>2026-05-04T08:10:00Z</time></trkpt>
</trkseg></trk></gpx>"#).unwrap();
    let o = call(&d, json!({"op": "locate", "ids": ids, "track": [gpx], "offset": 2}));
    let placed = o["placed"].as_array().unwrap();
    assert_eq!((placed.len(), o["left"].as_array().map(Vec::len), o["clock"].as_str()), (2, Some(1), Some("UTC+2")), "{o}");
    assert!(near(place(&placed[0]["place"]), [48.8584, 2.2945]) && near(place(&placed[1]["place"]), [48.8595, 2.31605]), "{o}");
    assert_eq!(o["left"][0]["media"], json!(ids[2]));
    // get and the search say it
    let got = call(&d, json!({"op": "get", "ids": [ids[1]]}));
    assert!(near(place(&got["photos"][0]["place"]).or_else(|| place(&got[0]["place"])), [48.8595, 2.31605]), "{got}");
    let found = |q: &str| -> Vec<String> {
        let o = call(&d, json!({"op": "list", "album": "Paris", "text": q}));
        o["photos"].as_array().unwrap().iter().map(|p| p["media"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(found("place:48.8584,2.2945,0.5"), [ids[0].clone()]);
    assert_eq!(found("place:no"), [ids[2].clone()]);
    assert_eq!(found("place:48.8606,2.3376,2").len(), 1);
    // the same again changes nothing
    let o = call(&d, json!({"op": "locate", "ids": [ids[0]], "track": [gpx], "offset": 2}));
    assert_eq!(o["unchanged"], json!(true), "{o}");
    // a photo of after the walk alone is placed nowhere, and that is said
    let e = d.f.no("photo", json!({"op": "locate", "ids": [ids[2]], "track": [gpx], "offset": 2}));
    assert!(e.contains("while the track was recorded"), "{e}");
}
/// A place that is told goes into exports that keep the place and into sidecars; without the place an export has none; taken back, nothing is told any more.
#[test]
fn a_place_that_was_told_goes_along() {
    let d = desk("places-told");
    let id = d.photo("DSC_0001.jpg", USUAL);
    call(&d, json!({"op": "album", "name": "Sydney", "ids": [id]}));
    call(&d, json!({"op": "locate", "ids": [id], "at": [-33.856784, 151.215297]}));
    let out = d.dir.join("out");
    let gps = |location: bool| {
        let o = call(&d, json!({"op": "export", "ids": [id], "folder": out, "format": "jpeg", "location": location, "overwrite": true}));
        let f = o["photos"][0]["path"].as_str().unwrap().to_string();
        pn_media::says(std::path::Path::new(&f)).unwrap().get("gps").cloned()
    };
    assert_eq!(gps(true).as_deref(), Some("-33.8568+151.2153/"));
    assert_eq!(gps(false), None);
    call(&d, json!({"op": "sidecar_write", "ids": [id]}));
    let side = std::fs::read_to_string(d.dir.join("DSC_0001.xmp")).unwrap();
    assert!(side.contains("exif:GPSLatitude=\"33,51.40704") && side.contains("exif:GPSLongitude=\"151,12.91782"), "{side}");
    call(&d, json!({"op": "locate", "ids": [id], "off": true}));
    let got = call(&d, json!({"op": "get", "ids": [id]}));
    assert!(got.to_string().contains("\"place\"") == false, "{got}");
    // what the sidecar says comes back with it
    call(&d, json!({"op": "sidecar_read", "ids": [id]}));
    let got = call(&d, json!({"op": "get", "ids": [id]}));
    assert!(got.to_string().contains("-33.856784"), "{got}");
    for bad in [json!({"op": "locate", "ids": [id]}), json!({"op": "locate", "ids": [id], "at": [91, 0]}), json!({"op": "locate", "ids": [id], "at": [1, 2], "off": true})] {
        d.f.no("photo", bad);
    }
}
/// A track that is not there, or is no track, is said by its name, and no photo gets a place; a place off the earth is refused.
#[test]
fn a_track_that_is_not_there_is_said() {
    let d = desk("places-none");
    let ids = vec![d.photo("DSC_0.jpg", USUAL)];
    let gone = d.dir.join("gone.gpx");
    let e = d.f.no("photo", json!({"op": "locate", "ids": ids, "track": [gone]}));
    assert!(e.contains("gone.gpx"), "{e}");
    let not = d.dir.join("not.gpx");
    std::fs::write(&not, "<html></html>").unwrap();
    let e = d.f.no("photo", json!({"op": "locate", "ids": ids, "track": [not]}));
    assert!(e.contains("not.gpx") && e.contains("GPX"), "{e}");
    let e = d.f.no("photo", json!({"op": "locate", "ids": ids, "at": [95.0, 2.0]}));
    assert!(e.contains("95"), "{e}");
}
/// The search of an album says a term that can match nothing (a place that is none, a word that is neither yes nor no), as that of the pool does, and finds
/// nothing by it.
#[test]
fn list_says_what_can_match_nothing() {
    let d = desk("places-odd");
    let ids = vec![d.photo("DSC_0.jpg", USUAL)];
    call(&d, json!({"op": "album", "name": "Odd", "ids": ids}));
    call(&d, json!({"op": "locate", "ids": ids, "at": [48.8584, 2.2945]}));
    for q in ["place:paris", "place:48.85,2.35,0", "edited:maybe"] {
        let o = call(&d, json!({"op": "list", "album": "Odd", "text": q}));
        assert!(o["photos"].as_array().unwrap().is_empty() && o["warnings"].to_string().contains("can match nothing"), "{q}: {o}");
    }
    let o = call(&d, json!({"op": "list", "album": "Odd", "text": "place:yes"}));
    assert!(o["photos"].as_array().unwrap().len() == 1 && o.get("warnings").is_none(), "{o}");
}
