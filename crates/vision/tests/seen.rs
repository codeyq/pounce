//! ai-ocr-objects: text in pictures is read as it is written (characters that are wrong: at most 3 in 100), boxes lie on it and on things (intersection over union 0.8
//! and more), also while they move.
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use pn_vision::search::*;
use pn_vision::text::*;
use std::process::Command;

/// A picture made by a lavfi graph; None when ffmpeg is missing.
fn lavfi(w: u32, h: u32, graph: &str) -> Option<Picture> {
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", graph, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    Some(Picture::from_rgb(w, h, &o.stdout))
}
const LATIN: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";
const BOLD: &str = "/System/Library/Fonts/Supplemental/Arial Bold.ttf";
const HAN: &str = "/System/Library/Fonts/Hiragino Sans GB.ttc";
const KANA: &str = "/System/Library/Fonts/ヒラギノ角ゴシック W4.ttc";
const HANGUL: &str = "/System/Library/Fonts/AppleSDGothicNeo.ttc";
/// (languages, font, lines)
const SIGNS: &[(&[&str], &str, &[&str])] = &[
    (&LANGUAGES, LATIN, &["Emergency exit", "Platform 9 towards London", "Open daily from 10 to 18", "Please do not touch the artworks", "Gate B42 boarding at 17.35"]),
    (&LANGUAGES, BOLD, &["SAILIMU LAKE 2071 m", "NO PARKING", "SPEED LIMIT 60", "COFFEE AND CAKE", "RIVERSIDE THEATRE"]),
    (&LANGUAGES, HAN, &["新疆赛里木湖国家湿地公园", "禁止停车", "前方学校减速慢行", "开往北京南的列车", "欢迎光临请勿吸烟"]),
    (&["ja-JP"], KANA, &["東京駅の出口はこちら", "本日は休業です", "ご自由にお取りください"]),
    (&["ko-KR"], HANGUL, &["서울역 나가는 곳", "주차 금지 구역입니다", "오늘은 쉽니다"]),
    (&["fr-FR"], LATIN, &["Sortie de secours", "Défense de fumer à l'intérieur", "Bibliothèque municipale"]),
    (&["de-DE"], LATIN, &["Ausgang zur Straße", "Bitte nicht betreten", "Geöffnet von März bis Oktober"]),
];
fn letters(s: &str) -> Vec<char> {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
fn wrong(a: &str, b: &str) -> usize {
    let (a, b) = (letters(a), letters(b));
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diag = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let v = (row[j] + 1).min(row[j - 1] + 1).min(diag + (a[i - 1] != b[j - 1]) as usize);
            diag = row[j];
            row[j] = v;
        }
    }
    row[b.len()]
}
/// Where the text is: every pixel that is not the plain ground.
fn ink(p: &Picture, y: std::ops::Range<u32>) -> Box2 {
    let (w, h) = (p.w as usize, p.h as usize);
    let ground = [p.bgra[0], p.bgra[1], p.bgra[2]];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for yy in y.start as usize..(y.end as usize).min(h) {
        for x in 0..w {
            let i = (yy * w + x) * 4;
            if (0..3).any(|k| (p.bgra[i + k] as i32 - ground[k] as i32).abs() > 60) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(yy), x1.max(x + 1), y1.max(yy + 1));
            }
        }
    }
    Box2::new(x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 - x0) as f32 / w as f32, (y1 - y0) as f32 / h as f32)
}
#[test]
fn text_is_read_as_it_is_written_and_its_box_lies_on_it() {
    let (mut bad, mut all, mut boxes) = (0, 0, vec![]);
    for (languages, font, signs) in SIGNS {
        assert!(std::path::Path::new(font).exists(), "{font}");
        let mut g = "color=c=0x24405c:s=1920x1080".to_string();
        for (i, l) in signs.iter().enumerate() {
            let l = l.replace('\'', "’");
            g += &format!(",drawtext=fontfile='{font}':text='{l}':fontsize={}:fontcolor=white:x={}:y={}", 56 + 8 * (i % 3), 120 + 90 * i, 60 + 200 * i);
        }
        let Some(p) = lavfi(1920, 1080, &g) else { return };
        let read = lines(&p, languages).unwrap();
        for (i, l) in signs.iter().enumerate() {
            let want = l.replace('\'', "’");
            let truth = ink(&p, 40 + 200 * i as u32..200 + 200 * i as u32);
            // (one line may come in pieces)
            let mut here: Vec<_> = read.iter().filter(|r| r.bounds.iou(&truth) > 0.0).collect();
            here.sort_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x));
            let got: String = here.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" ").replace('\'', "’");
            let n = wrong(&want, &got);
            let b = here.iter().map(|r| r.bounds).reduce(|a, b| a.union(&b)).unwrap_or_default();
            if n > 0 || b.iou(&truth) < 0.8 {
                println!("'{want}' was read as '{got}', {n} wrong, IoU {:.2}", b.iou(&truth))
            }
            (bad, all) = (bad + n, all + letters(&want).len());
            boxes.push(b.iou(&truth));
        }
    }
    boxes.sort_by(f32::total_cmp);
    let (cer, mean) = (bad as f64 / all as f64, boxes.iter().sum::<f32>() / boxes.len() as f32);
    println!("{all} characters, {:.2} % wrong; IoU {mean:.3}, least {:.3}", cer * 100.0, boxes[0]);
    assert!(all > 300 && cer <= 0.03, "{cer}");
    assert!(boxes[0] >= 0.8, "{boxes:?}");
}
/// Things: their boxes lie on them, and what moves is one thing.
#[test]
fn the_box_of_a_thing_lies_on_it_while_it_moves() {
    let empty = portrait(960, 540, &[], 1.0);
    let at = |i: usize| [0.3 + 0.03 * i as f32, 0.42];
    let mut b = ThingBuilder::default();
    let mut truth = vec![];
    for i in 0..8 {
        let p = portrait(960, 540, &[Place { who: Person::cast(1), head: at(i), size: 0.16 }], 1.0);
        let (mut x0, mut y0, mut x1, mut y1) = (960, 540, 0, 0);
        for k in 0..960 * 540 {
            if (0..3).any(|c| (p.bgra[k * 4 + c] as i32 - empty.bgra[k * 4 + c] as i32).abs() > 12) {
                (x0, y0, x1, y1) = (x0.min(k % 960), y0.min(k / 960), x1.max(k % 960 + 1), y1.max(k / 960 + 1));
            }
        }
        truth.push(Box2::new(x0 as f32 / 960.0, y0 as f32 / 540.0, (x1 - x0) as f32 / 960.0, (y1 - y0) as f32 / 540.0));
        b.add(i as i64 * 12, &things(&p).unwrap());
    }
    let v = b.finish();
    println!("{v:?}");
    // the one that is there all the time lies on it in every picture
    let s = v.iter().find(|s| (s.first, s.last) == (0, 84)).expect("a thing over all of them");
    for (i, t) in truth.iter().enumerate() {
        let f = i as i64 * 12;
        let k = s.places.partition_point(|p| p.0 <= f);
        let q = match (s.places.get(k.wrapping_sub(1)), s.places.get(k)) {
            (Some(a), Some(b)) => a.1.lerp(&b.1, (f - a.0) as f32 / (b.0 - a.0) as f32),
            (Some(a), None) | (None, Some(a)) => a.1,
            _ => unreachable!(),
        };
        println!("{i}: {:.2}", q.iou(t));
        assert!(q.iou(t) >= 0.8, "{i}: {q:?}, {t:?}");
    }
}
/// Where somebody looks: the head turned and the eyes turned in it are one direction, and eyes that stay on the camera while the head turns are none.
#[test]
fn the_eye_line_is_of_head_and_eyes_together() {
    let g = |yaw: f32, pitch: f32, look: f32| {
        let p = portrait(1280, 720, &[Place { who: Person { yaw, pitch, look, ..Person::cast(1) }, head: [0.5, 0.45], size: 0.3 }], 1.0);
        let f = pn_vision::apple::faces(&p, true, false).unwrap();
        let x = f.first().map(|f| (f.yaw, f.pitch, pn_vision::faces::gaze(&p, f)));
        println!("{yaw:.2} {pitch:.2} {look:.1}: {x:?}");
        x.and_then(|x| x.2).expect("a gaze")
    };
    let still = g(0.0, 0.0, 0.0);
    let (left, right) = (g(0.0, 0.0, -1.0)[0] - still[0], g(0.0, 0.0, 1.0)[0] - still[0]);
    assert!(left < -0.3 && right > 0.3, "{left} {right}");
    // a head that turns takes the eyes along (to the right of the picture, where more is); eyes that look back to the camera take it back
    let (a, b) = (g(-0.35, 0.0, 0.0)[0] - still[0], g(0.35, 0.0, 0.0)[0] - still[0]);
    assert!(a < -0.2 && b > 0.2, "{a} {b}");
    let back = g(0.35, 0.0, -1.0)[0] - still[0];
    assert!(back < 0.85 * b, "{b} {back}");
    // up is up
    let (down, up) = (g(0.0, -0.25, 0.0)[1] - still[1], g(0.0, 0.25, 0.0)[1] - still[1]);
    assert!(up > 0.1 && down < -0.1, "{down} {up}");
}
