//! Work on sound that listens first, from the Inspector of clips and the menu of strips: kinds of sound, bouncing, beats, music to length,
//! the automatic mix. Everything is a command that runs in the background and is one undo step.
use super::*;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("produce.title", "Process", "处理"),
    ("produce.dialogue", "As dialogue", "按对白处理"),
    ("produce.music", "As music", "按音乐处理"),
    ("produce.sfx", "As effects", "按音效处理"),
    ("produce.ambience", "As ambience", "按环境声处理"),
    ("produce.isolate", "Isolate the voice", "隔离人声"),
    ("produce.separate", "Separate dialogue from the rest", "分离对白与其余声音"),
    ("produce.bounce", "Bounce in place", "原位并轨"),
    ("produce.beats", "Mark beats", "标记节拍"),
    ("produce.bars", "Mark bars", "标记小节"),
    ("produce.key", "Find the key", "识别调性"),
    ("produce.by_speaker", "Part by speaker", "按说话人分轨"),
    ("produce.by_shot", "Part by shots", "按镜头分到两轨"),
    ("produce.fit", "Fit music to the in and out marks", "音乐适配到入出点长度"),
    ("produce.fit1", "Fit music, another cut", "音乐适配:另一种剪法"),
    ("produce.fit2", "Fit music, a third cut", "音乐适配:第三种剪法"),
    ("produce.match", "Match to the last chosen clip", "匹配到最后所选片段"),
    ("produce.two_clips", "Select the clips and then the one they should sound like", "先选要改的片段，最后选参考片段"),
    ("produce.zero", "Edges to zero crossings", "边缘移到过零点"),
    ("produce.fades", "Fades at every end, 10 ms", "每个端点淡化 10 毫秒"),
    ("produce.samples", "Repair the marked samples", "修复标记范围的采样点"),
    ("produce.warp", "Warp markers", "变形标记"),
    ("produce.warp_add", "Add at the playhead", "在播放头处添加"),
    ("produce.warp_move", "Move the nearest to the playhead", "将最近的移到播放头"),
    ("produce.warp_clear", "Remove all", "全部移除"),
    ("produce.warp_none", "The clip has no warp marker", "此片段没有变形标记"),
    ("produce.warp_out", "Put the playhead on the clip", "将播放头放到片段上"),
    ("produce.one_clip", "Select one clip", "请选择一个片段"),
    ("produce.no_marks", "Set an in and an out mark first", "先设置入点和出点"),
    ("produce.bounce_strip", "Bounce to a new track", "并轨到新轨道"),
    ("produce.auto_mix", "Automatic mix", "自动混音"),
    ("produce.key_set", "{key}, {p} % sure: set on {n} pitch corrections and harmonies", "{key}，把握 {p}%：已设到 {n} 个音高校正与和声"),
    ("produce.key_alone", "{key}, {p} % sure: there is no pitch correction or harmony to set it on", "{key}，把握 {p}%：没有可设的音高校正或和声"),
];
/// The ways to cut a song to the marks: the best of them, and the two after it.
const FITS: [(&str, &str); 3] = [("fit", "produce.fit"), ("fit1", "produce.fit1"), ("fit2", "produce.fit2")];
fn go(s: &mut Session, ui: &mut Ui, key: &'static str, icon: &'static str, tool: &'static str, args: serde_json::Value) {
    let label = tr(key).text.to_string();
    let mut args = args;
    args["label"] = json!(label);
    crate::verbs::media::background(s, ui, &label, icon, tool, args);
}
/// Beside "Repair" in the sound of clips.
pub fn button(ui: &mut Ui, s: &mut Session, r: Rect, clips: &[ClipRef], addrs: &[String]) {
    let o = Button::new(Caption::keyed("process", tr("produce.title").text)).at(r).show(ui);
    let marks = s.seq().and_then(|q| Some((q.mark_in?, q.mark_out?))).filter(|m| m.1 > m.0);
    let one = clips.len() == 1;
    let here = s.f.t;
    let sole = clips.first().filter(|_| one);
    let marks_of = |c: &ClipRef| pn_model::edit::warp::markers(c);
    let warps = || {
        let out = sole.is_some_and(|c| here <= c.start || here >= c.end()).then(|| tr("produce.warp_out").text);
        let none = sole.is_some_and(|c| marks_of(c).is_empty()).then(|| tr("produce.warp_none").text);
        let alone = (!one).then(|| tr("produce.one_clip").text);
        Menu::new()
            .item("warp_add", tr("produce.warp_add").text)
            .unavailable(alone.or(out))
            .item("warp_move", tr("produce.warp_move").text)
            .unavailable(alone.or(none).or(out))
            .sep()
            .item("warp_clear", tr("produce.warp_clear").text)
            .unavailable(alone.or(none))
    };
    let menu = || {
        let mut m = Menu::new();
        for k in ["dialogue", "music", "sfx", "ambience"] {
            m = m.item(k, tr(["produce.dialogue", "produce.music", "produce.sfx", "produce.ambience"][["dialogue", "music", "sfx", "ambience"].iter().position(|x| *x == k).unwrap_or(0)]).text);
        }
        m = m.sep().item("isolate", tr("produce.isolate").text).item("separate", tr("produce.separate").text).item("bounce", tr("produce.bounce").text);
        m = m.item("match", tr("produce.match").text);
        if addrs.len() < 2 {
            m = m.unavailable(Some(tr("produce.two_clips").text));
        }
        m = m.sep().item("fades", tr("produce.fades").text).item("zero", tr("produce.zero").text).item("samples", tr("produce.samples").text);
        if !one {
            m = m.unavailable(Some(tr("produce.one_clip").text));
        } else if marks.is_none() {
            m = m.unavailable(Some(tr("produce.no_marks").text));
        }
        m = m.sub(format!("{}##warp", tr("produce.warp").text), warps()).sep();
        m = m.item("by_speaker", tr("produce.by_speaker").text).item("by_shot", tr("produce.by_shot").text).sep();
        m = m.item("beats", tr("produce.beats").text).item("bars", tr("produce.bars").text).item("key", tr("produce.key").text);
        for (id, key) in FITS {
            m = m.item(id, tr(key).text);
            if !one {
                m = m.unavailable(Some(tr("produce.one_clip").text));
            } else if marks.is_none() {
                m = m.unavailable(Some(tr("produce.no_marks").text));
            }
        }
        m
    };
    let Some(x) = ui.menu_button(&o, menu) else { return };
    match x.as_str() {
        "dialogue" => go(s, ui, "produce.dialogue", "denoise", "audio_process", json!({"op": "type_preset", "clips": addrs, "type": "dialogue"})),
        "music" => go(s, ui, "produce.music", "music", "audio_process", json!({"op": "type_preset", "clips": addrs, "type": "music"})),
        "sfx" => go(s, ui, "produce.sfx", "waveform", "audio_process", json!({"op": "type_preset", "clips": addrs, "type": "sfx"})),
        "ambience" => go(s, ui, "produce.ambience", "waveform", "audio_process", json!({"op": "type_preset", "clips": addrs, "type": "ambience"})),
        "isolate" => {
            let label = tr("produce.isolate").text.to_string();
            crate::verbs::media::background(s, ui, &label, "denoise", "fx", json!({"op": "add", "clips": addrs, "type": "voice_isolation", "domain": "audio", "label": label}));
        }
        "separate" => go(s, ui, "produce.separate", "split", "audio_process", json!({"op": "separate", "clips": addrs})),
        "bounce" => go(s, ui, "produce.bounce", "waveform", "audio_process", json!({"op": "bounce", "clips": addrs})),
        "by_speaker" => go(s, ui, "produce.by_speaker", "split", "audio_process", json!({"op": "checkerboard", "clips": addrs, "by": "speaker"})),
        "by_shot" => go(s, ui, "produce.by_shot", "split", "audio_process", json!({"op": "checkerboard", "clips": addrs, "by": "shot"})),
        "match" => {
            if let Some((to, from)) = addrs.split_last() {
                go(s, ui, "produce.match", "waveform", "audio_process", json!({"op": "match", "clips": from, "ref": to}))
            }
        }
        "fades" => go(s, ui, "produce.fades", "fade", "fade", json!({"op": "batch", "clips": addrs, "in": "10ms", "out": "10ms"})),
        "zero" => go(s, ui, "produce.zero", "waveform", "audio_process", json!({"op": "zero_crossing", "clips": addrs})),
        "samples" => {
            if let Some((a, b)) = marks {
                go(s, ui, "produce.samples", "waveform", "audio_process", json!({"op": "repair_samples", "clips": addrs, "from": a.secs(), "to": b.secs()}))
            }
        }
        "warp_add" | "warp_move" | "warp_clear" => {
            let Some(addr) = addrs.first() else { return };
            let near = sole.and_then(|c| marks_of(c).iter().map(|m| m.0).min_by_key(|t| (t.0 - here.0).abs()));
            let mut args = json!({"op": &x["warp_".len()..], "target": addr, "param": "warp", "at": here.secs(), "label": tr("produce.warp").text});
            if let ("warp_move", Some(t)) = (x.as_str(), near) {
                args["at"] = json!(t.secs());
                args["to"] = json!(here.secs());
            }
            if x == "warp_clear" {
                args.as_object_mut().map(|o| o.remove("at"));
            }
            s.run(ui, "keyframe", args);
        }
        "beats" => go(s, ui, "produce.beats", "marker", "audio_process", json!({"op": "beats", "clips": addrs, "every": "beat"})),
        "bars" => go(s, ui, "produce.bars", "marker", "audio_process", json!({"op": "beats", "clips": addrs, "every": "bar"})),
        "key" => {
            let label = tr("produce.key").text.to_string();
            crate::verbs::media::background_then(s, ui, &label, "music", "audio_process", json!({"op": "key", "clips": addrs, "label": label}), crate::verbs::media::After::Key);
        }
        f if let Some(way) = FITS.iter().position(|x| x.0 == f) => {
            if let Some((a, b)) = marks {
                go(s, ui, FITS[way].1, "music", "audio_process", json!({"op": "fit_music", "clips": addrs, "dur": (b - a).secs(), "way": way}));
            }
        }
        _ => {}
    }
}
/// What Find the key found: the key in the words of the window, how sure it is, and on how many effects it was set (what it replaced is told beside it).
pub fn key_found(s: &mut Session, ui: &mut Ui, out: &serde_json::Value) {
    const TONICS: [&str; 12] = ["tonic.c", "tonic.c_sharp", "tonic.d", "tonic.e_flat", "tonic.e", "tonic.f", "tonic.f_sharp", "tonic.g", "tonic.a_flat", "tonic.a", "tonic.b_flat", "tonic.b"];
    let first = &out["clips"][0];
    let tonic = pn_audio::fx::KEYS.iter().position(|k| Some(*k) == first["tonic"].as_str()).map_or("", |i| tr(TONICS[i]).text);
    let scale = tr(if first["scale"] == "minor" { "scale.minor" } else { "scale.major" }).text;
    let key = format!("{tonic} {scale}");
    let p = ((first["confidence"].as_f64().unwrap_or(0.0) * 100.0).round() as i64).to_string();
    let text = match out["set"].as_u64().unwrap_or(0) {
        0 => trf("produce.key_alone", &[("key", &key), ("p", &p)]),
        n => trf("produce.key_set", &[("key", &key), ("p", &p), ("n", &n.to_string())]),
    };
    s.toast(ui, Toast::new(ToastKind::Ok, text));
    crate::verbs::media::told(s, ui, out);
}
/// Items of the menu of a strip.
pub fn strip_items(m: Menu) -> Menu {
    m.item("bounce", tr("produce.bounce_strip").text).item("auto_mix", tr("produce.auto_mix").text)
}
/// Runs one of `strip_items`; false: it is none of them.
pub fn strip_run(s: &mut Session, ui: &mut Ui, x: &str, addr: &str) -> bool {
    match x {
        "bounce" => go(s, ui, "produce.bounce_strip", "waveform", "audio_process", json!({"op": "bounce", "target": addr})),
        "auto_mix" => go(s, ui, "produce.auto_mix", "mixer", "audio_process", json!({"op": "auto_mix"})),
        _ => return false,
    }
    true
}
