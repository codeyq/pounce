//! Text and similarity on real Vision requests, with pictures made by ffmpeg and the portrait renderer.
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::apple;
use pn_vision::frames::Picture;
use pn_vision::search::*;
use pn_vision::text::*;
use std::io::Write;
use std::process::{Command, Stdio};

/// A picture made by a lavfi graph; None when ffmpeg is missing.
fn lavfi(w: u32, h: u32, graph: &str) -> Option<Picture> {
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", graph, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Some(Picture::from_rgb(w, h, &o.stdout))
}
/// The picture after a strong JPEG compression at 3/4 size; None when ffmpeg is missing.
fn reencoded(p: &Picture) -> Option<Picture> {
    let run = |args: &[&str], input: &[u8]| -> Option<Vec<u8>> {
        let mut c =
            Command::new("ffmpeg").args(["-v", "error"]).args(args).arg("-").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let mut pipe = c.stdin.take()?;
        let data = input.to_vec();
        let feed = std::thread::spawn(move || pipe.write_all(&data));
        let o = c.wait_with_output().ok()?;
        let _ = feed.join();
        o.status.success().then_some(o.stdout)
    };
    let (w, h) = (p.w * 3 / 4, p.h * 3 / 4);
    let (size, small) = (format!("{}x{}", p.w, p.h), format!("scale={w}:{h}"));
    let jpeg = run(
        &["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-i", "-", "-vf", &small, "-c:v", "mjpeg", "-q:v", "9", "-f", "image2pipe"],
        &p.rgb(),
    )?;
    let rgb = run(&["-f", "mjpeg", "-i", "-", "-f", "rawvideo", "-pix_fmt", "rgb24"], &jpeg)?;
    Some(Picture::from_rgb(w, h, &rgb))
}
const LATIN: &str = "/System/Library/Fonts/Supplemental/Arial Bold.ttf";
const HAN: &str = "/System/Library/Fonts/Hiragino Sans GB.ttc";
#[test]
fn reads_latin_and_chinese() {
    let g = format!(
        "gradients=s=1280x720:c0=0x202838:c1=0x556070:n=2:d=1,drawtext=fontfile='{LATIN}':text='Sailimu Lake 2071 m':fontsize=64:fontcolor=white:x=90:y=120,drawtext=fontfile='{HAN}':text='新疆赛里木湖':fontsize=72:fontcolor=0xffe0a0:x=90:y=420"
    );
    let Some(p) = lavfi(1280, 720, &g) else { return };
    let v = apple::text(&p, &LANGUAGES, true, None).unwrap();
    println!("{:?}", v.iter().map(|l| (&l.text, l.confidence, l.bounds)).collect::<Vec<_>>());
    let best = |want: &str| v.iter().max_by(|a, b| likeness(&a.text, want).total_cmp(&likeness(&b.text, want))).unwrap();
    assert!(likeness(&best("Sailimu Lake 2071 m").text, "Sailimu Lake 2071 m") > 0.95);
    let zh = best("新疆赛里木湖");
    assert!(likeness(&zh.text, "新疆赛里木湖") > 0.8, "{}", zh.text);
    // boxes are where the text was drawn
    assert!((zh.bounds.x - 90.0 / 1280.0).abs() < 0.02 && (zh.bounds.center()[1] - 456.0 / 720.0).abs() < 0.03, "{:?}", zh.bounds);
    // a region restricts the search, boxes stay in picture coordinates
    let r = apple::text(&p, &LANGUAGES, true, Some(&pn_vision::geom::Box2::new(0.0, 0.5, 1.0, 0.5))).unwrap();
    assert!(r.iter().all(|l| l.bounds.y > 0.5) && r.iter().any(|l| likeness(&l.text, "新疆赛里木湖") > 0.8));
}
#[test]
fn reads_a_slate() {
    let t = |s: &str, x: u32, y: u32, size: u32| {
        format!(",drawtext=fontfile='{LATIN}':text='{s}':fontsize={size}:fontcolor=0x101010:x={x}:y={y}")
    };
    let g = format!(
        "color=c=0xf2f2ee:s=1280x720{}{}{}{}{}{}{}",
        t("PRODUCTION  POUNCE", 80, 60, 56),
        t("ROLL", 90, 200, 40),
        t("SCENE", 480, 200, 40),
        t("TAKE", 900, 200, 40),
        t("A012", 90, 260, 96),
        t("24B", 480, 260, 96),
        t("7", 910, 260, 96)
    );
    let Some(p) = lavfi(1280, 720, &g) else { return };
    let lines = apple::text(&p, &["en-US"], true, None).unwrap();
    let s = slate(12, &lines).unwrap_or_else(|| panic!("{:?}", lines.iter().map(|l| &l.text).collect::<Vec<_>>()));
    assert_eq!((s.roll.as_str(), s.scene.as_str(), s.take.as_str(), s.frame), ("A012", "24B", "7", 12));
    assert!(s.production.contains("POUNCE") && s.confidence > 0.6);
}
#[test]
fn similar_pictures_are_close_and_copies_are_duplicates() {
    let one = |id: usize, x: f32, light: f32| portrait(512, 288, &[Place { who: Person::cast(id), head: [x, 0.42], size: 0.2 }], light);
    let pics = [one(0, 0.40, 1.0), one(0, 0.60, 0.9), one(2, 0.45, 1.0), one(2, 0.55, 1.1)];
    let mut e: Vec<Entry> = pics.iter().enumerate().map(|(i, p)| describe(1, i as i64, p, true).unwrap()).collect();
    if let Some(p) = lavfi(512, 288, "mandelbrot=s=512x288:start_scale=0.8") {
        e.push(describe(2, 0, &p, true).unwrap());
    }
    // a re-encoded, smaller copy of the first picture
    let Some(copy) = reencoded(&pics[0]) else { return };
    e.push(describe(3, 0, &copy, false).unwrap());
    let last = e.len() - 1;
    println!("{:?}", (1..e.len()).map(|j| similarity(&e[0], &e[j])).collect::<Vec<_>>());
    assert_eq!(duplicates(&e), vec![vec![0, last]]);
    if e.len() == 6 {
        assert!((1..4).all(|j| similarity(&e[0], &e[j]) > similarity(&e[0], &e[4])), "a fractal is less alike than any portrait");
    }
}
