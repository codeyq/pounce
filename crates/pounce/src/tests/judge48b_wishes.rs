// (part of judge48b_lessons.rs)
type Wish = (&'static str, &'static str, fn(&mut Rig));
fn three_subtitles(r: &Rig) {
    for (a, t) in [(0.4, "出发"), (3.6, "雾还没有散"), (8.0, "到了")] {
        r.person("subtitle", json!({"op": "add", "text": t, "at": a, "dur": 2}));
    }
}
const FILMS: &[Wish] = &[
    // ---------------------------------------------------------------- masks: the owner's example
    ("m_oval", "第二个镜头：椭圆圈住太阳，斜一点，边缘柔，里面提亮变暖", |r| {
        let n = r.new_node(&r.at(1), "太阳");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "circle", "values": {"center": [0.35, 0.4], "size": [0.2, 0.12], "rotation": 20, "softness": [0.4, 0.4, 0.4, 0.4]}}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(1)), "values": {"exposure": 0.6, "temp": 800}}));
    }),
    ("m_vignette", "第一个镜头：四周压暗，中间不动", |r| {
        let n = r.new_node(&r.at(0), "暗角");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": n, "shape": "circle", "values": {"size": [0.42, 0.42], "softness": [0.6, 0.6, 0.6, 0.6]}, "invert": true}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(0)), "values": {"gain": [0.6, 0.6, 0.6, 1.0]}}));
    }),
    ("m_two", "第五个镜头：圈住左边和右边两盏灯，一起提亮", |r| {
        let n = r.new_node(&r.at(4), "灯");
        for x in [0.25, 0.72] {
            r.did("grade_node", json!({"op": "window_add", "clip": r.at(4), "node": n, "shape": "circle", "values": {"center": [x, 0.45], "size": [0.08, 0.08]}}));
        }
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(4)), "values": {"exposure": 0.8}}));
    }),
    ("m_pen", "第四个镜头：用钢笔沿着山勾出来，压暗", |r| {
        let n = r.new_node(&r.at(3), "山");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(3), "node": n, "shape": "polygon", "points": [[0.1, 0.8], [0.3, 0.45], [0.5, 0.35], [0.7, 0.5], [0.9, 0.8]]}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(3)), "values": {"exposure": -0.5}}));
    }),
    ("m_over", "盖在上面的那段（缩小放在右边）里圈出一块压暗", |r| {
        r.person("param_set", json!({"target": r.over(0), "values": {"zoom": [0.5, 0.5], "position": [480, 0]}}));
        let n = r.new_node(&r.over(0), "块");
        r.did("grade_node", json!({"op": "window_add", "clip": r.over(0), "node": n, "shape": "linear", "values": {"center": [0.3, 0.5], "size": [0.2, 0.3]}}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", &r.over(0)[5..]), "values": {"exposure": -1}}));
    }),
    ("m_moves", "第六个镜头：圆圈从左边移到右边", |r| {
        let n = r.new_node(&r.at(5), "追光");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(5), "node": n, "shape": "circle", "values": {"center": [0.2, 0.5], "size": [0.12, 0.2]}}));
        let w = r.seq().clip(r.clip(5)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id;
        for (d, x) in [(0.0, 0.2), (2.0, 0.8)] {
            r.did("keyframe", json!({"op": "add", "target": format!("window:{w}"), "param": "center", "at": r.start(5) + d, "value": [x, 0.5]}));
        }
    }),
    ("m_gone", "第二个镜头的圆圈去掉，节点留着", |r| {
        r.person("grade_node", json!({"op": "add", "clip": r.at(1), "kind": "corrector", "label": "圈"}));
        let n = r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.person("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "circle"}));
        let w = r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id;
        r.did("grade_node", json!({"op": "window_remove", "window": format!("window:{w}")}));
    }),
    // ---------------------------------------------------------------- cutting in a film with several tracks
    ("over_later", "把第一段空镜挪到第五个镜头上面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.over(0)], "to": r.start(4) + 0.4}));
    }),
    ("third_gone", "第三个镜头不要了，后面接上", |r| {
        r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(2)]}));
    }),
    ("three_gone", "第一、三、六个镜头都不要，接上", |r| {
        r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(0), r.at(2), r.at(5)]}));
    }),
    ("last_second", "最后一个镜头放到第二个", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(5)], "to": r.start(1), "mode": "insert"}));
    }),
    ("long_tail", "第三个镜头的声音延到第四个里去半秒", |r| {
        let s = r.seq();
        let Some(a) = s.audio[0].clips.iter().find(|a| a.start == s.video[0].clips[2].start).map(|a| a.id) else { return };
        r.did("trim", json!({"op": "roll", "clip": format!("clip:{a}"), "edge": "tail", "delta": 0.48, "linked": false}));
    }),
    ("slower", "第二个镜头慢到 70%，后面的跟着挪", |r| {
        r.did("speed", json!({"op": "set", "clips": [r.at(1)], "speed": 0.7, "ripple": true}));
    }),
    ("apart", "第 9 秒往后都推三秒", |r| {
        r.did("edit", json!({"op": "insert_gap", "at": 9, "dur": 3}));
    }),
    ("wrong_first", "先删错了，撤销，再删对", |r| {
        r.did("edit", json!({"op": "delete", "clips": [r.at(1)]}));
        r.did("history", json!({"op": "undo"}));
        r.did("edit", json!({"op": "delete", "clips": [r.over(0)]}));
    }),
    ("three_over", "空镜轨上再铺两段，各一秒半", |r| {
        let ops: Vec<Value> = [("C0014", 4), ("DSC_2101", 0)].iter().map(|(f, i)| json!({"tool": "place", "args": {"source": {"media": r.media(f), "in": 0.4, "duration": 1.52, "audio": false}, "mode": "overwrite", "at": r.start(*i) + 0.48, "track": "V2"}})).collect();
        r.did("batch", json!({"ops": ops, "label": "B-roll"}));
    }),
    ("whooshes", "前三个切点各放一个“嗖”", |r| {
        let ops: Vec<Value> = (1..4).map(|i| json!({"tool": "place", "args": {"source": r.media("sfx"), "mode": "overwrite", "at": r.start(i) - 0.2, "audio_track": "A4"}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Whooshes"}));
    }),
    ("compound_back", "把复合片段拆回去", |r| {
        r.person("compound", json!({"op": "create", "clips": [r.at(1), r.at(2)], "name": "山"}));
        r.did("compound", json!({"op": "decompose", "clip": r.at(1)}));
    }),
    // ---------------------------------------------------------------- words
    ("places", "四个镜头开头各写地名", |r| {
        let ops: Vec<Value> = ["湖边", "山口", "村子", "码头"].iter().enumerate().map(|(i, t)| json!({"tool": "title", "args": {"op": "add", "text": t, "at": r.start(i + 1) + 0.2, "dur": 1.6}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Places"}));
    }),
    ("dressed_title", "标题大一点，黄色，加描边和阴影", |r| {
        let s = r.seq();
        let t = s.video.iter().flat_map(|t| &t.clips).find(|c| c.kind == pn_model::ClipKind::Title).unwrap().id;
        r.did("param_set", json!({"target": format!("title:{t}"), "values": {"size": 140, "color": [1.0, 0.85, 0.2, 1.0], "stroke_width": 4, "shadow": true}}));
    }),
    ("yellow_subs", "字幕都变黄，字大一点", |r| {
        three_subtitles(r);
        r.did("subtitle", json!({"op": "style", "track": "S1", "values": {"color": [1.0, 0.9, 0.2, 1.0], "size": 64}}));
    }),
    ("subs_fixed", "三条字幕的字都改一改", |r| {
        three_subtitles(r);
        for (i, t) in ["上路", "大雾", "终于到了"].iter().enumerate() {
            let c = r.seq().subs[0].clips[i].id;
            r.did("subtitle", json!({"op": "set", "clip": format!("clip:{c}"), "text": t}));
        }
    }),
    // ---------------------------------------------------------------- pictures
    ("corner", "第一段空镜做成右上角的小窗，转 3 度", |r| {
        r.did("param_set", json!({"target": r.over(0), "values": {"zoom": [0.35, 0.35], "position": [560, -300], "rotation": 3}}));
    }),
    ("half", "第二段空镜只露右半边", |r| {
        r.did("crop", json!({"op": "set", "clips": [r.over(1)], "left": 50}));
    }),
    ("over_fades", "两段空镜都淡入淡出，80% 不透明", |r| {
        r.did("fade", json!({"op": "set", "clips": [r.over(0), r.over(1)], "in": "8f", "out": "8f"}));
        r.did("param_set", json!({"targets": [r.over(0), r.over(1)], "values": {"opacity": 80}}));
    }),
    ("upright", "改成竖屏，每个镜头重新构图", |r| {
        r.did("timeline", json!({"op": "settings", "values": {"size": [1080, 1920]}}));
        let ops: Vec<Value> = [(0, -120), (1, 200), (2, 0), (3, 90), (4, -300), (5, 60)].iter().filter(|x| x.1 != 0).map(|(i, x)| json!({"tool": "param_set", "args": {"target": r.at(*i), "values": {"position": [x, 0]}}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Reframe"}));
    }),
    ("key_green", "把第二段空镜的蓝天抠掉", |r| {
        r.did("fx", json!({"op": "add", "target": r.over(1), "type": "chroma_key", "values": {"color": [0.2, 0.4, 0.9, 1.0]}}));
    }),
    ("dusk", "第四个镜头调成黄昏", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 1.15, "temp": 1800, "tint": 8, "saturation": 60, "highlights": -20, "shadows": 12}}));
    }),
    ("cooler_three", "第一、二、三个镜头都冷一点，第三个再暗一点", |r| {
        r.did("param_set", json!({"targets": [r.node(0), r.node(1), r.node(2)], "values": {"temp": -600}}));
        r.did("param_set", json!({"target": r.node(2), "values": {"exposure": -0.3}}));
    }),
    // ---------------------------------------------------------------- sound, tracks, marks
    ("music_shape", "音乐：两秒进来，说话时压低，最后再起来", |r| {
        let a = r.sound(1, 0);
        for (t, v) in [(0.0, -40.0), (2.0, 0.0), (3.6, 0.0), (4.0, -14.0), (16.0, -14.0), (17.0, 0.0)] {
            r.did("keyframe", json!({"op": "add", "target": a, "param": "volume", "at": t, "value": v}));
        }
    }),
    ("voice", "旁白：降噪，加压缩", |r| {
        for k in ["noise_reduction", "compressor"] {
            r.did("fx", json!({"op": "add", "target": r.sound(2, 0), "type": k}));
        }
    }),
    ("chapters", "三个章节标记，写名字，红色", |r| {
        for (i, n) in [(0, "出发"), (2, "山里"), (4, "海边")] {
            r.did("marker", json!({"op": "add", "at": r.start(i), "name": n, "color": "orange"}));
        }
    }),
    ("track_tidy", "把 A3 叫“旁白”，V2 锁上", |r| {
        r.did("track", json!({"op": "set", "track": "A3", "values": {"name": "旁白"}}));
        r.did("track", json!({"op": "set", "track": "V2", "values": {"locked": true}}));
    }),
    ("whole_day", "剪掉第三个，开头淡入，第二个提亮，加片尾", |r| {
        let end = r.seq().video[0].end().secs();
        let ops = json!([
            {"tool": "edit", "args": {"op": "ripple_delete", "clips": [r.at(2)]}},
            {"tool": "fade", "args": {"op": "set", "clips": [r.at(0)], "in": "12f"}},
            {"tool": "param_set", "args": {"target": r.node(1), "values": {"exposure": 0.4}}},
            {"tool": "param_set", "args": {"target": r.node(3), "values": {"exposure": 0.2}}},
            {"tool": "title", "args": {"op": "add", "text": "谢谢观看", "at": end - 5.0, "dur": 2}},
        ]);
        r.did("batch", json!({"ops": ops, "label": "Finish"}));
    }),
];
/// Looked at because of what was seen in the first ones.
const CLOSER: &[Wish] = &[
    ("y_exposure_contrast", "两个值", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2}}));
    }),
    ("y_highlights", "高光", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"highlights": -20}}));
    }),
    ("y_three", "三个值", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60}}));
    }),
    ("y_plain4", "四个值", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "tint": 8}}));
    }),
    ("y_plain4_first", "第一个镜头四个值", |r| {
        r.did("param_set", json!({"target": r.node(0), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "tint": 8}}));
    }),
    ("y_clip4", "片段的四个值", |r| {
        r.did("param_set", json!({"target": r.at(3), "values": {"opacity": 80, "rotation": 2, "zoom": [1.2, 1.2], "position": [20, 0]}}));
    }),
    ("x_grade4", "四个值一次", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "highlights": -20}}));
    }),
    ("x_grade5", "五个值一次", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "highlights": -20, "shadows": 12}}));
    }),
    ("x_grade6", "六个值一次", |r| {
        r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "highlights": -20, "shadows": 12, "tint": 8}}));
    }),
    ("x_two_del", "一次删两段", |r| {
        r.did("batch", json!({"ops": [{"tool": "edit", "args": {"op": "ripple_delete", "clips": [r.at(1)]}}, {"tool": "edit", "args": {"op": "ripple_delete", "clips": [r.at(3)]}}]}));
    }),
    ("x_two_titles", "一次加两个标题", |r| {
        r.did("batch", json!({"ops": [{"tool": "title", "args": {"op": "add", "text": "海", "at": 6.2, "dur": 1.6}}, {"tool": "title", "args": {"op": "add", "text": "山", "at": 12.2, "dur": 1.6}}]}));
    }),
    ("x_two_fast", "一次两段加速", |r| {
        r.did("batch", json!({"ops": [{"tool": "speed", "args": {"op": "set", "clips": [r.at(1)], "speed": 2, "ripple": true}}, {"tool": "speed", "args": {"op": "set", "clips": [r.at(3)], "speed": 2, "ripple": true}}]}));
    }),
    ("x_two_half", "一次两段半透明", |r| {
        r.did("batch", json!({"ops": [{"tool": "param_set", "args": {"target": r.at(1), "values": {"opacity": 50}}}, {"tool": "param_set", "args": {"target": r.at(3), "values": {"opacity": 50}}}]}));
    }),
    ("x_long_batch", "一次做十五件不同的事", |r| {
        let end = r.seq().video[0].end().secs();
        let ops = json!([
            {"tool": "param_set", "args": {"target": r.node(0), "values": {"exposure": 0.2}}},
            {"tool": "fade", "args": {"op": "set", "clips": [r.at(0)], "in": "12f"}},
            {"tool": "param_set", "args": {"target": r.node(1), "values": {"contrast": 0.2}}},
            {"tool": "transition", "args": {"op": "set", "edits": [format!("{}.head", r.at(1))], "type": "cross_dissolve", "dur": "8f"}},
            {"tool": "param_set", "args": {"target": r.at(2), "values": {"opacity": 80}}},
            {"tool": "marker", "args": {"op": "add", "at": 4.0, "name": "一"}},
            {"tool": "param_set", "args": {"target": r.node(2), "values": {"saturation": 60}}},
            {"tool": "fx", "args": {"op": "add", "target": r.at(3), "type": "vignette"}},
            {"tool": "param_set", "args": {"target": r.node(3), "values": {"tint": 6}}},
            {"tool": "title", "args": {"op": "add", "text": "海", "at": 6.2, "dur": 1.6}},
            {"tool": "param_set", "args": {"target": r.node(4), "values": {"exposure": -0.2}}},
            {"tool": "edit", "args": {"op": "disable", "clips": [r.over(0)]}},
            {"tool": "param_set", "args": {"target": r.at(4), "values": {"rotation": 2}}},
            {"tool": "fade", "args": {"op": "set", "clips": [r.at(5)], "out": "12f"}},
            {"tool": "marker", "args": {"op": "add", "at": end - 1.0, "name": "尾"}},
        ]);
        r.did("batch", json!({"ops": ops, "label": "Finish"}));
    }),
    ("x_marks", "三个标记，名字各不相同", |r| {
        for (i, n) in [(0, "出发"), (2, "山里"), (4, "海边")] {
            r.did("marker", json!({"op": "add", "at": r.start(i) + 0.4, "name": n}));
        }
    }),
    ("x_mute", "把音乐那条轨静音", |r| {
        r.did("track", json!({"op": "set", "track": "A2", "values": {"muted": true}}));
    }),
    ("x_hide", "把 V2 藏起来", |r| {
        r.did("track", json!({"op": "set", "track": "V2", "values": {"muted": true}}));
    }),
    ("x_over_gone", "第二段空镜删掉", |r| {
        r.did("edit", json!({"op": "delete", "clips": [r.over(1)]}));
    }),
    ("x_over_short", "第一段空镜剪短半秒", |r| {
        r.did("trim", json!({"op": "resize", "clip": r.over(0), "edge": "tail", "delta": "-12f"}));
    }),
    ("x_over_back", "第二段空镜往前挪一秒", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.over(1)], "dt": -1.0}));
    }),
    ("x_title_later", "标题晚一秒出来", |r| {
        let t = r.seq().video[1].clips[0].id;
        r.did("edit", json!({"op": "move", "clips": [format!("clip:{t}")], "dt": 1.0}));
    }),
    ("x_voice_later", "旁白晚半秒", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.sound(2, 0)], "dt": 0.48}));
    }),
    ("x_voice_up", "旁白挪到 A4", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.sound(2, 0)], "dt": 0, "dtrack": 1}));
    }),
    ("x_shot_up", "第六个镜头抬到 V2", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(5)], "dt": 0, "dtrack": 1, "linked": false}));
    }),
    ("x_swap_by_move", "第五个镜头放到第四个前面", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": r.start(3), "mode": "insert"}));
    }),
    ("x_fourth_over", "第四个镜头往前挪半秒，盖住第三个的尾巴", |r| {
        r.did("edit", json!({"op": "move", "clips": [r.at(3)], "dt": -0.52, "mode": "overwrite"}));
    }),
    ("x_drop_over", "第 13 秒起在 V2 上盖一段", |r| {
        r.did("place", json!({"source": {"media": r.media("DSC_2101"), "in": 0.4, "duration": 1.6, "audio": false}, "mode": "overwrite", "at": 13, "track": "V2"}));
    }),
    ("x_invert", "蒙版反过来", |r| {
        let w = circled(r);
        r.did("grade_node", json!({"op": "window_set", "window": format!("window:{w}"), "invert": true}));
    }),
    ("x_mask_moved", "已有的圆挪到左边，大一点", |r| {
        let w = circled(r);
        r.did("param_set", json!({"target": format!("window:{w}"), "values": {"center": [0.3, 0.4], "size": [0.3, 0.3]}}));
    }),
    ("x_mask_upright", "竖屏的片子：圈住中间", |r| {
        r.person("timeline", json!({"op": "settings", "values": {"size": [1080, 1920]}}));
        let n = r.new_node(&r.at(1), "圈");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "circle", "values": {"center": [0.4, 0.4], "size": [0.2, 0.15]}}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(1)), "values": {"exposure": 0.6}}));
    }),
    ("x_gradient", "第二个镜头：上面拉一道渐变压暗", |r| {
        let n = r.new_node(&r.at(1), "天");
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "gradient", "values": {"center": [0.5, 0.3], "rotation": 10}}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(1)), "values": {"exposure": -0.6}}));
    }),
    ("x_gapless", "无间隙的片子：第三个镜头不要", |r| {
        r.person("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
        r.did("edit", json!({"op": "ripple_delete", "clips": [r.at(2)]}));
    }),
    ("x_gapless_move", "无间隙的片子：第五个镜头放第二", |r| {
        r.person("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
        r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": r.start(1), "mode": "insert"}));
    }),
    ("x_gapless_trim", "无间隙的片子：第二个镜头剪短 12 帧", |r| {
        r.person("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
        r.did("trim", json!({"op": "ripple", "clip": r.at(1), "edge": "tail", "delta": "-12f"}));
    }),
];
/// The person has a circle on the second shot: its number.
fn circled(r: &Rig) -> u64 {
    r.person("grade_node", json!({"op": "add", "clip": r.at(1), "kind": "corrector", "label": "圈"}));
    let n = r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
    r.person("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "circle"}));
    r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id
}
const PHOTOS: &[Wish] = &[
    ("p_face", "第一张：圈住脸，亮一点、清楚一点、淡一点", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "radial", "points": [[0.5, 0.35], [0.66, 0.56]], "values": {"exposure": 0.4, "clarity": 15, "saturation": -10}}));
    }),
    ("p_not_face", "第二张：脸以外压暗", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(1)], "part": "radial", "points": [[0.5, 0.4], [0.75, 0.7]], "invert": true, "values": {"exposure": -0.7}}));
    }),
    ("p_minus", "第一张：上面渐变压暗，再把脸减掉", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "linear", "points": [[0.5, 0.02], [0.5, 0.6]], "values": {"exposure": -0.8}}));
        let n = r.seq().clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "mask": format!("node:{}/{n}", r.clip(0)), "join": "subtract", "part": "radial", "points": [[0.5, 0.35], [0.66, 0.56]]}));
    }),
    ("p_second", "第一张已经有个蒙版，再加一个：下面压暗", |r| {
        r.person("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "radial", "points": [[0.5, 0.35], [0.66, 0.56]], "values": {"exposure": 0.4}}));
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "linear", "points": [[0.5, 0.95], [0.5, 0.6]], "values": {"exposure": -0.6, "temp": -20}}));
    }),
    ("p_changed", "第一张的蒙版再亮一点", |r| {
        r.person("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "radial", "points": [[0.5, 0.35], [0.66, 0.56]], "values": {"exposure": 0.4}}));
        let n = r.seq().clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(0)), "values": {"exposure": 0.8}}));
    }),
    ("p_on_turned", "第三张：转过、裁过的照片上面拉一道渐变", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.at(2)], "values": {"turn": {"add": 90}}}));
        r.person("photo", json!({"op": "edit", "ids": [r.at(2)], "values": {"crop": [0.1, 0.1, 0.7, 0.6]}}));
        r.did("photo", json!({"op": "mask", "ids": [r.at(2)], "part": "linear", "points": [[0.4, 0.15], [0.4, 0.5]], "values": {"exposure": -0.9}}));
    }),
    ("p_level", "第四张：转正 -2.4 度，裁成 16:9", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(3)], "values": {"straighten": -2.4, "aspect": "16:9"}}));
    }),
    ("p_own", "四张各调各的亮度", |r| {
        let ops: Vec<Value> = [(0, 0.3), (1, -0.2), (2, 0.7), (3, 0.15)].iter().map(|(i, v)| json!({"tool": "photo", "args": {"op": "edit", "ids": [r.at(*i)], "values": {"exposure": v}}})).collect();
        r.did("batch", json!({"ops": ops, "label": "Balance"}));
    }),
    ("p_skin", "第二张：皮肤亮一点，蓝色偏青，绿色淡一点", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(1)], "values": {"orange_luminance": 18, "orange_saturation": -12, "blue_hue": -20, "green_saturation": -30}}));
    }),
    ("p_film", "四张都加颗粒和暗角", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0), r.at(1), r.at(2), r.at(3)], "values": {"grain": 30, "vignette": -25}}));
    }),
    ("p_raws", "两张 RAW 都调到 6500K，提一点阴影", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(2), r.at(3)], "values": {"raw_temperature": 6500, "shadows": 30}}));
    }),
    ("p_turned", "第三张：转 90 度，再左右翻", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(2)], "values": {"turn": {"add": 90}}}));
        r.did("photo", json!({"op": "edit", "ids": [r.at(2)], "values": {"flip_h": true}}));
    }),
    ("p_bw", "第一张：黑白，对比强一点，暗角", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"black_and_white": 100, "contrast": 1.3, "vignette": -30}}));
    }),
    ("p_toned", "第四张：暗部偏青，亮部偏橙", |r| {
        r.did("photo", json!({"op": "edit", "ids": [r.at(3)], "values": {"lift": [-0.02, 0.0, 0.02, 0.0], "gain": [1.06, 1.0, 0.94, 1.0]}}));
    }),
    ("p_subject", "第一张：人提亮", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "subject", "values": {"exposure": 0.5}}));
    }),
    ("p_marks", "前两张四星，第三张标成不要", |r| {
        r.did("photo", json!({"op": "tag", "ids": [r.at(0), r.at(1)], "rating": 4}));
        r.did("photo", json!({"op": "tag", "ids": [r.at(2)], "flags": ["reject"]}));
    }),
    ("p_twice", "第一张：先提亮，看了看，再提一点，又加对比", |r| {
        for v in [0.3, 0.5] {
            r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"exposure": v}}));
        }
        r.did("photo", json!({"op": "edit", "ids": [r.at(0)], "values": {"contrast": 1.2, "highlights": -25}}));
    }),
];
