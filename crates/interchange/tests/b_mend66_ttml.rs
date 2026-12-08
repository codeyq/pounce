//! b-mend66, sub-interop: the rate of NTSC however it is written, every colour that TTML has a name for, places from any edge; what nothing is made of is said.
use pn_interchange::{Format, ImportOptions, subtitle};
use pn_model::params::ParamSet;

type Cue = (f64, f64, String, ParamSet);
fn read(root: &str, head: &str, body: &str) -> (Vec<Cue>, Vec<String>) {
    let t = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\" xmlns:ttp=\"http://www.w3.org/ns/ttml#parameter\" xml:lang=\"en\" {root}><head>{head}</head><body><div>{body}</div></body></tt>");
    let (list, notes) = subtitle::parse(t.as_bytes(), Format::Itt, &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (list.cues.iter().map(|c| (c.start.secs(), c.end.secs(), c.text.clone(), c.style.clone())).collect(), notes.iter().map(|n| format!("{n:?}")).collect())
}
/// 24, 30 and 60 of NTSC, as 999/1000, as 1000/1001 and as a number: the same times to the flick; frames are dropped where it is said and there are some to drop.
#[test]
fn the_rate_of_ntsc_however_it_is_written() {
    let at = |rate: &str, drop: &str, t: &str| {
        let (v, notes) = read(&format!("ttp:timeBase=\"smpte\" {rate} ttp:dropMode=\"{drop}\""), "", &format!("<p begin=\"{t}\" end=\"{t}\" dur=\"1s\">x</p><p begin=\"{t}\" end=\"09:00:00:00\">a</p>"));
        assert!(notes.iter().all(|n| !n.contains("frame rate")), "{rate}: {notes:?}");
        v.last().unwrap().0
    };
    for (f, number, has) in [(24, "23.976", false), (30, "29.97", true), (60, "59.94", true)] {
        for drop in ["nonDrop", "dropNTSC"] {
            let ways = [format!("ttp:frameRate=\"{f}\" ttp:frameRateMultiplier=\"1000 1001\""), format!("ttp:frameRate=\"{f}\" ttp:frameRateMultiplier=\"999 1000\""), format!("ttp:frameRate=\"{f}\" ttp:frameRateMultiplier=\"999:1000\""), format!("ttp:frameRate=\"{number}\"")];
            for t in ["00:01:00:02", "01:00:00:00", "02:34:56:07"] {
                let all: Vec<f64> = ways.iter().map(|w| at(w, drop, t)).collect();
                assert!(all.iter().all(|x| *x == all[0]), "{f} {drop} {t}: {all:?}");
            }
            let hour = at(&ways[1], drop, "01:00:00:00");
            let want = if has && drop == "dropNTSC" { 3599.9964 } else { 3603.6 };
            assert!((hour - want).abs() < 0.001, "{f} {drop}: an hour of time code is {hour} s");
        }
    }
    // whole rates stay whole
    assert_eq!(at("ttp:frameRate=\"25\" ttp:frameRateMultiplier=\"1 1\"", "nonDrop", "01:00:00:00"), 3600.0);
    assert_eq!(at("ttp:frameRate=\"30\"", "nonDrop", "01:00:00:15"), 3600.5);
}
/// TTML 1, 8.3.10: the names of colours, all of them, on letters and behind them; a name that is none is said.
#[test]
fn every_colour_that_has_a_name() {
    let all = [("black", 0x000000), ("silver", 0xc0c0c0), ("gray", 0x808080), ("white", 0xffffff), ("maroon", 0x800000), ("red", 0xff0000), ("purple", 0x800080), ("fuchsia", 0xff00ff), ("magenta", 0xff00ff), ("green", 0x008000), ("lime", 0x00ff00), ("olive", 0x808000), ("yellow", 0xffff00), ("navy", 0x000080), ("blue", 0x0000ff), ("teal", 0x008080), ("aqua", 0x00ffff), ("cyan", 0x00ffff)];
    for (name, want) in all {
        let (v, notes) = read("", "", &format!("<p begin=\"0s\" end=\"1s\" tts:color=\"{name}\" tts:backgroundColor=\"{name}\">a</p>"));
        let of = |id: &str| v[0].3.find(id).map(|x| (0..3).fold(0, |n, i| n << 8 | (x.v[i] * 255.0).round() as u32));
        // (white is what captions are)
        assert_eq!(of("color").unwrap_or(0xffffff), want, "{name}");
        assert_eq!(of("box_color"), Some(want), "behind: {name}");
        assert!(notes.is_empty(), "{name}: {notes:?}");
    }
    let (v, notes) = read("", "", "<p begin=\"0s\" end=\"1s\" tts:backgroundColor=\"transparent\">a</p>");
    assert!(notes.is_empty() && v[0].3.find("box").is_none_or(|b| b.v[0] < 0.5), "{notes:?}");
    for body in ["<p begin=\"0s\" end=\"1s\" tts:color=\"mauve\">a</p>", "<p begin=\"0s\" end=\"1s\">a <span tts:color=\"mauve\">b</span></p>"] {
        let (v, notes) = read("", "", body);
        assert!(v.len() == 1 && notes.iter().any(|n| n.contains("the colour 'mauve'")), "{body}: {notes:?}");
    }
}
/// TTML 2: a position from any edge, in either order, in shares of what the region leaves and in lengths.
#[test]
fn places_from_any_edge() {
    // of a region of 40 % by 20 %: where its middle and its top are
    let place = |p: &str| {
        let head = format!(r#"<layout><region xml:id="r" tts:position="{p}" tts:extent="40% 20%" tts:displayAlign="before"/></layout>"#);
        let (v, notes) = read("", &head, r#"<p region="r" begin="0s" end="1s" tts:textAlign="center">x</p>"#);
        (v[0].3.find("position").map(|x| (x.v[0], x.v[1])), notes)
    };
    for (p, want) in [
        ("center top 10%", (0.5, 0.08)),
        ("top 10% center", (0.5, 0.08)),
        ("center bottom 10%", (0.5, 0.72)),
        ("left 10% center", (0.26, 0.4)),
        ("center left 10%", (0.26, 0.4)),
        ("right 10% top", (0.74, 0.0)),
        ("right top 10%", (0.8, 0.08)),
        ("left 25% top 50%", (0.35, 0.4)),
        ("top 50% left 25%", (0.35, 0.4)),
        ("right 25% bottom 50%", (0.65, 0.4)),
        ("left 192px top 108px", (0.3, 0.1)),
        ("right 192px bottom 108px", (0.7, 0.7)),
        ("bottom 2c right 10%", (0.74, 0.8 - 2.0 / 24.0)),
    ] {
        let (at, notes) = place(p);
        let at = at.unwrap_or_else(|| panic!("{p}: no place"));
        assert!((at.0 - want.0).abs() < 1e-4 && (at.1 - want.1).abs() < 1e-4, "{p}: {at:?}, not {want:?}");
        assert!(notes.is_empty(), "{p}: {notes:?}");
    }
    for p in ["left 10% right 10%", "top 10% bottom", "10% top center", "center center top", "left 10% top 10% 5%", "somewhere", "center 10% top", "left ten top 10%"] {
        let (at, notes) = place(p);
        assert!(at.is_none() && notes.iter().any(|n| n.contains("positions of regions")), "{p}: {at:?} {notes:?}");
    }
}
