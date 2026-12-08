mod common;
use common::*;
use pn_base::*;
use pn_interchange::subtitle::{self, Cue, CueList};
use pn_interchange::*;
use pn_model::*;

const WRITTEN: [Format; 10] = [Format::Srt, Format::Vtt, Format::Ass, Format::Ttml, Format::Itt, Format::Imsc, Format::EbuTt, Format::EbuTtD, Format::Sbv, Format::Lrc];
fn ms(t: i64) -> Time {
    Time::from_scale(t, 1000)
}
fn parse(text: &str, f: Format) -> (CueList, Vec<Warning>) {
    subtitle::parse(text.as_bytes(), f, &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}\n{text}"))
}
fn cues(l: &CueList) -> Vec<(i64, i64, &str)> {
    l.cues.iter().map(|c| (c.start.to_scale(1000), c.end.to_scale(1000), c.text.as_str())).collect()
}
/// As the renderer layers it: the built-in caption look underneath.
fn shown(s: &ParamSet, id: &str) -> [f32; 4] {
    let preset = schemas::TITLE_PRESETS.iter().find(|p| p.id == "subtitle").unwrap();
    let values: serde_json::Map<String, serde_json::Value> = serde_json::from_str(preset.json).unwrap();
    let mut look = ParamSet::default();
    values.iter().for_each(|(k, v)| look.set_json(schemas::title(), k, v, None).unwrap());
    look.merge(s);
    look.value(schemas::title(), id, Time::ZERO)
}
fn float(s: &ParamSet, id: &str) -> f32 {
    shown(s, id)[0]
}
fn color(s: &ParamSet) -> [f32; 4] {
    shown(s, "color")
}
fn has(w: &[Warning], what: &str) -> bool {
    w.iter().any(|w| w.what.contains(what))
}

fn timeline(rate: FrameRate) -> (Project, Id) {
    let mut p = Project { default_rate: rate, ..Default::default() };
    let id = p.add_sequence(Sequence { rate, width: 1920, height: 1080, ..Default::default() });
    (p, id)
}
const TEXTS: [&str; 9] =
    ["Hello", "两行\n字幕", "a < b & c > d", "\"quotes\" it's", "é ñ 😀", "- What?\n- 42", "back\\slash {brace}", "1", "x  y"];
fn random(rng: &mut Rng, rate: FrameRate, styled: bool) -> CueList {
    let s = schemas::title();
    let mut at = 0;
    let mut list = CueList { rate, ..Default::default() };
    for _ in 0..rng.range(1, 12) {
        at += rng.range(0, 50);
        let n = rng.range(6, 90);
        let mut c = Cue { start: rate.from_frame(at), end: rate.from_frame(at + n), text: rng.pick(&TEXTS).into(), ..Default::default() };
        if styled {
            if rng.chance(30) {
                c.style.set_f(s, "italic", 1.0).unwrap();
            }
            if rng.chance(30) {
                c.style.set_f(s, "weight", 700.0).unwrap();
            }
            if rng.chance(30) {
                c.style.set(s, "color", rng.pick(&[[1.0, 1.0, 0.0, 1.0], [0.2, 0.4, 0.6, 1.0]]), None).unwrap();
            }
        }
        at += n;
        list.cues.push(c);
    }
    list
}
/// Frames, text and the named parameters of what is on the first new subtitle track.
fn back(p: &mut Project, bytes: &[u8], f: Format, ids: &[&str]) -> Vec<(i64, i64, String, Vec<[f32; 4]>)> {
    let r =
        import(p, bytes, f.id(), &ImportOptions::default()).unwrap_or_else(|e| panic!("{f:?}: {e:#}\n{}", String::from_utf8_lossy(bytes)));
    check(p);
    assert_eq!(r.tracks.len(), 1, "{f:?}: {:?}", r.warnings);
    let s = p.seq(r.sequences[0]).unwrap();
    let t = s.track(r.tracks[0]).unwrap();
    let look = |c: &Clip| {
        let mut l = t.style.clone();
        l.merge(&c.gen_params);
        ids.iter().map(|id| shown(&l, id)).collect()
    };
    t.clips
        .iter()
        .map(|c| (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()), c.gen_params.text("text").to_string(), look(c)))
        .collect()
}
#[test]
fn every_format_keeps_frames_text_and_style() {
    for f in WRITTEN {
        let ids: &[&str] = match f {
            Format::Srt | Format::Vtt | Format::Ass | Format::Ttml | Format::Itt | Format::Imsc | Format::EbuTt | Format::EbuTtD => &["italic", "weight", "color"],
            _ => &[],
        };
        for seed in seeds(80) {
            let mut rng = Rng(seed);
            let rate = rng.pick(&RATES);
            let list = random(&mut rng, rate, !ids.is_empty());
            let (mut p, id) = timeline(rate);
            subtitle::to_track(&mut p, id, &list, "", Time::ZERO, None).unwrap();
            let (files, _) = export(&p, id, f, &ExportOptions::default()).unwrap();
            let mut got = back(&mut p, &files[0].1, f, ids);
            let mut want: Vec<_> = list
                .cues
                .iter()
                .map(|c| {
                    (
                        rate.to_frame_round(c.start),
                        rate.to_frame_round(c.end),
                        c.text.clone(),
                        ids.iter().map(|i| shown(&c.style, i)).collect::<Vec<_>>(),
                    )
                })
                .collect();
            if f == Format::Lrc {
                want.iter_mut().for_each(|w| w.2 = w.2.replace('\n', " "));
            }
            // colors have eight bits
            for x in want.iter_mut().chain(&mut got).flat_map(|w| &mut w.3) {
                *x = x.map(|v| (v * 255.0).round());
            }
            assert_eq!(got, want, "{f:?} seed {seed} {rate}\n{}", String::from_utf8_lossy(&files[0].1));
        }
    }
}
#[test]
fn frames_are_exact_in_every_rate() {
    for f in WRITTEN {
        for rate in RATES {
            // five hours in, one caption per frame
            let start = 5 * 3600 * rate.nominal();
            let cue = |n: i64| Cue {
                start: rate.from_frame(start + n),
                end: rate.from_frame(start + n + 1),
                text: format!("f{n}"),
                ..Default::default()
            };
            let list = CueList { cues: (0..400).map(cue).collect(), rate, ..Default::default() };
            let (bytes, _) = subtitle::write(&list, f, &ExportOptions::default()).unwrap();
            let o = ImportOptions { rate: Some(rate), ..Default::default() };
            let (got, _) = subtitle::parse(&bytes, f, &o).unwrap();
            let frames: Vec<i64> = got.cues.iter().map(|c| rate.to_frame_round(c.start) - start).collect();
            assert_eq!(frames, (0..400).collect::<Vec<_>>(), "{f:?} {rate}");
            assert!(got.cues.iter().all(|c| rate.to_frame_round(c.end) - rate.to_frame_round(c.start) == 1), "{f:?} {rate}");
        }
    }
}
#[test]
fn subrip_as_found() {
    let text = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500 X1:10 X2:20 Y1:1 Y2:2\r\n<i>Hello</i>\r\n\r\n2\r\n0:00:03.000 --> 0:00:04.000\r\n<font color=\"#ff0000\" face='Arial'>red</font>\r\n\r\nafter an empty line\r\n\r\n3\r\n00:00:05,000 --> 00:00:06,000\r\n{\\an8}<b>top</b> 1 < 2 <3\r\n\r\n\r\n4\r\nbad --> times\r\nx\r\n\r\n5\r\n00:00:09,000 --> 00:00:08,000\r\nbackwards\r\n\r\n6\r\n00:00:10,000 --> 00:00:11,000\r\n\r\n7\r\n00:00:12,000 --> 00:00:13,000\r\n2026";
    let (l, w) = parse(text, Format::Srt);
    assert_eq!(
        cues(&l),
        [(1000, 2500, "Hello"), (3000, 4000, "red\n\nafter an empty line"), (5000, 6000, "top 1 < 2 <3"), (12000, 13000, "2026")]
    );
    assert_eq!((float(&l.cues[0].style, "italic"), float(&l.cues[2].style, "valign")), (1.0, 0.0));
    assert!(l.cues[1].style.is_default("color"), "only a part is red");
    for what in ["coordinates", "not times", "end before", "without text"] {
        assert!(has(&w, what), "{what}: {w:?}");
    }
    // no numbers, no empty lines, old Mac line ends
    let (l, _) = parse("00:01 --> 00:02\rone\r00:03 --> 00:04\rtwo", Format::Srt);
    assert_eq!(cues(&l), [(1000, 2000, "one"), (3000, 4000, "two")]);
}
#[test]
fn encodings() {
    let gbk = b"1\r\n00:00:01,000 --> 00:00:02,000\r\n\xce\xd2\xc3\xc7\xd2\xbb\xc6\xf0\xc8\xa5\xc8\xfc\xc0\xef\xc4\xbe\xba\xfe\xa1\xa3\r\n";
    let (l, w) = subtitle::parse(gbk, Format::Srt, &ImportOptions::default()).unwrap();
    assert_eq!(l.cues[0].text, "我们一起去赛里木湖。");
    assert!(w.iter().any(|w| w.outcome == Outcome::Assumed && w.first == "GB18030, 99 %"), "{w:?}");
    let utf8 = "1\n00:00:01,000 --> 00:00:02,000\n我们一起去赛里木湖。\n";
    for e in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
        let (bytes, _) = subtitle::write(&l, Format::Srt, &ExportOptions { encoding: e, ..Default::default() }).unwrap();
        let (again, w) = subtitle::parse(&bytes, Format::Srt, &ImportOptions::default()).unwrap();
        assert_eq!((cues(&again), w.len()), (cues(&l), 0), "{e:?}");
    }
    assert_eq!(cues(&parse(utf8, Format::Srt).0), cues(&l));
    assert!(subtitle::write(&l, Format::Srt, &ExportOptions { encoding: Encoding::Gb18030, ..Default::default() }).is_err());
    // Shift JIS and EUC-KR are not taken for it
    let sjis = b"1\n00:00:01,000 --> 00:00:02,000\n\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd\x90\xa2\x8a\x45\n";
    let (l, w) = subtitle::parse(sjis, Format::Srt, &ImportOptions::default()).unwrap();
    assert!(l.cues[0].text == "こんにちは世界" && w.iter().any(|w| w.first.starts_with("Shift JIS, 9")), "{w:?}");
    let kr = b"1\n00:00:01,000 --> 00:00:02,000\n\xb1\xd7\xb4\xc2 \xbe\xc6\xb9\xab \xb8\xbb\xb5\xb5 \xc7\xcf\xc1\xf6 \xbe\xca\xbe\xd2\xb4\xd9.\n";
    let (l, w) = subtitle::parse(kr, Format::Srt, &ImportOptions::default()).unwrap();
    assert!(l.cues[0].text == "그는 아무 말도 하지 않았다." && w.iter().any(|w| w.first.starts_with("EUC-KR, 9")), "{w:?}");
    // what is said of it counts
    let (l, w) = subtitle::parse(kr, Format::Srt, &ImportOptions { encoding: Some(Encoding::Gb18030), ..Default::default() }).unwrap();
    assert!(l.cues[0].text != "그는 아무 말도 하지 않았다." && w.is_empty(), "{w:?}");
    assert!(subtitle::parse(b"1\n00:00:01,000 --> 00:00:02,000\n\xb1\n", Format::Srt, &ImportOptions { encoding: Some(Encoding::EucKr), ..Default::default() }).unwrap_err().to_string().contains("not valid EUC-KR at byte 32"));
}
/// Some writers leave the empty lines out: the number above a time is the next caption's, not text; where captions have no numbers it is text.
#[test]
fn captions_without_empty_lines_between() {
    let (l, w) = parse("1\n00:00:01,000 --> 00:00:02,000\none\ntwo\n2\n00:00:03,000 --> 00:00:04,000\n1984\n3\n00:00:05,000 --> 00:00:06,000\nthree\n4\n", Format::Srt);
    assert_eq!(cues(&l), [(1000, 2000, "one\ntwo"), (3000, 4000, "1984"), (5000, 6000, "three\n4")]);
    assert!(w.is_empty(), "{w:?}");
    let (l, _) = parse("00:00:01,000 --> 00:00:02,000\none\n42\n00:00:03,000 --> 00:00:04,000\ntwo", Format::Srt);
    assert_eq!(cues(&l), [(1000, 2000, "one\n42"), (3000, 4000, "two")]);
}
#[test]
fn webvtt_as_found() {
    let text = "WEBVTT - My title\nKind: captions\nLanguage: zh\n\nNOTE a comment\nover lines\n\nSTYLE\n::cue { color: yellow; font-style: italic }\n::cue(.loud) { font-weight: bold; color: #f00 }\n\nREGION\nid:x\n\nintro\n00:01.000 --> 00:02.000 line:10%,start position:20% align:left size:50%\n<v Mary Jo><c.loud>Hi &amp; bye</c>\n\n00:00:03.000 --> 00:00:04.000\n<c.lime>green</c> <00:00:03.500>later\n\n1:00:00.000 --> 1:00:01.000 line:-2 vertical:rl\n<ruby>漢<rt>kan</rt></ruby> &lt;b&gt; <unknown>x</unknown>\n";
    let (l, w) = parse(text, Format::Vtt);
    assert_eq!((l.title.as_str(), l.language.as_str()), ("My title", "zh"));
    assert_eq!(cues(&l), [(1000, 2000, "Hi & bye"), (3000, 4000, "green later"), (3_600_000, 3_601_000, "漢 <b> x")]);
    assert_eq!((color(&l.style), float(&l.style, "italic")), ([1.0, 1.0, 0.0, 1.0], 1.0));
    let c = &l.cues[0];
    assert_eq!(
        (c.speaker.as_str(), float(&c.style, "weight"), color(&c.style), float(&c.style, "align"), float(&c.style, "valign")),
        ("Mary Jo", 700.0, [1.0, 0.0, 0.0, 1.0], 0.0, 0.0)
    );
    let p = shown(&c.style, "position");
    assert_eq!((p[0], p[1]), (0.2, 0.1));
    for what in ["regions", "'size'", "times inside", "counted in lines", "'vertical'", "ruby"] {
        assert!(has(&w, what), "{what}: {w:?}");
    }
    // places and speakers come back
    let (bytes, _) = subtitle::write(&l, Format::Vtt, &ExportOptions::default()).unwrap();
    let (again, _) = subtitle::parse(&bytes, Format::Vtt, &ImportOptions::default()).unwrap();
    assert_eq!(
        (again.cues[0].speaker.as_str(), shown(&again.cues[0].style, "position"), color(&again.style)),
        ("Mary Jo", p, color(&l.style))
    );
    assert!(subtitle::parse(b"1\n00:00 --> 00:01\nx", Format::Vtt, &ImportOptions::default()).is_err());
}
#[test]
fn ass_as_found() {
    let text = "[Script Info]\nTitle: Show\nScriptType: v4.00+\nPlayResX: 1280\nPlayResY: 720\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,PingFang SC,48,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,0,2,64,64,36,1\nStyle: Sign,Arial,36,&H0000FFFF,&H000000FF,&H00112233,&H00000000,0,-1,0,0,100,100,0,5,3,4,0,8,10,10,20,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nComment: 0,0:00:00.00,0:00:01.00,Default,,0,0,0,,not shown\nDialogue: 0,0:00:01.00,0:00:02.50,Default,Anna,0,0,0,,Hello, world\\Nsecond\\hline\nDialogue: 0,0:00:03.00,0:00:04.00,Sign,,0,0,0,,{\\pos(640,180)\\fad(200,500)\\k20}SIGN\nDialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,{\\i1}all{\\i0}{\\i1} italic{\\c&H0000FF&}\nDialogue: 0,0:00:07.00,0:00:08.00,Default,,0,0,0,,{\\an9\\b0\\fs24}thin\nDialogue: 0,0:00:09.00,0:00:10.00,Default,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}\nDialogue: 0,0:00:11.00,0:00:12.00,Default,,0,0,0,,keep \\{this\\} {unfinished\n";
    let (l, w) = parse(text, Format::Ass);
    assert_eq!(
        cues(&l),
        [
            (1000, 2500, "Hello, world\nsecond\u{a0}line"),
            (3000, 4000, "SIGN"),
            (5000, 6000, "all italic"),
            (7000, 8000, "thin"),
            (11000, 12000, "keep {this} {unfinished")
        ]
    );
    let s = &l.style;
    assert_eq!(
        (s.text("font"), float(s, "size"), float(s, "weight"), float(s, "stroke_width"), float(s, "valign")),
        ("PingFang SC", 72.0, 700.0, 3.0, 2.0)
    );
    let p = |s: &ParamSet| shown(s, "position");
    assert_eq!((p(s)[0], (p(s)[1] * 1000.0).round()), (0.5, 950.0));
    let sign = &l.cues[1].style;
    assert_eq!(
        (sign.text("font"), float(sign, "size"), float(sign, "italic"), float(sign, "box"), p(sign)[0], p(sign)[1], color(sign)),
        ("Arial", 54.0, 1.0, 1.0, 0.5, 0.25, [1.0, 1.0, 0.0, 1.0])
    );
    assert_eq!(
        (float(sign, "anim_in"), float(sign, "anim_in_dur"), float(sign, "anim_out_dur"), l.cues[0].speaker.as_str()),
        (1.0, 0.2, 0.5, "Anna")
    );
    assert_eq!((float(&l.cues[2].style, "italic"), float(&l.cues[3].style, "align"), float(&l.cues[3].style, "size")), (1.0, 2.0, 36.0));
    for what in ["'angle'", "'\\k'", "drawings"] {
        assert!(has(&w, what), "{what}: {w:?}");
    }
    // what the styles say survives a round trip
    let (bytes, _) = subtitle::write(&l, Format::Ass, &ExportOptions::default()).unwrap();
    let (again, _) = subtitle::parse(&bytes, Format::Ass, &ImportOptions::default()).unwrap();
    assert_eq!(cues(&again), cues(&l));
    for (a, b) in again.cues.iter().zip(&l.cues) {
        for id in ["size", "italic", "weight", "stroke_width", "anim_in_dur", "box", "align", "valign"] {
            let look = |l: &CueList, c: &Cue| {
                let mut s = l.style.clone();
                s.merge(&c.style);
                float(&s, id)
            };
            assert!((look(&again, a) - look(&l, b)).abs() < 1e-3, "{id} of '{}': {} {}", a.text, look(&again, a), look(&l, b));
        }
    }
    let ssa = "[Script Info]\nPlayResY: 288\n[V4 Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\nStyle: *Default,Arial,20,65535,0,0,1,2,0,6,0,0,10\n[Events]\nFormat: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: Marked=0,0:00:01.00,0:00:02.00,*Default,,0000,0000,0000,,Old\n";
    let (l, _) = parse(ssa, Format::Ass);
    assert_eq!((float(&l.style, "size"), color(&l.style), float(&l.style, "valign")), (75.0, [1.0, 1.0, 0.0, 1.0], 0.0));
}
#[test]
fn ttml_as_found() {
    let text = r##"<?xml version="1.0" encoding="UTF-8"?><tt xmlns="http://www.w3.org/ns/ttml" xmlns:tts="http://www.w3.org/ns/ttml#styling" xmlns:ttp="http://www.w3.org/ns/ttml#parameter" xml:lang="fr" ttp:frameRate="24" ttp:frameRateMultiplier="1000 1001" ttp:tickRate="10000000">
      <head><styling><style xml:id="base" tts:color="yellow" tts:fontFamily="Georgia"/><style xml:id="it" style="base" tts:fontStyle="italic"/></styling>
      <layout><region xml:id="top" tts:origin="10% 5%" tts:extent="80% 20%" tts:displayAlign="before"/><region xml:id="low" tts:origin="0% 80%" tts:extent="100% 20%" tts:displayAlign="after"/></layout></head>
      <body region="low"><div begin="10s">
        <p begin="1s" end="2.5s" style="it">One<br/>two
           three</p>
        <p begin="00:00:03:12" dur="500ms" region="top"><span tts:fontWeight="bold">All</span><span tts:fontWeight="bold"> bold</span></p>
        <p begin="50000000t" end="60000000t" tts:textAlign="left" tts:backgroundColor="#00000080">ticks <span tts:color="#ff0000">red</span></p>
        <p begin="48f" end="72f" xml:space="preserve">a  b</p><p begin="x" end="y">bad</p><p begin="9s">no end</p></div></body></tt>"##;
    let (l, w) = parse(text, Format::Ttml);
    assert_eq!(l.language, "fr");
    let ntsc = |f: i64| FrameRate::new(24000, 1001).from_frame(f);
    let got: Vec<_> = l.cues.iter().map(|c| (c.start - Time::SECOND * 10, c.end - Time::SECOND * 10, c.text.as_str())).collect();
    assert_eq!(
        got,
        [
            (ms(1000), ms(2500), "One\ntwo three"),
            (ntsc(48), ntsc(72), "a  b"),
            (ms(3000) + ntsc(12), ms(3500) + ntsc(12), "All bold"),
            (ms(5000), ms(6000), "ticks red")
        ]
    );
    assert_eq!(
        (float(&l.cues[0].style, "italic"), color(&l.cues[0].style), l.cues[0].style.text("font")),
        (1.0, [1.0, 1.0, 0.0, 1.0], "Georgia")
    );
    let top = &l.cues[2].style;
    assert_eq!((float(top, "weight"), float(top, "valign"), shown(top, "position")[..2].to_vec()), (700.0, 0.0, vec![0.1, 0.05]));
    assert_eq!((float(&l.cues[3].style, "align"), float(&l.cues[3].style, "box")), (0.0, 1.0));
    // what a part of it has is a part's
    let red = &l.cues[3].runs;
    assert_eq!((red.len(), red[0].from, red[0].to, red[0].color), (1, 6, 9, Some([1.0, 0.0, 0.0, 1.0])));
    for what in ["not times", "without an end"] {
        assert!(has(&w, what), "{what}: {w:?}");
    }
    let itt = r##"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttp="http://www.w3.org/ns/ttml#parameter" ttp:timeBase="smpte" ttp:frameRate="30" ttp:frameRateMultiplier="1000 1001" ttp:dropMode="dropNTSC"><body><div><p begin="00:01:00;02" end="00:01:01;00">x</p></div></body></tt>"##;
    let (l, _) = parse(itt, Format::Itt);
    let df = FrameRate::new(30000, 1001);
    assert_eq!((l.rate, l.cues[0].start, l.cues[0].end), (df, df.from_frame(1800), df.from_frame(1828)));
    assert!(
        subtitle::parse(b"<tt/>", Format::Ttml, &ImportOptions::default()).is_err()
            && subtitle::parse(b"<html/>", Format::Ttml, &ImportOptions::default()).is_err()
    );
}
#[test]
fn line_formats() {
    let (l, _) = parse("0:00:01.000,0:00:02.000\nOne\ntwo\n\n0:00:03.000,0:00:04.000\nthree, 4\n", Format::Sbv);
    assert_eq!(cues(&l), [(1000, 2000, "One\ntwo"), (3000, 4000, "three, 4")]);
    let (l, w) = parse(
        "[ti:Song]\n[ar:Band]\n[offset:+500]\n[00:01.50][00:10.50]Chorus\n[00:04.00]<00:04.00>word <00:04.50>by word\n[00:06.00]\nno time\n[00:12.00]end",
        Format::Lrc,
    );
    assert_eq!(l.title, "Song");
    assert_eq!(cues(&l), [(1000, 3500, "Chorus"), (3500, 5500, "word by word"), (10000, 11500, "Chorus"), (11500, 16500, "end")]);
    for what in ["'ar'", "single words", "without a time", "five seconds"] {
        assert!(has(&w, what), "{what}: {w:?}");
    }
    let (bytes, w) = subtitle::write(&l, Format::Text, &ExportOptions::default()).unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), "Chorus\nword by word\nChorus\nend\n");
    assert!(has(&w, "caption times"));
}
fn stl(blocks: &[(u16, u8, [u8; 4], [u8; 4], u8, u8, &[u8])]) -> Vec<u8> {
    let mut b = vec![b' '; 1024];
    b[..11].copy_from_slice(b"850STL25.01");
    b[12..16].copy_from_slice(b"0009");
    b[16..20].copy_from_slice(b"Show");
    b[253..255].copy_from_slice(b"23");
    b[256..264].copy_from_slice(b"10000000");
    for (number, ext, a, z, row, just, text) in blocks {
        let mut t = vec![0x8F; 128];
        t[0] = 0;
        t[1..3].copy_from_slice(&number.to_le_bytes());
        t[3] = *ext;
        t[4] = 0;
        t[5..9].copy_from_slice(a);
        t[9..13].copy_from_slice(z);
        (t[13], t[14], t[15]) = (*row, *just, 0);
        t[16..16 + text.len()].copy_from_slice(text);
        b.extend(t);
    }
    b
}
#[test]
fn ebu_stl() {
    let long = [b'x'; 112];
    let b = stl(&[
        (0, 0xFF, [10, 0, 1, 0], [10, 0, 2, 12], 20, 2, b"\x80Caf\xc2e\x81\x8asecond"),
        (1, 0xFF, [10, 0, 3, 0], [10, 0, 4, 0], 3, 1, b"\x03\x0b\x0byellow\x0a\x0a"),
        (2, 0, [10, 0, 5, 0], [10, 0, 6, 0], 20, 2, &long),
        (2, 0xFF, [10, 0, 5, 0], [10, 0, 6, 0], 20, 2, b"yz"),
        (3, 0xFF, [10, 61, 0, 0], [10, 61, 1, 0], 20, 2, b"bad time"),
        (4, 0xFF, [10, 0, 9, 0], [10, 0, 8, 0], 20, 2, b"backwards"),
    ]);
    let (l, w) = subtitle::parse(&b, Format::Stl, &ImportOptions::default()).unwrap();
    assert_eq!((l.title.as_str(), l.language.as_str(), l.rate), ("Show", "en", FrameRate::new(25, 1)));
    assert_eq!(cues(&l)[..2], [(1000, 2480, "Café\nsecond"), (3000, 4000, "yellow")]);
    assert_eq!(l.cues[2].text, "x".repeat(112) + "yz");
    assert_eq!(
        (color(&l.cues[1].style), float(&l.cues[1].style, "align"), float(&l.cues[1].style, "valign")),
        ([1.0, 1.0, 0.0, 1.0], 0.0, 0.0)
    );
    assert!(has(&w, "do not exist") && has(&w, "end before"), "{w:?}");
    assert_eq!(l.cues[0].runs.iter().map(|r| (r.from, r.to, r.italic)).collect::<Vec<_>>(), [(0, 5, Some(true))]);
    let (mut p, id) = timeline(FrameRate::new(25, 1));
    let r = import(&mut p, &b, "", &ImportOptions::default()).unwrap();
    check(&p);
    assert_eq!((r.sequences, p.seq(id).unwrap().subs[0].clips.len()), (vec![id], 3));
    assert!(subtitle::parse(&b[..1100], Format::Stl, &ImportOptions::default()).is_err());
}
#[test]
fn placing_on_a_timeline() {
    let (mut p, id) = timeline(FrameRate::new(24000, 1001));
    let text = "1\n00:00:01,000 --> 00:00:03,000\nA\n\n2\n00:00:02,000 --> 00:00:04,000\nB\n\n3\n00:00:04,000 --> 00:00:04,001\nshort\n";
    let r = import(&mut p, text.as_bytes(), "srt", &ImportOptions { name: "Chinese".into(), ..Default::default() }).unwrap();
    check(&p);
    let s = p.seq(id).unwrap();
    assert_eq!((r.tracks.len(), s.subs[0].name.as_str(), s.subs[1].name.as_str()), (2, "Chinese", "Chinese (2)"));
    let short = s.subs.iter().flat_map(|t| &t.clips).find(|c| c.gen_params.text("text") == "short").unwrap();
    assert_eq!(short.dur, s.rate.frame_dur(), "never shorter than a frame");
    assert!(has(&r.warnings, "overlapping captions"));
    // offset, and times made for 25 fps
    let mut q = timeline(FrameRate::new(24, 1)).0;
    let o = ImportOptions { offset: Time::SECOND * 10, timed_for: Some(FrameRate::new(25, 1)), ..Default::default() };
    import(&mut q, b"1\n00:00:24,000 --> 00:00:48,000\nA\n", "srt", &o).unwrap();
    let c = &q.active().unwrap().subs[0].clips[0];
    assert_eq!((c.start, c.end()), (Time::SECOND * 35, Time::SECOND * 60));
    // range, offset and the copy for 25 fps on the way out
    let sid = q.active_sequence;
    let o = ExportOptions {
        range: Some((Time::SECOND * 40, Time::SECOND * 64)),
        offset: Time::SECOND,
        timed_for: Some(FrameRate::new(25, 1)),
        ..Default::default()
    };
    let (files, _) = export(&q, sid, Format::Srt, &o).unwrap();
    assert_eq!(String::from_utf8(files[0].1.clone()).unwrap(), "1\n00:00:01,000 --> 00:00:20,200\nA\n\n");
    // without a timeline one is made, without captions nothing changes
    let mut e = Project { default_rate: FrameRate::new(25, 1), ..Default::default() };
    let r = import(&mut e, text.as_bytes(), "srt", &ImportOptions::default()).unwrap();
    assert_eq!((e.sequences.len(), e.seq(r.sequences[0]).unwrap().rate), (1, FrameRate::new(25, 1)));
    let before = e.clone();
    assert!(import(&mut e, b"nothing here", "srt", &ImportOptions::default()).is_err());
    assert_eq!(e, before);
}
#[test]
fn style_of_the_track() {
    let s = schemas::title();
    let mut style = ParamSet::default();
    style.set_f(s, "italic", 1.0).unwrap();
    style.set(s, "color", [1.0, 1.0, 0.0, 1.0], None).unwrap();
    style.set_f(s, "valign", 0.0).unwrap();
    style.set(s, "position", [0.5, 0.07, 0.0, 0.0], None).unwrap();
    for f in [Format::Srt, Format::Vtt, Format::Ass, Format::Ttml, Format::Itt, Format::Imsc, Format::EbuTt, Format::EbuTtD] {
        let cue = Cue { start: ms(1000), end: ms(2000), text: "top".into(), ..Default::default() };
        let list = CueList { cues: vec![cue], style: style.clone(), ..Default::default() };
        let (bytes, _) = subtitle::write(&list, f, &ExportOptions::default()).unwrap();
        let (got, _) = subtitle::parse(&bytes, f, &ImportOptions::default()).unwrap();
        let mut look = got.style.clone();
        look.merge(&got.cues[0].style);
        let y = shown(&look, "position")[1];
        assert_eq!(
            (float(&look, "italic"), color(&look), float(&look, "valign")),
            (1.0, [1.0, 1.0, 0.0, 1.0], 0.0),
            "{f:?}\n{}",
            String::from_utf8_lossy(&bytes)
        );
        assert!((y - 0.07).abs() < 0.002 || f == Format::Itt && y < 0.1, "{f:?}: {y}");
    }
    // without any style captions stay where they are and look as they do
    for f in WRITTEN {
        let cue = Cue { start: ms(1000), end: ms(2000), text: "plain".into(), ..Default::default() };
        let (bytes, _) = subtitle::write(&CueList { cues: vec![cue], ..Default::default() }, f, &ExportOptions::default()).unwrap();
        let (got, _) = subtitle::parse(&bytes, f, &ImportOptions::default()).unwrap();
        let all: Vec<_> = got.style.iter().chain(got.cues[0].style.iter()).map(|p| p.id.to_string()).collect();
        assert!(
            all.iter().all(|id| ["shadow_blur", "shadow_offset"].contains(&id.as_str())),
            "{f:?}: {all:?}\n{}",
            String::from_utf8_lossy(&bytes)
        );
    }
}
/// A weight of all captions is kept where a format has a word for it (a number in the style of WebVTT); elsewhere, and of one caption alone, it is written as bold or plain, which is
/// said. A place outside of the picture, which WebVTT has not, is at its edge, and that is said too.
#[test]
fn weights_and_places_that_a_format_does_not_have() {
    let s = schemas::title();
    let through = |style: &ParamSet, own: &ParamSet, f: Format| {
        let cue = Cue { start: ms(1000), end: ms(2000), text: "one".into(), style: own.clone(), ..Default::default() };
        let (bytes, said) = subtitle::write(&CueList { cues: vec![cue], style: style.clone(), ..Default::default() }, f, &ExportOptions::default()).unwrap();
        let (got, _) = subtitle::parse(&bytes, f, &ImportOptions::default()).unwrap();
        let mut look = got.style.clone();
        look.merge(&got.cues[0].style);
        (look, said)
    };
    let none = ParamSet::default();
    for f in [Format::Srt, Format::Vtt, Format::Ttml, Format::Itt, Format::Imsc, Format::EbuTt, Format::EbuTtD] {
        for (w, word) in [(500.0, true), (700.0, true), (300.0, false), (507.0, false), (900.0, false)] {
            let mut style = ParamSet::default();
            style.set_f(s, "weight", w).unwrap();
            for (all, own) in [(&style, &none), (&none, &style)] {
                let (look, said) = through(all, own, f);
                let kept = word || f == Format::Vtt && std::ptr::eq(all, &style);
                assert_eq!((has(&said, "caption weights"), float(&look, "weight") == w), (!kept, kept), "{f:?} {w}: {said:?}");
                assert_eq!(float(&look, "weight") >= 700.0, w >= 700.0, "{f:?} {w}");
            }
        }
    }
    for (at, edge) in [([1.2, 0.5], Some([1.0, 0.5])), ([0.25, 1.0], None), ([-0.1, -0.2], Some([0.0, 0.0]))] {
        let mut style = ParamSet::default();
        style.set(s, "position", [at[0], at[1], 0.0, 0.0], None).unwrap();
        let (look, said) = through(&style, &none, Format::Vtt);
        assert_eq!((shown(&look, "position")[..2].to_vec(), has(&said, "outside of the picture")), (edge.unwrap_or(at).to_vec(), edge.is_some()), "{said:?}");
    }
}
