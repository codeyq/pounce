//! ai-slate: rendered slates are read (95 of 100 fields and more), and the clap is found in the picture to the frame, whoever moves around it.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
#[path = "common/slate.rs"]
mod slates;
use slates::{back, people, scene, take};
use pn_vision::clap;
use pn_vision::frames::{Ctl, Picture};
use pn_vision::text::*;
use std::process::Command;

const FONTS: [&str; 4] = [
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
    "/System/Library/Fonts/Supplemental/Verdana Bold.ttf",
];
const HAN: &str = "/System/Library/Fonts/Hiragino Sans GB.ttc";
fn reel(frames: Vec<Picture>) -> std::sync::Arc<dyn pn_media::VideoSource> {
    let (w, h, n) = (frames[0].w, frames[0].h, frames.len() as i64);
    common::Reel::bgra(w, h, n, move |i, x, y| {
        let o = (y * w as usize + x) * 4;
        let b = &frames[i as usize].bgra;
        [b[o + 2], b[o + 1], b[o]]
    })
    .shared()
}
fn lavfi(w: u32, h: u32, graph: &str) -> Option<Picture> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", graph, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Some(Picture::from_rgb(w, h, &o.stdout))
}
fn text(font: &str, s: &str, x: u32, y: u32, size: u32, dark: bool) -> String {
    format!(",drawtext=fontfile='{font}':text='{}':fontsize={size}:fontcolor={}:x={x}:y={y}", s.replace(':', "\\:"), if dark { "0x101010" } else { "0xf4f4f0" })
}
/// Forty slates: five layouts, white boards and black ones, four fonts, Chinese labels, other numbers on each.
#[test]
fn slates_are_read() {
    let (mut good, mut all) = (0, 0);
    for n in 0..40u32 {
        let (roll, scene, take) = (format!("{}{:03}", ["A", "B", "C"][n as usize % 3], 1 + n * 7 % 90), format!("{}{}", 1 + n * 13 % 140, ["", "A", "B", "C"][n as usize % 4]), format!("{}", 1 + n * 5 % 17));
        let (dark, f) = (n % 2 == 0, FONTS[n as usize / 5 % 4]);
        let t = |s: &str, x, y, size| text(f, s, x, y, size, dark);
        let h = |s: &str, x, y, size| text(HAN, s, x, y, size, dark);
        let ground = if dark { "0xf2f2ee" } else { "0x15181c" };
        let body = match n % 5 {
            // labels over their values
            0 => t("ROLL", 90, 200, 40) + &t("SCENE", 480, 200, 40) + &t("TAKE", 900, 200, 40) + &t(&roll, 90, 260, 96) + &t(&scene, 480, 260, 96) + &t(&take, 910, 260, 96),
            // in one line each
            1 => t(&format!("ROLL: {roll}"), 120, 120, 72) + &t(&format!("SCENE: {scene}"), 120, 260, 72) + &t(&format!("TAKE: {take}"), 120, 400, 72),
            // labels on the left, values on the right
            2 => t("ROLL", 120, 130, 60) + &t(&roll, 480, 120, 80) + &t("SCENE", 120, 280, 60) + &t(&scene, 480, 270, 80) + &t("TAKE", 120, 430, 60) + &t(&take, 480, 420, 80),
            // Chinese, written into the board
            3 => h(&format!("卷号：{roll}"), 120, 120, 70) + &h(&format!("场次：{scene}"), 120, 260, 70) + &h(&format!("次数：{take}"), 120, 400, 70),
            // with everything else that stands on one
            _ => t("PRODUCTION: THE LAST LIGHT", 80, 60, 48) + &t("DIRECTOR: L. WEI", 80, 560, 40) + &t("DATE: 2026-12-04", 700, 560, 40) + &t("ROLL", 90, 200, 40) + &t("SCENE", 480, 200, 40) + &t("TAKE", 900, 200, 40) + &t(&roll, 90, 260, 96) + &t(&scene, 480, 260, 96) + &t(&take, 910, 260, 96),
        };
        let Some(p) = lavfi(1280, 720, &format!("color=c={ground}:s=1280x720{body}")) else { return };
        let s = slate_in(0, &p, &LANGUAGES).unwrap().unwrap_or_default();
        let hits = [(&s.roll, &roll), (&s.scene, &scene), (&s.take, &take)].iter().filter(|x| x.0 == x.1).count();
        if hits < 3 {
            println!("{n}: {roll} {scene} {take} was read as {} {} {}", s.roll, s.scene, s.take);
        }
        (good, all) = (good + hits, all + 3);
        // (a number of one digit, under its label by itself)
        assert!(n % 5 != 0 || take.len() > 1 || s.take == take, "{n}: take {take} was read as '{}'", s.take);
    }
    println!("{good} of {all} fields");
    assert!(good * 100 >= all * 95, "{good} of {all}");
}
#[test]
fn the_clap_is_found_to_the_frame() {
    let f = FONTS[0];
    let Some(board) = lavfi(460, 200, &format!("color=c=0xf2f2ee:s=460x200{}{}{}", text(f, "SCENE 24B", 20, 14, 48, true), text(f, "TAKE 7", 20, 76, 48, true), text(f, "ROLL A012", 20, 138, 48, true))) else { return };
    for (n, (at, closing, shake, busy)) in [(60, 3, 0.0, false), (55, 2, 2.5, false), (66, 3, 1.5, true), (50, 4, 4.0, true), (57, 3, 14.0, true)].into_iter().enumerate() {
        let pics = take(&board, at, closing, shake, busy);
        // it is read when it stands still with closed sticks
        let lines = pn_vision::apple::text(&pics[at + 6], &["en-US"], true, None).unwrap();
        let s = slate(at as i64 + 6, &lines).unwrap_or_else(|| panic!("{:?}", lines.iter().map(|l| &l.text).collect::<Vec<_>>()));
        assert!((s.bounds.x - 450.0 / 960.0).abs() < 0.03 && (s.bounds.y - 264.0 / 540.0).abs() < 0.04, "{:?}", s.bounds);
        let src = reel(pics);
        let c = clap::find(&src, &s, 0, 99, &Ctl::NONE).unwrap();
        println!("{n}: {at} {c:?}");
        let c = c.expect("a clap");
        assert!((c.frame - at as i64).abs() <= 1, "{n}: {at}, {c:?}");
    }
    // sticks that never close, and a slate that is only held there
    let backs = people(true);
    let still: Vec<Picture> = (0..60).map(|i| scene(&board, back(&backs, i), 0.0, [2.0 * (i as f32 * 0.2).sin(), 0.0], 0.0)).collect();
    let lines = pn_vision::apple::text(&still[10], &["en-US"], true, None).unwrap();
    let s = slate(10, &lines).unwrap();
    assert_eq!(clap::find(&reel(still), &s, 0, 59, &Ctl::NONE).unwrap(), None);
}
