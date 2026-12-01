//! Titles through the commands an agent uses: styled parts, readings, find and replace, checks, presets, watermark; everything is taken back.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn kit(name: &str, size: [u32; 2]) -> Kit {
    let k = empty(name);
    k.app.engine.doc.reset(Project { name: "T".into(), ..Default::default() });
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": size}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20"}, "mode": "append"}));
    k
}
fn add(k: &Kit, text: &str, more: Value) -> String {
    let mut a = json!({"op": "add", "text": text, "at": 0.0, "dur": "4"});
    for (x, v) in more.as_object().unwrap() {
        a[x] = v.clone()
    }
    k.ok("title", a)["clip"].as_str().unwrap().to_string()
}
fn clip(k: &Kit, id: &str) -> Clip {
    let n: Id = id.trim_start_matches("clip:").parse().unwrap();
    k.p().active().unwrap().clip(n).unwrap().as_ref().clone()
}
fn warnings(o: &Value) -> String {
    o["warnings"].to_string()
}
#[test]
fn parts_of_a_text_are_styled() {
    let k = kit("styled", [1920, 1080]);
    let c = add(&k, "光是时间的笔触\nLight writes time", json!({}));
    let o =
        k.ok("title", json!({"op": "style", "clips": [c], "find": "时间", "values": {"color": "#ffcc00", "weight": 900, "size": "150%"}}));
    assert_eq!(o["count"], 1);
    let runs = clip(&k, &c).runs;
    assert_eq!((runs.len(), runs[0].from, runs[0].to, runs[0].weight, runs[0].size), (1, 2, 4, Some(900.0), Some(1.5)));
    // by line, by word, by characters; a second look joins the first
    k.ok("title", json!({"op": "style", "clips": [c], "line": 2, "values": {"italic": true}}));
    k.ok("title", json!({"op": "style", "clips": [c], "chars": [3, 6], "values": {"underline": true}}));
    let t = clip(&k, &c);
    let look = |i| rich::look_at(&t.runs, i);
    assert!(look(3).underline == Some(true) && look(3).weight == Some(900.0) && look(5).weight.is_none() && look(9).italic == Some(true));
    let w = k.ok("title", json!({"op": "style", "clips": [c], "word": 1, "values": {"emphasis": true}}));
    assert_eq!(w["count"], 1);
    // null takes a value away, reset everything
    k.ok("title", json!({"op": "style", "clips": [c], "values": {"underline": null}}));
    assert!(clip(&k, &c).runs.iter().all(|r| r.underline.is_none()));
    // the text changes, the looks stay with their characters
    k.ok("title", json!({"op": "set", "clips": [c], "text": "我说：光是时间的笔触\nLight writes time"}));
    let t = clip(&k, &c);
    assert_eq!((rich::look_at(&t.runs, 5).weight, rich::look_at(&t.runs, 2).weight), (Some(900.0), None), "{:?}", t.runs);
    k.ok("param_set", json!({"target": c.replace("clip", "title"), "values": {"text": "光是时间的笔触"}}));
    assert_eq!(rich::look_at(&clip(&k, &c).runs, 2).weight, Some(900.0));
    let g = k.ok("title", json!({"op": "get", "clips": [c]}));
    assert_eq!(g["titles"][0]["characters"], 7);
    assert!(
        g["titles"][0]["runs"].as_array().is_some_and(|r| !r.is_empty()) && g["titles"][0]["box"].as_array().unwrap().len() == 4,
        "{g}"
    );
    k.ok("title", json!({"op": "style", "clips": [c], "reset": true}));
    assert!(clip(&k, &c).runs.is_empty());
    // what is not understood is refused in words
    for (a, says) in [
        (json!({"find": "没有", "values": {"weight": 700}}), "is in none"),
        (json!({"values": {"glow": 1}}), "characters have no 'glow'"),
        (json!({"values": {"weight": 5000}}), "100 to 900"),
        (json!({"values": {"color": "reddish"}}), "color"),
        (json!({"values": {"features": "small caps"}}), "four-letter"),
        (json!({"chars": [3, 99], "values": {"weight": 700}}), "7 characters"),
        (json!({"line": 4, "values": {"weight": 700}}), "1 lines"),
        (json!({"word": 99, "values": {"weight": 700}}), "words"),
        (json!({"find": "光", "line": 1, "values": {"weight": 700}}), "one of"),
        (json!({}), "values"),
    ] {
        let mut x = json!({"op": "style", "clips": [c]});
        for (n, v) in a.as_object().unwrap() {
            x[n] = v.clone()
        }
        let e = k.no("title", x);
        assert!(e.contains(says), "{a}: {e}");
    }
    let e = k.no("title", json!({"op": "set", "clips": [c], "runs": [{"from": 2, "to": 2}]}));
    assert!(e.contains("runs[0]"), "{e}");
    let e = k.no("title", json!({"op": "set", "clips": [c], "runs": [{"from": 0, "to": 2, "colour": 1}]}));
    assert!(e.contains("there is no 'colour'"), "{e}");
    let e = k.no("title", json!({"op": "set", "clips": [c], "values": {"fill_stops": "red, blue"}}));
    assert!(e.contains("gradient stops"), "{e}");
}
#[test]
fn every_step_is_taken_back() {
    let k = kit("undo", [1920, 1080]);
    let c = add(&k, "春眠不觉晓", json!({}));
    let mut states = vec![k.p()];
    for a in [
        json!({"op": "style", "clips": [c], "find": "春", "values": {"color": "#ff0000"}}),
        json!({"op": "ruby", "clips": [c]}),
        json!({"op": "set", "clips": [c], "preset": "epic"}),
        json!({"op": "set", "clips": [c], "text": "夏眠不觉晓"}),
        json!({"op": "replace", "find": "晓", "with": "晨"}),
        json!({"op": "fit", "clips": [c], "width": 0.5}),
        json!({"op": "watermark", "text": "© Pounce"}),
        json!({"op": "watermark", "remove": true}),
    ] {
        k.ok("title", a);
        states.push(k.p());
    }
    for s in states.iter().rev().skip(1) {
        k.ok("history", json!({"op": "undo"}));
        assert!(*k.p() == **s);
    }
}
#[test]
fn readings_over_characters() {
    let k = kit("ruby", [1920, 1080]);
    let c = add(&k, "赛里木湖 Lake", json!({}));
    let o = k.ok("title", json!({"op": "ruby", "clips": [c], "kind": "pinyin"}));
    assert_eq!(o["count"], 4);
    assert!(o["note"].as_str().unwrap().contains("proofreading"));
    assert_eq!(clip(&k, &c).runs.iter().filter(|r| !r.ruby.is_empty()).count(), 4);
    // one is put right by hand, colours do not take it away
    k.ok("title", json!({"op": "style", "clips": [c], "chars": [1, 2], "values": {"ruby": "lǐ"}}));
    k.ok("title", json!({"op": "style", "clips": [c], "values": {"color": "#00ff00"}}));
    assert!(clip(&k, &c).runs.iter().any(|r| r.ruby == "lǐ" && (r.from, r.to) == (1, 2)));
    k.ok("title", json!({"op": "ruby", "clips": [c], "kind": "none"}));
    let r = clip(&k, &c).runs;
    assert!(r.iter().all(|r| r.ruby.is_empty()) && !r.is_empty(), "{r:?}");
    assert!(k.no("title", json!({"op": "ruby", "clips": [add(&k, "only letters", json!({}))]})).contains("no characters"));
}
#[test]
fn find_and_replace() {
    let k = kit("replace", [1920, 1080]);
    let t = add(&k, "Episode 1: the Lake", json!({}));
    k.ok("title", json!({"op": "style", "clips": [t], "find": "Lake", "values": {"weight": 900}}));
    for (i, x) in ["the lake is calm", "The LAKE, the lake", "nothing here", "湖面 平静"].iter().enumerate() {
        k.ok("subtitle", json!({"op": "add", "text": x, "at": i as f64 * 2.0, "dur": "1"}));
    }
    let before = k.p();
    // a rehearsal counts and changes nothing
    let o = k.ok("title", json!({"op": "replace", "find": "lake", "with": "sea", "dry_run": true}));
    assert_eq!((o["count"].as_u64(), o["clips"].as_u64()), (Some(4), Some(3)), "{o}");
    assert!(*k.p() == *before);
    let o = k.ok("subtitle", json!({"op": "replace", "find": "lake", "with": "sea", "case": true}));
    assert_eq!((o["count"].as_u64(), o["clips"].as_u64()), (Some(2), Some(2)), "{o}");
    let texts =
        |k: &Kit| -> Vec<String> { k.p().active().unwrap().subs[0].clips.iter().map(|c| c.gen_params.text("text").to_string()).collect() };
    assert_eq!(texts(&k), ["the sea is calm", "The LAKE, the sea", "nothing here", "湖面 平静"]);
    // what was not found is the very same object
    let (a, b) = (before.active().unwrap().subs[0].clips[2].clone(), k.p().active().unwrap().subs[0].clips[2].clone());
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    // the count is that of the pattern; groups; the title keeps its looks
    let o = k.ok("title", json!({"op": "replace", "find": r"(\w+) (\w+)", "with": "$2 $1", "regex": true}));
    let want = [2u64, 2, 2, 1, 1].iter().sum::<u64>();
    assert_eq!(o["count"].as_u64(), Some(want), "{o}");
    assert_eq!(clip(&k, &t).gen_params.text("text"), "1 Episode: Lake the");
    let r = clip(&k, &t).runs;
    assert!(r.iter().all(|r| r.weight == Some(900.0)), "{r:?}");
    assert!(k.no("subtitle", json!({"op": "replace", "find": "(", "with": "", "regex": true})).contains("not a regular expression"));
    assert!(k.no("subtitle", json!({"op": "replace", "find": "a"})).contains("with"));
    assert_eq!(k.ok("subtitle", json!({"op": "replace", "find": "zzz", "with": "y"}))["count"], 0);
    // an emptied subtitle is told
    let o = k.ok("subtitle", json!({"op": "replace", "find": "here nothing", "with": ""}));
    assert!(warnings(&o).contains("no text"), "{o}");
    // a locked track stays
    let id = k.p().active().unwrap().subs[0].id;
    k.ok("track", json!({"op": "set", "track": format!("track:{id}"), "values": {"locked": true}}));
    assert!(k.no("subtitle", json!({"op": "replace", "find": "calm", "with": "still"})).contains("locked"));
}
#[test]
fn what_is_wrong_is_told() {
    let k = kit("check", [1080, 1920]);
    let o = k.ok("title", json!({"op": "add", "text": "标题", "dur": "4", "values": {"font": "No Such Font"}}));
    assert!(warnings(&o).contains("not installed"), "{o}");
    let o = k.ok("title", json!({"op": "add", "text": "一行很长很长的标题文字一行很长很长的标题文字", "dur": "4", "at": 4.0, "values": {"size": 200, "max_width": 3, "position": [0.5, 0.5]}}));
    assert!(warnings(&o).contains("beyond its left edge"), "{o}");
    let o =
        k.ok("title", json!({"op": "add", "text": "这一段文字非常非常的长没有人能够在这么短的时间里把它读完", "dur": "0.5", "at": 8.0}));
    assert!(warnings(&o).contains("cannot be read"), "{o}");
    let o = k.ok("title", json!({"op": "add", "text": "a\u{10FFFD}", "dur": "4", "at": 9.0}));
    assert!(warnings(&o).contains("no installed font"), "{o}");
    let o = k.ok("title", json!({"op": "add", "text": "顶部", "dur": "4", "at": 13.0, "values": {"position": [0.5, 0.04]}}));
    assert!(warnings(&o).contains("safe area"), "{o}");
    let roll = k.ok("title", json!({"op": "add", "preset": "credits", "text": "导演\n摄影\n".repeat(60), "dur": "6", "at": 14.0}));
    assert!(warnings(&roll).contains("hard to read"), "{roll}");
    let c = k.ok("title", json!({"op": "check"}));
    let kinds: Vec<&str> = c["problems"].as_array().unwrap().iter().map(|p| p["kind"].as_str().unwrap()).collect();
    for want in ["missing_font", "outside_frame", "too_fast", "missing_glyph", "outside_safe_area", "roll_too_fast"] {
        assert!(kinds.contains(&want), "{want}: {kinds:?}");
    }
    // the advice works: that long it is slow enough
    let text =
        c["problems"].as_array().unwrap().iter().find(|p| p["kind"] == "roll_too_fast").unwrap()["text"].as_str().unwrap().to_string();
    assert!(text.contains("a length of"), "{text}");
    // a sound title has nothing to say
    let k = kit("sound", [1920, 1080]);
    let o = k.ok("title", json!({"op": "add", "text": "光", "dur": "4"}));
    assert!(o.get("warnings").is_none_or(|w| w.as_array().is_none_or(|w| w.is_empty())), "{o}");
    assert_eq!(k.ok("title", json!({"op": "check"}))["count"], 0);
}
#[test]
fn sizes_that_fit() {
    for size in [[1920u32, 1080], [1080, 1920], [1080, 1080]] {
        let k = kit(&format!("fit{}", size[0]), size);
        let c = add(&k, "光是时间的笔触 Light", json!({"values": {"size": 30}}));
        let o = k.ok("title", json!({"op": "fit", "clips": [c], "width": 0.8}));
        let s = o["titles"][0]["size"].as_f64().unwrap();
        let g = k.ok("title", json!({"op": "get", "clips": [c]}));
        let w = g["titles"][0]["box"][2].as_f64().unwrap();
        assert!(s > 30.0 && w <= 0.801 && w > 0.74 && g["titles"][0]["lines"].as_array().unwrap().len() == 1, "{size:?} {s} {g}");
        k.ok("title", json!({"op": "fit", "clips": [c], "width": 0.8, "lines": 2}));
        let g = k.ok("title", json!({"op": "get", "clips": [c]}));
        assert!(g["titles"][0]["lines"].as_array().unwrap().len() <= 2 && g["titles"][0]["values"]["size"].as_f64().unwrap() >= s, "{g}");
    }
}
#[test]
fn presets_fonts_and_animations_are_listed() {
    let k = kit("lists", [1920, 1080]);
    let p = k.ok("title", json!({"op": "presets"}));
    assert!(p["presets"].as_array().unwrap().len() >= 50 && p["categories"].as_array().unwrap().len() >= 6);
    let social = k.ok("title", json!({"op": "presets", "category": "social"}));
    assert!(social["presets"].as_array().unwrap().iter().all(|p| p["category"] == "social") && social.get("params").is_none());
    assert!(k.no("title", json!({"op": "presets", "category": "nope"})).contains("categories"));
    let a = k.ok("title", json!({"op": "animations"}));
    assert!(a["anim_in and anim_out"].as_array().unwrap().len() >= 40 && a["anim_hold"].as_array().unwrap().len() >= 15);
    let f = k.ok("title", json!({"op": "fonts", "query": "songti"}));
    assert!(f["fonts"][0]["font"].as_str().unwrap().contains("Songti") && f["fonts"][0]["cjk"] == true, "{f}");
    // the looks of every preset can be put on a title; what was before is gone, the words are still there
    let c = add(&k, "我的文字", json!({"preset": "neon"}));
    for p in p["presets"].as_array().unwrap() {
        k.ok("title", json!({"op": "set", "clips": [c], "preset": p["id"]}));
        let t = clip(&k, &c);
        assert_eq!(t.gen_params.text("text"), "我的文字", "{p}");
    }
    k.ok("title", json!({"op": "set", "clips": [c], "preset": "basic"}));
    assert_eq!(clip(&k, &c).gen_params.value(schemas::title(), "glow", Time::ZERO)[0], 0.0);
}
#[test]
fn a_watermark_lies_over_the_timeline() {
    let k = kit("mark", [1920, 1080]);
    let o = k.ok(
        "title",
        json!({"op": "watermark", "text": "© 2026", "position": "top_left", "opacity": 50, "margin": 5, "from": 2.0, "to": 10.0}),
    );
    let c = clip(&k, o["clip"].as_str().unwrap());
    let p = k.p();
    let s = p.active().unwrap();
    assert_eq!((c.start, c.end()), (Time::SECOND * 2, Time::SECOND * 10));
    assert!(
        s.video.last().unwrap().clips.iter().any(|x| x.id == c.id) && s.video.last().unwrap().name == "Watermark",
        "it lies above everything"
    );
    assert_eq!(c.video.value(schemas::clip_video(), "opacity", Time::ZERO)[0], 50.0);
    // the corner, exactly: 5 % of the shorter side from both edges
    let b = pn_render::titles::measure(s, &c, c.start, 1920, 1080);
    assert!((b.text.x - 54.0).abs() < 0.6 && (b.text.y - 54.0).abs() < 0.6, "{:?}", b.text);
    // a second one takes its place, the render can leave it out
    let n = p.active().unwrap().video.len();
    k.ok("title", json!({"op": "watermark", "text": "DRAFT"}));
    assert_eq!(k.p().active().unwrap().video.len(), n);
    let p = k.p();
    let s = p.active().unwrap();
    let t = Time::SECOND * 5;
    let shown = |hide: bool| {
        let o = pn_render::RenderOpts { hide_watermark: hide, ..pn_render::RenderOpts::new(192, 108) };
        pn_render::Plan::build(&p, s, t, &o).items.len()
    };
    assert_eq!(shown(false), shown(true) + 1);
    k.ok("param_set", json!({"target": "job:0", "values": {"without_watermark": true}}));
    assert_eq!(k.ok("param_get", json!({"target": "job:0"}))["values"]["without_watermark"], true);
    for (a, says) in [
        (json!({}), "text or media"),
        (json!({"text": "a", "media": "media:1"}), "text or media"),
        (json!({"text": "a", "size": 400}), "size"),
        (json!({"text": "a", "position": "middle"}), "position"),
        (json!({"media": "media:999"}), "no media"),
        (json!({"text": "a", "from": 8.0, "to": 2.0}), "no length"),
    ] {
        let mut x = json!({"op": "watermark"});
        for (n, v) in a.as_object().unwrap() {
            x[n] = v.clone()
        }
        let e = k.no("title", x);
        assert!(e.contains(says), "{a}: {e}");
    }
    k.ok("title", json!({"op": "watermark", "remove": true}));
    assert!(k.p().active().unwrap().video.iter().all(|t| t.name != "Watermark"));
    assert!(k.no("title", json!({"op": "watermark", "remove": true})).contains("no watermark"));
}

/// Renders one frame to a picture file (no encoder of the Mac is asked).
fn still(k: &Kit, name: &str, at: f64, values: Value) -> pn_media::Image {
    let out = k.dir.join(name);
    let j = k.ok(
        "render",
        json!({"op": "add", "path": out, "from": at, "to": at + 0.04, "settings": {"kind": "still", "image_format": "png16"}, "values": values}),
    );
    loop {
        let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            break;
        }
    }
    pn_media::load_image(&out).unwrap()
}
/// A picture as watermark, and what an export shows: the values of every pixel in the corner it is in, and of those beside it.
#[test]
fn a_watermark_is_exported_to_the_pixel() {
    let k = kit("markpx", [320, 180]);
    k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
    // red beside green, 40 x 20
    let f = k.dir.join("logo.png");
    let px = (0..40 * 20).map(|i| if i % 40 < 20 { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.5, 0.0, 1.0] }).collect();
    let logo = pn_media::Image { w: 40, h: 20, px, color_space: "srgb".into() };
    pn_media::save_image(&f, &logo, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}));
    let m = m["imported"][0]["id"].clone();
    let plain = still(&k, "plain.png", 5.0, json!({}));
    for (place, x0, y0) in [("top_left", 9, 9), ("top_right", 231, 9), ("bottom_right", 231, 131), ("center", 120, 70)] {
        // a quarter of the width, 5 % of the shorter side from the edges
        k.ok("title", json!({"op": "watermark", "media": m, "position": place, "size": 25, "margin": 5, "opacity": 50, "from": 2.0, "to": 8.0}));
        let shown = still(&k, &format!("{place}.png"), 5.0, json!({}));
        let at = |i: &pn_media::Image, x: usize, y: usize| i.px[y * 320 + x];
        for y in 0..180 {
            for x in 0..320 {
                let (a, b) = (at(&shown, x, y), at(&plain, x, y));
                let inside = (x0 + 1..x0 + 79).contains(&x) && (y0 + 1..y0 + 39).contains(&y);
                let outside = x + 1 < x0 || x > x0 + 80 || y + 1 < y0 || y > y0 + 40;
                // the middle, where the colours meet, is of both
                if inside && !(x0 + 37..x0 + 43).contains(&x) {
                    let c = if x < x0 + 40 { [1.0, 0.0, 0.0] } else { [0.0, 0.5, 0.0] };
                    for n in 0..3 {
                        let want = 0.5 * c[n] + 0.5 * b[n];
                        assert!((a[n] - want).abs() < 2.5 / 255.0, "{place} {x},{y}: {a:?}, half of {c:?} over {b:?}");
                    }
                } else if outside {
                    assert_eq!(a, b, "{place} {x},{y}");
                }
            }
        }
        // before it, after it and without it the picture is what it was
        for (t, v) in [(1.0, json!({})), (9.0, json!({})), (5.0, json!({"without_watermark": true}))] {
            assert_eq!(still(&k, &format!("{place}-{t}.png"), t, v).px, plain.px, "{place} at {t}");
        }
    }
    // a text: its ink is in its corner and nowhere else
    k.ok("title", json!({"op": "watermark", "text": "DRAFT", "position": "bottom_left", "size": 20, "margin": 5, "opacity": 100}));
    let shown = still(&k, "text.png", 5.0, json!({}));
    let far = |x: usize, y: usize| x > 200 || y < 120;
    let changed: Vec<(usize, usize)> =
        (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).filter(|(x, y)| shown.px[y * 320 + x] != plain.px[y * 320 + x]).collect();
    assert!(changed.len() > 200 && changed.iter().all(|(x, y)| !far(*x, *y)), "{} pixels", changed.len());
    let white = shown.px.iter().filter(|p| p[..3].iter().all(|v| *v > 0.99)).count();
    assert!(white > 20, "{white} white pixels");
}

/// Colours of a frame, and a palette of them over it; bars come with their tone, a tone is only heard.
#[test]
fn palettes_bars_and_tones() {
    let k = kit("palette", [320, 180]);
    let seq = k.p().active().unwrap().id;
    let clip0 = k.p().active().unwrap().video[0].clips[0].id;
    // a picture of four colours
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{clip0}")]}));
    let o = k.ok(
        "place",
        json!({"source": {"kind": "generator", "generator": "palette", "duration": "4", "params": {"count": 4, "labels": false, "color1": "#1b2a41", "color2": "#c44536", "color3": "#f2e8cf", "color4": "#386641"}}, "mode": "append"}),
    );
    assert!(o["audio"].as_array().unwrap().is_empty());
    let o = k.ok("media_analyze", json!({"op": "palette", "at": 1.0, "count": 4}));
    let got: Vec<&str> = o["colors"].as_array().unwrap().iter().map(|c| c["color"].as_str().unwrap()).collect();
    let near = |a: &str, b: &str| {
        let n = |h: &str| u32::from_str_radix(&h[1..], 16).unwrap();
        [16, 8, 0].iter().all(|s| ((n(a) >> s & 255) as i32 - (n(b) >> s & 255) as i32).abs() <= 2)
    };
    for c in ["#1b2a41", "#c44536", "#f2e8cf", "#386641"] {
        assert!(got.iter().any(|g| near(g, c)), "{c} is not in {got:?}");
    }
    assert!(o["colors"].as_array().unwrap().iter().all(|c| (c["share"].as_f64().unwrap() - 0.25).abs() < 0.02), "{o}");
    let o = k.ok("media_analyze", json!({"op": "palette", "at": 1.0, "count": 8}));
    assert!(warnings(&o).contains("4 colours that differ"), "{o}");
    let o = k.ok("media_analyze", json!({"op": "palette", "at": 1.0, "count": 4, "add": true, "dur": "2"}));
    let c = clip(&k, o["clip"].as_str().unwrap());
    let s = schemas::generator("palette").unwrap();
    assert!((c.start, c.dur, &c.generator[..]) == (Time::SECOND, Time::SECOND * 2, "palette") && c.gen_params.value(s, "count", Time::ZERO)[0] == 4.0);
    // from dark to light
    let y: Vec<f32> = (1..=4).map(|i| c.gen_params.value(s, &format!("color{i}"), Time::ZERO)[1]).collect();
    assert!(y[0] < y[3], "{y:?}");
    for (a, says) in [(json!({"count": 1}), "2 to 8"), (json!({"count": 2.5}), "integer"), (json!({"at": 99.0}), "outside"), (json!({"add": true, "dur": "0"}), "dur")] {
        let mut x = json!({"op": "palette", "at": 1.0});
        for (n, v) in a.as_object().unwrap() {
            x[n] = v.clone()
        }
        let e = k.no("media_analyze", x);
        assert!(e.contains(says), "{a}: {e}");
    }
    // bars
    for (generator, picture, sound) in [("smpte_bars", 1, 1), ("ebu_bars", 1, 1), ("bt2111_bars", 1, 1), ("tone", 0, 1), ("solid", 1, 0)] {
        let o = k.ok("place", json!({"source": {"kind": "generator", "generator": generator, "duration": "2"}, "mode": "append"}));
        assert_eq!((o["video"].as_array().unwrap().len(), o["audio"].as_array().unwrap().len()), (picture, sound), "{generator}: {o}");
        let p = k.p();
        let s = p.seq(seq).unwrap();
        for id in o["audio"].as_array().unwrap() {
            let c = clip(&k, id.as_str().unwrap());
            assert!(c.generator == generator && s.audio.iter().any(|t| t.index_of(c.id).is_some()), "{generator}");
        }
        // without it
        if sound == 1 && picture == 1 {
            let o = k.ok("place", json!({"source": {"kind": "generator", "generator": generator, "duration": "2", "audio": false}, "mode": "append"}));
            assert!(o["audio"].as_array().unwrap().is_empty());
        }
    }
}

/// Subtitles in their places, in wide and tall frames; what a single one says wins over its track.
#[test]
fn subtitles_stand_in_regions() {
    for size in [[1920u32, 1080], [1080, 1920], [1080, 1080]] {
        let k = kit(&format!("regions{}x{}", size[0], size[1]), size);
        for (i, x) in ["第一条字幕比较长一些也会换行的那种字幕文字", "second"].iter().enumerate() {
            k.ok("subtitle", json!({"op": "add", "text": x, "at": i as f64 * 2.0, "dur": "1"}));
        }
        let (w, h) = (size[0] as f32, size[1] as f32);
        let safe = pn_render::titles::title_safe(w / h);
        let bounds = |k: &Kit, i: usize| {
            let p = k.p();
            let s = p.active().unwrap().clone();
            let c = s.subs[0].clips[i].clone();
            let b = pn_render::titles::measure(&s, &c, c.start, size[0], size[1]).text;
            (b.x / w, b.y / h, b.r() / w, b.b() / h)
        };
        for r in ["bottom", "bottom_left", "bottom_right", "top", "top_left", "top_right", "middle"] {
            k.ok("subtitle", json!({"op": "style", "region": r}));
            for i in 0..2 {
                let (x0, y0, x1, y1) = bounds(&k, i);
                assert!(
                    x0 > safe[0] - 0.002 && x1 < safe[2] + 0.002 && y0 > safe[1] - 0.002 && y1 < safe[3] + 0.002,
                    "{size:?} {r} {i}: {:?} {safe:?}",
                    (x0, y0, x1, y1)
                );
            }
            let (x0, y0, x1, y1) = bounds(&k, 1);
            assert!(!r.starts_with("top") || y0 < 0.3, "{r}");
            assert!(!r.starts_with("bottom") || y1 > 0.6, "{r}");
            assert!(!r.ends_with("left") || x0 < 0.2, "{r}");
            assert!(!r.ends_with("right") || x1 > 0.7, "{r}");
        }
        k.ok("subtitle", json!({"op": "style", "region": "bottom"}));
        let id = k.p().active().unwrap().subs[0].clips[1].id;
        k.ok("subtitle", json!({"op": "clip_style", "clips": [format!("clip:{id}")], "region": "top"}));
        assert!(bounds(&k, 1).1 < 0.3 && bounds(&k, 0).3 > 0.6, "one stands at the top, the track at the bottom");
        k.ok("subtitle", json!({"op": "clip_style", "clips": [format!("clip:{id}")], "reset": true}));
        assert!(bounds(&k, 1).3 > 0.6);
        assert!(k.no("subtitle", json!({"op": "style", "region": "left"})).contains("region"));
    }
}
