//! Parameters of titles and subtitles, their animations and their built-in presets. Append only, like every schema table.
use crate::params::ParamDef;
use crate::params::ParamType::{Vec3, Vec4};
use crate::schemas::{TitlePreset, ang, ch, col, f, int, on, p, tt, txt, v2};

const U: [f32; 2] = [0., 1.];
const ALIGN: &[&str] = &["left", "center", "right", "justify"];
const VALIGN: &[&str] = &["top", "middle", "bottom"];
/// What words of a caption do while they are said (`Clip::words`).
const WORD_ANIM: &[&str] = &["none", "highlight", "karaoke", "field", "pop", "build"];
const ROLL: &[&str] = &["none", "roll_up", "crawl_left"];
const DIRECTION: &[&str] = &["horizontal", "vertical"];
const BREAKING: &[&str] = &["normal", "strict", "loose", "anywhere"];
const BALANCE: &[&str] = &["auto", "even", "fill"];
const FILL: &[&str] = &["solid", "linear", "radial"];
const FRAME_FIT: &[&str] = &["overflow", "shrink"];
const PATH: &[&str] = &["none", "circle", "points"];
const SCOPE: &[&str] = &["title", "line", "word", "character"];
const STROKE_FILL: &[&str] = &["solid", "gradient"];
const BOX_SCOPE: &[&str] = &["title", "line"];
const UNIT: &[&str] = &["auto", "title", "line", "word", "character"];
const ORDER: &[&str] = &["forward", "backward", "center", "edges", "random"];
const EASE: &[&str] = &["auto", "linear", "ease_out", "ease_in_out", "overshoot", "elastic", "bounce"];

/// An animation and what it does.
pub struct TitleAnim {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// What moves when `anim_unit` is auto.
    pub unit: &'static str,
}
const fn a(id: &'static str, en: &'static str, zh: &'static str, unit: &'static str) -> TitleAnim {
    TitleAnim { id, en, zh, unit }
}
/// Entrances and exits: the choices of `anim_in` and `anim_out`.
pub const TITLE_ANIMS: &[TitleAnim] = &[
    a("none", "None", "无", "title"),
    a("fade", "Fade", "淡入淡出", "title"),
    a("rise", "Rise", "上升", "line"),
    a("drop", "Drop", "落下", "character"),
    a("slide_left", "Slide left", "向左滑", "line"),
    a("slide_right", "Slide right", "向右滑", "line"),
    a("scale", "Scale", "缩放", "character"),
    a("blur", "Blur", "模糊", "character"),
    a("typewriter", "Typewriter", "打字机", "character"),
    a("track_in", "Track in", "字距展开", "character"),
    a("wipe", "Wipe", "擦除", "line"),
    a("word_rise", "Word rise", "逐词上升", "word"),
    a("char_fade", "Letters fade", "逐字淡入", "character"),
    a("char_rise", "Letters rise", "逐字上升", "character"),
    a("bounce", "Bounce", "弹跳落下", "character"),
    a("pop", "Pop", "逐字弹出", "character"),
    a("word_pop", "Word pop", "逐词弹出", "word"),
    a("impact", "Impact", "重击", "title"),
    a("word_impact", "Word impact", "逐词重击", "word"),
    a("spin", "Spin", "旋入", "character"),
    a("flip", "Flip", "翻转", "character"),
    a("swing", "Swing", "摆入", "line"),
    a("reveal_up", "Reveal up", "遮罩上升", "line"),
    a("reveal_down", "Reveal down", "遮罩下降", "line"),
    a("reveal_words", "Words revealed", "逐词遮罩", "word"),
    a("reveal_letters", "Letters revealed", "逐字遮罩", "character"),
    a("wipe_center", "Wipe from the middle", "中心展开", "line"),
    a("wipe_up", "Wipe up", "向上擦除", "line"),
    a("defocus", "Defocus", "虚焦", "title"),
    a("stretch", "Stretch", "横向拉伸", "character"),
    a("squash", "Squash", "竖向压缩", "character"),
    a("wave_in", "Wave in", "波浪", "character"),
    a("scatter", "Scatter", "散落聚合", "character"),
    a("random_fade", "Random fade", "随机淡入", "character"),
    a("flicker", "Flicker", "霓虹点亮", "character"),
    a("glitch", "Glitch", "故障", "character"),
    a("typewriter_cursor", "Typewriter with cursor", "打字机光标", "character"),
    a("decode", "Decode", "解码", "character"),
    a("slide_up", "Slide up", "整体上滑", "title"),
    a("slide_down", "Slide down", "整体下滑", "title"),
    a("alternate", "Alternate", "左右交错", "line"),
    a("gather", "Gather", "字距收拢", "character"),
    a("zoom_in", "Zoom in", "推近淡入", "title"),
    a("zoom_out", "Zoom out", "拉远淡入", "title"),
    a("rubber", "Rubber", "橡皮筋", "word"),
    a("tilt", "Tilt", "倾斜扶正", "line"),
];
const ANIM: &[&str] = &names::<{ TITLE_ANIMS.len() }>(TITLE_ANIMS);
/// Movements while a title stands: the choices of `anim_hold`.
pub const TITLE_HOLDS: &[TitleAnim] = &[
    a("none", "None", "无", "title"),
    a("push", "Slow push", "缓慢推近", "title"),
    a("spread", "Slow spread", "缓慢展开", "title"),
    a("breathe", "Breathe", "呼吸", "title"),
    a("pulse", "Pulse", "脉冲", "title"),
    a("heartbeat", "Heartbeat", "心跳", "title"),
    a("float", "Float", "漂浮", "title"),
    a("swing", "Swing", "摇摆", "title"),
    a("wave", "Wave", "波浪", "character"),
    a("hop", "Hop", "逐字跳动", "character"),
    a("shake", "Shake", "抖动", "title"),
    a("jitter", "Jitter", "手写抖动", "character"),
    a("wiggle", "Wiggle", "逐字摆动", "character"),
    a("blink", "Blink", "闪烁", "title"),
    a("neon", "Neon", "霓虹", "character"),
    a("shimmer", "Shimmer", "扫光", "title"),
];
const HOLD: &[&str] = &names::<{ TITLE_HOLDS.len() }>(TITLE_HOLDS);
const fn names<const N: usize>(t: &[TitleAnim]) -> [&'static str; N] {
    assert!(t.len() == N);
    let mut o = [""; N];
    let mut i = 0;
    while i < N {
        o[i] = t[i].id;
        i += 1
    }
    o
}

/// Shapes of the bevels of letters that are bodies.
pub const D3_EDGE: &[&str] = &["flat", "round", "hollow", "step"];
pub(crate) static TITLE: [ParamDef; tt::COUNT] = [
    txt("text", "Text", "文字", "text"),
    txt("font", "Font", "字体", "text"),
    int("weight", "Weight", "字重", 600., [100., 900.], "text"),
    on("italic", "Italic", "斜体", false, "text"),
    f("size", "Font Size", "字号", 72., [1., 2000.], [8., 400.], "pt@1080", "text"),
    col("color", "Colour", "颜色", [1.; 4], "text"),
    ch("align", "Align", "对齐", ALIGN, 1, "layout"),
    ch("valign", "Vertical Align", "垂直对齐", VALIGN, 1, "layout"),
    v2("position", "Position", "位置", [0.5, 0.5], [-4., 5.], U, "", "layout"),
    f("max_width", "Max Width", "最大宽度", 0.9, [0.05, 4.], [0.1, 1.], "", "layout"),
    f("tracking", "Tracking", "字距", 0., [-200., 1000.], [-50., 200.], "", "layout"),
    f("line_spacing", "Line Spacing", "行距", 1.15, [0.2, 5.], [0.8, 2.], "", "layout"),
    f("stroke_width", "Stroke", "描边", 0., [0., 100.], [0., 20.], "pt", "stroke"),
    col("stroke_color", "Stroke Colour", "描边颜色", [0., 0., 0., 1.], "stroke"),
    on("shadow", "Shadow", "阴影", false, "shadow"),
    v2("shadow_offset", "Shadow Offset", "阴影偏移", [0., 4.], [-500., 500.], [-50., 50.], "pt", "shadow"),
    f("shadow_blur", "Shadow Blur", "阴影模糊", 12., [0., 300.], [0., 60.], "pt", "shadow"),
    col("shadow_color", "Shadow Colour", "阴影颜色", [0., 0., 0., 0.6], "shadow"),
    on("box", "Background Box", "背景框", false, "box"),
    col("box_color", "Background Colour", "背景颜色", [0., 0., 0., 0.6], "box"),
    v2("box_pad", "Background Padding", "背景边距", [28., 14.], [0., 1000.], [0., 100.], "pt", "box"),
    f("box_radius", "Background Radius", "背景圆角", 8., [0., 500.], [0., 60.], "pt", "box"),
    on("line", "Accent Line", "装饰线", false, "line"),
    col("line_color", "Accent Line Colour", "装饰线颜色", [1.; 4], "line"),
    f("line_width", "Accent Line Width", "装饰线粗细", 4., [0.5, 100.], [1., 20.], "pt", "line"),
    ch("anim_in", "Animate In", "入场动画", ANIM, 0, "animation"),
    f("anim_in_dur", "In Duration", "入场时长", 0.6, [0.02, 10.], [0.1, 3.], "s", "animation"),
    ch("anim_out", "Animate Out", "出场动画", ANIM, 0, "animation"),
    f("anim_out_dur", "Out Duration", "出场时长", 0.5, [0.02, 10.], [0.1, 3.], "s", "animation"),
    ch("roll", "Roll / Crawl", "滚动字幕", ROLL, 0, "roll"),
    on("uppercase", "Uppercase", "全部大写", false, "text"),
    ch("word_anim", "Words", "逐词", WORD_ANIM, 0, "words"),
    col("word_color", "Word Colour", "逐词颜色", [1., 0.82, 0.2, 1.], "words"),
    // --- appended for rich text
    txt("features", "Font Features", "字体特性", "text"),
    txt("axes", "Font Axes", "可变字体轴", "text"),
    ch("direction", "Text Direction", "文字方向", DIRECTION, 0, "layout"),
    ch("line_breaking", "Line Breaking", "换行规则", BREAKING, 0, "layout"),
    f("cjk_spacing", "CJK–Latin Spacing", "中西文间距", 125., [0., 500.], [0., 250.], "", "layout"),
    f("para_spacing", "Paragraph Spacing", "段距", 0., [-2., 10.], [0., 2.], "em", "layout"),
    ch("fill", "Fill", "填充", FILL, 0, "fill"),
    col("color2", "Second Colour", "第二颜色", [1., 0.62, 0.2, 1.], "fill"),
    ang("fill_angle", "Gradient Angle", "渐变角度", 90., "fill"),
    ch("fill_scope", "Gradient Over", "渐变范围", SCOPE, 0, "fill"),
    v2("fill_range", "Gradient Range", "渐变起止", [0., 1.], [-4., 5.], [-1., 2.], "", "fill"),
    txt("fill_stops", "Gradient Stops", "渐变色标", "fill"),
    ch("stroke_fill", "Stroke Fill", "描边填充", STROKE_FILL, 0, "stroke"),
    col("stroke_color_b", "Stroke Second Colour", "描边第二颜色", [0.5, 0.5, 0.5, 1.], "stroke"),
    f("stroke2_width", "Second Stroke", "第二描边", 0., [0., 100.], [0., 20.], "pt", "stroke"),
    col("stroke2_color", "Second Stroke Colour", "第二描边颜色", [1.; 4], "stroke"),
    f("stroke3_width", "Third Stroke", "第三描边", 0., [0., 100.], [0., 20.], "pt", "stroke"),
    col("stroke3_color", "Third Stroke Colour", "第三描边颜色", [0., 0., 0., 1.], "stroke"),
    on("inner", "Inner Shadow", "内阴影", false, "inner"),
    v2("inner_offset", "Inner Shadow Offset", "内阴影偏移", [0., 2.], [-200., 200.], [-20., 20.], "pt", "inner"),
    f("inner_blur", "Inner Shadow Blur", "内阴影模糊", 4., [0., 100.], [0., 30.], "pt", "inner"),
    col("inner_color", "Inner Shadow Colour", "内阴影颜色", [0., 0., 0., 0.6], "inner"),
    on("glow", "Glow", "发光", false, "glow"),
    col("glow_color", "Glow Colour", "发光颜色", [0.35, 0.75, 1., 1.], "glow"),
    f("glow_radius", "Glow Radius", "发光半径", 24., [1., 300.], [2., 80.], "pt", "glow"),
    f("glow_strength", "Glow Strength", "发光强度", 100., [0., 400.], [0., 200.], "%", "glow"),
    on("bevel", "Bevel", "斜面", false, "bevel"),
    f("bevel_size", "Bevel Size", "斜面大小", 4., [0.5, 50.], [1., 20.], "pt", "bevel"),
    ang("bevel_angle", "Bevel Light", "斜面光角度", -120., "bevel"),
    f("bevel_strength", "Bevel Strength", "斜面强度", 60., [0., 100.], [0., 100.], "%", "bevel"),
    ch("box_scope", "Background Around", "背景范围", BOX_SCOPE, 0, "box"),
    f("box_stroke", "Background Outline", "背景描边", 0., [0., 50.], [0., 10.], "pt", "box"),
    col("box_stroke_color", "Background Outline Colour", "背景描边颜色", [1.; 4], "box"),
    ch("anim_unit", "Animate By", "动画单位", UNIT, 0, "animation"),
    ch("anim_order", "Order", "动画次序", ORDER, 0, "animation"),
    f("anim_spread", "Stagger", "错开程度", 100., [0., 200.], [0., 200.], "%", "animation"),
    ch("anim_ease", "Easing", "缓动", EASE, 0, "animation"),
    f("anim_amount", "Animation Amount", "动画幅度", 100., [0., 400.], [0., 200.], "%", "animation"),
    ch("anim_hold", "While It Stands", "停留动画", HOLD, 0, "hold"),
    f("hold_period", "Period", "周期", 1.6, [0.05, 60.], [0.2, 6.], "s", "hold"),
    f("hold_amount", "Hold Amount", "停留幅度", 100., [0., 400.], [0., 200.], "%", "hold"),
    v2("write_on", "Write On", "书写范围", [0., 1.], U, U, "", "letters"),
    v2("unit_offset", "Unit Offset", "逐单位偏移", [0., 0.], [-50., 50.], [-3., 3.], "em", "letters"),
    v2("unit_scale", "Unit Scale", "逐单位缩放", [1., 1.], [-20., 20.], [0., 3.], "", "letters"),
    ang("unit_rotation", "Unit Rotation", "逐单位旋转", 0., "letters"),
    f("unit_opacity", "Unit Opacity", "逐单位不透明度", 100., [0., 100.], [0., 100.], "%", "letters"),
    f("unit_blur", "Unit Blur", "逐单位模糊", 0., [0., 4.], [0., 1.], "em", "letters"),
    f("unit_delay", "Unit Delay", "逐单位延迟", 0., [-5., 5.], [0., 0.5], "s", "letters"),
    v2("roll_hold", "Hold at Start and End", "首尾停留", [0., 0.], [0., 60.], [0., 5.], "s", "roll"),
    on("roll_snap", "Whole Pixels per Frame", "整像素滚动", false, "roll"),
    ch("line_balance", "Line Balance", "行长均衡", BALANCE, 0, "layout"),
    f("shadow_strength", "Shadow Strength", "阴影强度", 100., [0., 1600.], [0., 400.], "%", "shadow"),
    // the lines under the first one beside an accent line. The defaults are what they have always been: titles that were stored say nothing
    int("second_weight", "Second Line Weight (0 = auto)", "次行字重 (0 = 自动)", 0., [0., 900.], "line"),
    f("second_size", "Second Line Size", "次行字号", 62., [10., 400.], [30., 100.], "%", "line"),
    f("second_opacity", "Second Line Opacity", "次行不透明度", 82., [0., 100.], [0., 100.], "%", "line"),
    // letters along a path
    ch("path", "Path", "路径", PATH, 0, "path"),
    f("path_radius", "Path Radius", "路径半径", 0.3, [-4., 4.], [-1., 1.], "", "path"),
    f("path_offset", "Along the Path", "沿路径移动", 0., [-1000., 1000.], [-100., 100.], "%", "path"),
    txt("path_points", "Path Points", "路径控制点", "path"),
    // a frame that the text stands in; 0: it is as high as it is
    f("frame_height", "Frame Height", "文本框高度", 0., [0., 4.], U, "", "layout"),
    ch("frame_fit", "Too Much Text", "文字放不下时", FRAME_FIT, 0, "layout"),
    // letters as bodies in space: what is drawn around flat letters (strokes, boxes, glow) is not drawn then
    on("d3", "3D", "三维", false, "d3"),
    f("d3_depth", "Extrusion Depth", "凸出深度", 60., [0., 4000.], [0., 300.], "px@1080", "d3"),
    f("d3_bevel", "Bevel", "斜面", 4., [0., 400.], [0., 40.], "px@1080", "d3"),
    ch("d3_edge", "Bevel Shape", "斜面形状", D3_EDGE, 1, "d3"),
    on("d3_both", "Bevel at the Back Too", "背面也做斜面", false, "d3"),
    col("d3_side", "Side Colour", "侧面颜色", [0.55, 0.57, 0.6, 1.], "d3"),
    col("d3_bevel_color", "Bevel Colour", "斜面颜色", [0.9, 0.91, 0.93, 1.], "d3"),
    col("d3_back", "Back Colour", "背面颜色", [0.4, 0.42, 0.45, 1.], "d3"),
    p("d3_rough", "Roughness: Front, Sides, Bevel, Back", "粗糙度：正面、侧面、斜面、背面", Vec4, [45., 45., 25., 60.], [0., 100.], [0., 100.], "%", "d3"),
    p("d3_metal", "Metal: Front, Sides, Bevel, Back", "金属度：正面、侧面、斜面、背面", Vec4, [0., 0., 0., 0.], [0., 100.], [0., 100.], "%", "d3"),
    p("d3_turn", "Rotation in Space", "空间旋转", Vec3, [0., 0., 0., 0.], [-36000., 36000.], [-180., 180.], "°", "d3"),
    f("d3_away", "Farther Away", "纵深", 0., [-32768., 32768.], [-1000., 1000.], "px@1080", "d3"),
    f("d3_fov", "Field of View", "视角", 40., [1., 150.], [10., 120.], "°", "d3_camera"),
    f("d3_lens", "Diameter of the Lens (0 = all sharp)", "光圈直径（0 为全清晰）", 0., [0., 4000.], [0., 200.], "px@1080", "d3_camera"),
    v2("d3_light", "Light From: Right, Above", "光来自：右方、上方", [-35., 40.], [-180., 180.], [-90., 90.], "°", "d3_light"),
    col("d3_light_color", "Light Colour", "灯光颜色", [1.; 4], "d3_light"),
    f("d3_light_gain", "Light Strength", "灯光强度", 0.9, [0., 1000.], [0., 4.], "", "d3_light"),
    f("d3_light_size", "Softness of Shadows", "阴影柔化", 4., [0., 90.], [0., 30.], "°", "d3_light"),
    f("d3_ambient", "Light From Everywhere", "环境光", 25., [0., 400.], [0., 100.], "%", "d3_light"),
    on("d3_shadow", "Shadows", "阴影", true, "d3_light"),
    on("d3_wall", "Shadow on a Wall Behind", "投影到后方墙面", true, "d3_light"),
    f("d3_wall_away", "Distance of the Wall", "墙面距离", 30., [0., 32768.], [0., 400.], "px@1080", "d3_light"),
    f("d3_wall_dark", "Shadow on the Wall", "墙面阴影浓度", 55., [0., 100.], [0., 100.], "%", "d3_light"),
    f("d3_mirror", "Surroundings in Them", "环境反射", 40., [0., 400.], [0., 100.], "%", "d3_light"),
    v2("unit_turn", "Unit Turn in Space: Up, Right", "逐单位空间转动：上、右", [0., 0.], [-36000., 36000.], [-180., 180.], "°", "letters"),
    f("unit_away", "Unit Farther Away", "逐单位纵深", 0., [-100., 100.], [-4., 4.], "em", "letters"),
    int("d3_samples", "Samples per Pixel", "每像素采样", 32., [1., 1024.], "d3_camera"),
    f("d3_blur", "Motion Blur (share of a frame)", "运动模糊（一帧的份额）", 0., [0., 4.], U, "", "d3_camera"),
];

const fn preset(id: &'static str, en: &'static str, zh: &'static str, cat: &'static str, json: &'static str) -> TitlePreset {
    TitlePreset { id, en, zh, cat, json, tall: "", square: "" }
}
pub const TITLE_PRESETS: &[TitlePreset] = &[
    preset("basic", "Basic Title", "基础标题", "title", r#"{"text":"标题","size":96,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":19,"shadow_color":[0,0,0,0.52],"shadow_strength":750}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("cinematic", "Cinematic", "电影片名", "title", r#"{"text":"POUNCE","size":120,"weight":300,"tracking":320,"uppercase":1,"anim_in":9,"anim_in_dur":1.6,"anim_out":1,"anim_out_dur":0.8,"shadow":1,"shadow_offset":[0,2],"shadow_blur":24,"shadow_color":[0,0,0,0.54],"shadow_strength":1500}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("lower_third", "Lower Third", "下三分之一", "lower", r#"{"text":"姓名\n职务","size":58,"align":0,"valign":2,"position":[0.07,0.88],"line":1,"line_color":[1,0.62,0.2,1],"anim_in":2,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":15,"shadow_color":[0,0,0,0.72],"shadow_strength":1000}"#)
        .tall(r#"{"size":70,"shadow_blur":18}"#)
        .square(r#"{"size":62,"shadow_blur":16}"#),
    preset("location", "Location", "地点", "lower", r#"{"text":"新疆 · 赛里木湖","size":50,"weight":500,"align":0,"valign":2,"position":[0.06,0.9],"tracking":60,"anim_in":7,"anim_out":7,"shadow":1,"shadow_offset":[0,2],"shadow_blur":13,"shadow_color":[0,0,0,0.68],"shadow_strength":1000}"#)
        .tall(r#"{"size":60,"shadow_blur":16}"#)
        .square(r#"{"size":54,"shadow_blur":14}"#),
    preset("subtitle", "Subtitle", "字幕", "caption", r#"{"text":"字幕","size":46,"weight":500,"valign":2,"position":[0.5,0.93],"stroke_width":2.5,"shadow":1,"shadow_blur":6}"#)
        .tall(r#"{"size":58}"#)
        .square(r#"{"size":50}"#),
    preset("quote", "Quote", "引言", "title", r#"{"text":"“光是时间的笔触。”","size":64,"weight":400,"line_spacing":1.4,"anim_in":11,"anim_in_dur":1.4,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":13,"shadow_color":[0,0,0,0.56],"shadow_strength":800}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("boxed", "Boxed Caption", "色块标题", "caption", r#"{"text":"DAY 01","size":52,"weight":700,"box":1,"box_color":[1,0.62,0.2,1],"color":[0.08,0.08,0.08,1],"tracking":80,"anim_in":10,"anim_out":1}"#),
    preset("credits", "Rolling Credits", "片尾滚动", "credits", r#"{"text":"导演\n摄影\n剪辑\n调色","size":48,"line_spacing":1.8,"roll":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":12,"shadow_color":[0,0,0,0.64],"shadow_strength":900}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("typewriter", "Typewriter", "打字机", "lower", r#"{"text":"2026.11.24","size":48,"font":"Menlo","align":0,"valign":2,"position":[0.06,0.9],"anim_in":8,"anim_in_dur":1.2,"shadow":1,"shadow_offset":[0,2],"shadow_blur":12,"shadow_color":[0,0,0,0.64],"shadow_strength":900}"#)
        .tall(r#"{"size":54,"shadow_blur":14}"#),
    preset("elegant", "Elegant Serif", "典雅宋体", "title", r#"{"text":"山川岁月","font":"Songti SC","weight":700,"size":112,"tracking":220,"anim_in":7,"anim_in_dur":1.4,"anim_out":1,"anim_out_dur":0.8,"shadow":1,"shadow_offset":[0,2],"shadow_blur":20,"shadow_color":[0,0,0,0.6],"shadow_strength":900}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("minimal", "Minimal", "极简", "title", r#"{"text":"清晨","weight":200,"size":88,"tracking":400,"anim_in":28,"anim_in_dur":1.5,"anim_out":28,"anim_out_dur":0.9,"shadow":1,"shadow_offset":[0,2],"shadow_blur":13,"shadow_color":[0,0,0,0.6],"shadow_strength":1600}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("statement", "Statement", "大字宣言", "title", r#"{"text":"每一帧\n都值得","weight":900,"size":150,"line_spacing":1.08,"align":0,"position":[0.08,0.5],"anim_in":22,"anim_in_dur":0.9,"anim_out":22,"anim_out_dur":0.6,"shadow":1,"shadow_offset":[0,2],"shadow_blur":21,"shadow_color":[0,0,0,0.52],"shadow_strength":600}"#)
        .tall(r#"{"max_width":0.76}"#),
    preset("epic", "Epic Gold", "史诗金字", "title", r##"{"text":"长河落日","font":"Songti SC","weight":900,"size":150,"tracking":120,"fill":1,"fill_stops":"#fff6d0 0, #f0cd7a 0.38, #a8722a 0.52, #f7dc94 0.66, #7c4f17 1","fill_angle":90,"bevel":1,"bevel_size":3,"bevel_strength":55,"anim_in":43,"anim_in_dur":1.6,"anim_out":1,"anim_out_dur":0.8,"anim_hold":1,"shadow":1,"shadow_offset":[0,5],"shadow_blur":24,"shadow_color":[0,0,0,0.76],"shadow_strength":1500}"##)
        .tall(r#"{"max_width":0.72}"#),
    preset("gradient", "Gradient", "渐变标题", "title", r#"{"text":"渐变标题","weight":800,"size":128,"fill":1,"color":[0.42,0.85,1,1],"color2":[0.72,0.42,1,1],"fill_angle":0,"anim_in":25,"anim_in_dur":0.9,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":23,"shadow_color":[0,0,0,0.8],"shadow_strength":900}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("outline", "Outline", "空心描边", "title", r#"{"text":"空心","weight":900,"size":150,"tracking":40,"color":[1,1,1,0],"stroke_width":3,"stroke_color":[1,1,1,1],"anim_in":22,"anim_out":22,"shadow":1,"shadow_offset":[0,2],"shadow_blur":24,"shadow_color":[0,0,0,0.5],"shadow_strength":600}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("neon", "Neon", "霓虹", "title", r#"{"text":"夜色","weight":600,"size":128,"tracking":60,"font":"SF Pro Rounded","color":[0.93,1,1,1],"glow":1,"glow_color":[0,0.42,1,1],"glow_radius":46,"glow_strength":150,"inner":1,"inner_color":[0.2,0.85,1,0.7],"inner_offset":[0,0],"inner_blur":7,"anim_in":34,"anim_in_dur":1.1,"anim_out":34,"anim_out_dur":0.6,"anim_hold":14,"shadow":1,"shadow_offset":[0,2],"shadow_blur":38,"shadow_color":[0,0,0,0.58],"shadow_strength":700}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("glitch", "Glitch", "故障", "title", r#"{"text":"信号中断","weight":900,"size":132,"uppercase":1,"stroke_width":0,"anim_in":35,"anim_in_dur":0.8,"anim_out":35,"anim_out_dur":0.5,"inner":1,"inner_offset":[6,0],"inner_blur":0,"inner_color":[1,0.1,0.35,0.9],"shadow":1,"shadow_offset":[0,2],"shadow_blur":21,"shadow_color":[0,0,0,0.6],"shadow_strength":700}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("variety", "Variety Show", "综艺花字", "title", r#"{"text":"太好吃了吧！","weight":900,"size":132,"font":"Yuanti SC","color":[1,0.92,0.25,1],"fill":1,"color2":[1,0.55,0.12,1],"fill_angle":90,"stroke_width":9,"stroke_color":[0.32,0.07,0.01,1],"stroke2_width":5,"stroke2_color":[1,1,1,1],"shadow":1,"shadow_offset":[0,9],"shadow_blur":0,"shadow_color":[0,0,0,0.45],"anim_in":15,"anim_in_dur":0.7,"anim_out":15,"anim_out_dur":0.35,"anim_hold":11,"hold_period":2.4}"#)
        .tall(r#"{"size":112,"max_width":0.76}"#),
    preset("sticker", "Sticker", "贴纸字", "title", r#"{"text":"出发！","weight":900,"size":140,"color":[0.94,0.2,0.16,1],"stroke_width":10,"stroke_color":[1,1,1,1],"stroke2_width":2,"stroke2_color":[0,0,0,0.18],"shadow":1,"shadow_offset":[0,8],"shadow_blur":14,"shadow_color":[0,0,0,0.35],"anim_in":16,"anim_in_dur":0.5,"anim_out":16,"anim_out_dur":0.3}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("wide", "Wide Film", "宽距片名", "title", r#"{"text":"THE LONG ROAD","weight":500,"size":84,"tracking":560,"uppercase":1,"anim_in":41,"anim_in_dur":2,"anim_out":1,"anim_out_dur":1,"anim_hold":2,"shadow":1,"shadow_offset":[0,2],"shadow_blur":22,"shadow_color":[0,0,0,0.53],"shadow_strength":1300}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("alternate", "Alternating Lines", "左右交错", "title", r#"{"text":"向着山\n向着海","weight":800,"size":128,"line_spacing":1.15,"anim_in":40,"anim_in_dur":0.9,"anim_out":40,"anim_out_dur":0.6,"shadow":1,"shadow_offset":[0,2],"shadow_blur":20,"shadow_color":[0,0,0,0.54],"shadow_strength":600}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("impact", "Impact", "重击", "title", r#"{"text":"开始","weight":900,"size":200,"anim_in":17,"anim_in_dur":0.45,"anim_out":42,"anim_out_dur":0.4,"shadow":1,"shadow_offset":[0,2],"shadow_blur":24,"shadow_color":[0,0,0,0.56],"shadow_strength":600}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("handwritten", "Kai Script", "楷书题字", "title", r#"{"text":"行到水穷处\n坐看云起时","font":"Kaiti SC","weight":700,"size":84,"line_spacing":1.5,"anim_in":12,"anim_in_dur":2,"anim_out":1,"anim_out_dur":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":17,"shadow_color":[0,0,0,0.62],"shadow_strength":800}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("poem", "Vertical Poem", "竖排诗词", "title", r#"{"text":"空山新雨后\n天气晚来秋\n明月松间照\n清泉石上流","font":"Songti SC","weight":700,"size":64,"direction":1,"valign":0,"position":[0.5,0.2],"max_width":0.75,"tracking":120,"line_spacing":1.75,"anim_in":12,"anim_in_dur":2.4,"anim_out":1,"anim_out_dur":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":14,"shadow_color":[0,0,0,0.62],"shadow_strength":800}"#)
        .tall(r#"{"position":[0.5,0.2],"max_width":0.5}"#),
    preset("vertical_title", "Vertical Title", "竖排片名", "title", r#"{"text":"江南\n梅雨时节","font":"Songti SC","weight":900,"size":120,"direction":1,"align":2,"valign":0,"position":[0.88,0.14],"max_width":0.8,"line":1,"line_color":[0.78,0.16,0.14,1],"line_width":4,"line_spacing":1.35,"tracking":80,"anim_in":23,"anim_in_dur":1.2,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":19,"shadow_color":[0,0,0,0.78],"shadow_strength":1200}"#)
        .tall(r#"{"position":[0.82,0.16],"max_width":0.55}"#),
    preset("lower_box", "Name in Boxes", "色块人名条", "lower", r#"{"text":"林晓\n纪录片导演","size":50,"weight":700,"align":0,"valign":2,"position":[0.085,0.87],"line_spacing":1.62,"color":[1,1,1,1],"box":1,"box_scope":1,"box_color":[0.06,0.07,0.09,0.86],"box_pad":[18,7],"box_radius":2,"anim_in":10,"anim_in_dur":0.7,"anim_out":10,"anim_out_dur":0.5}"#)
        .tall(r#"{"size":60}"#)
        .square(r#"{"size":54}"#),
    preset("lower_bar", "Name Bar", "底框人名条", "lower", r#"{"text":"陈远\n摄影指导","size":58,"align":0,"valign":2,"position":[0.09,0.87],"line":1,"line_color":[0.2,0.62,1,1],"line_width":7,"box":1,"box_color":[0.05,0.06,0.08,0.78],"box_pad":[26,16],"box_radius":0,"anim_in":10,"anim_in_dur":0.7,"anim_out":10,"anim_out_dur":0.5,"second_weight":500,"second_opacity":90}"#)
        .tall(r#"{"size":68}"#)
        .square(r#"{"size":62}"#),
    preset("solid", "Solid", "立体字", "title", r#"{"text":"立体","weight":900,"size":170,"d3":1,"d3_depth":70,"d3_bevel":4,"d3_turn":[-6,-16,0],"color":[1,1,1,1],"shadow":1,"shadow_offset":[0,3],"shadow_blur":24,"shadow_color":[0,0,0,0.85],"shadow_strength":800}"#)
        .tall(r#"{"size":150,"max_width":0.72}"#),
    preset("solid_gold", "Solid Gold", "立体金字", "title", r#"{"text":"金色年华","font":"Songti SC","weight":900,"size":180,"tracking":60,"d3":1,"d3_depth":50,"d3_bevel":7,"d3_turn":[-8,12,0],"color":[0.93,0.71,0.26,1],"d3_side":[0.6,0.4,0.12,1],"d3_bevel_color":[1,0.88,0.6,1],"d3_back":[0.5,0.34,0.1,1],"d3_metal":[100,100,100,100],"d3_rough":[28,40,16,50],"d3_mirror":80,"shadow":1,"shadow_offset":[0,3],"shadow_blur":24,"shadow_color":[0,0,0,0.92],"shadow_strength":900}"#)
        .tall(r#"{"size":150,"max_width":0.72}"#),
    preset("lower_right", "Name at Right", "右侧人名条", "lower", r#"{"text":"周宁\n声音设计","size":58,"align":2,"valign":2,"position":[0.93,0.88],"line":1,"line_color":[1,0.62,0.2,1],"anim_in":4,"anim_in_dur":0.7,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":15,"shadow_color":[0,0,0,0.72],"shadow_strength":1000}"#)
        .tall(r#"{"size":70,"shadow_blur":18}"#)
        .square(r#"{"size":62,"shadow_blur":16}"#),
    preset("lower_center", "Name in the Middle", "居中人名条", "lower", r#"{"text":"赵一鸣\n特邀嘉宾","size":58,"align":1,"valign":2,"position":[0.5,0.88],"line":1,"line_color":[1,0.72,0.3,1],"line_width":2,"anim_in":22,"anim_in_dur":0.8,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":15,"shadow_color":[0,0,0,0.74],"shadow_strength":1100}"#)
        .tall(r#"{"size":70,"max_width":0.72,"shadow_blur":18}"#)
        .square(r#"{"size":62,"shadow_blur":16}"#),
    preset("lower_serif", "Serif Name", "宋体人名条", "lower", r#"{"text":"沈清源\n古琴演奏家","font":"Songti SC","weight":700,"size":60,"align":0,"valign":2,"position":[0.07,0.88],"tracking":80,"line":1,"line_color":[0.78,0.16,0.14,1],"line_width":3,"anim_in":10,"anim_in_dur":0.9,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":16,"shadow_color":[0,0,0,0.82],"shadow_strength":1300}"#)
        .tall(r#"{"size":72,"shadow_blur":19}"#)
        .square(r#"{"size":64,"shadow_blur":17}"#),
    preset("news", "News Strap", "新闻条", "lower", r#"{"text":"本台记者  现场报道","size":52,"weight":700,"align":0,"valign":2,"position":[0.07,0.92],"box":1,"box_color":[0.76,0.07,0.1,0.95],"box_pad":[30,14],"box_radius":0,"anim_in":10,"anim_in_dur":0.6,"anim_out":10,"anim_out_dur":0.5,"second_weight":500,"second_opacity":90}"#)
        .tall(r#"{"size":60,"max_width":0.72}"#)
        .square(r#"{"size":50}"#),
    preset("social_name", "Social Handle", "账号条", "lower", r#"{"text":"@pounce","size":48,"weight":600,"align":0,"valign":2,"position":[0.085,0.88],"font":"SF Pro Rounded","box":1,"box_color":[1,1,1,0.95],"color":[0.08,0.08,0.1,1],"box_pad":[26,12],"box_radius":60,"anim_in":16,"anim_in_dur":0.5,"anim_out":6,"anim_out_dur":0.3,"second_weight":500,"second_opacity":90}"#)
        .tall(r#"{"size":56}"#)
        .square(r#"{"size":50}"#),
    preset("chapter", "Chapter", "章节", "chapter", r#"{"text":"第一章\n清晨","size":84,"weight":600,"tracking":160,"line":1,"line_color":[1,0.78,0.42,1],"line_width":2,"anim_in":11,"anim_in_dur":1.2,"anim_out":1,"anim_out_dur":0.7,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":15,"shadow_color":[0,0,0,0.8],"shadow_strength":900}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("chapter_serif", "Serif Chapter", "宋体章节", "chapter", r#"{"text":"卷一\n春山","font":"Songti SC","weight":900,"size":110,"tracking":240,"line":1,"line_color":[0.78,0.16,0.14,1],"line_width":3,"anim_in":7,"anim_in_dur":1.4,"anim_out":1,"anim_out_dur":0.8,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":18,"shadow_color":[0,0,0,0.86],"shadow_strength":1100}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("chapter_number", "Number", "数字章节", "chapter", r#"{"text":"01","weight":900,"size":320,"font":"SF Pro Condensed","color":[1,1,1,0],"stroke_width":4,"stroke_color":[1,1,1,1],"anim_in":25,"anim_in_dur":0.8,"anim_out":25,"anim_out_dur":0.5,"shadow":1,"shadow_offset":[0,2],"shadow_blur":29,"shadow_color":[0,0,0,0.6],"shadow_strength":700}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("chapter_vertical", "Vertical Chapter", "竖排章节", "chapter", r#"{"text":"第三章\n归途","font":"Songti SC","weight":700,"size":76,"direction":1,"align":0,"valign":1,"position":[0.1,0.5],"max_width":0.7,"tracking":160,"line_spacing":1.6,"anim_in":12,"anim_in_dur":1.4,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":17,"shadow_color":[0,0,0,0.6],"shadow_strength":900}"#)
        .tall(r#"{"max_width":0.5}"#),
    preset("date_card", "Date Card", "日期卡", "chapter", r#"{"text":"11月24日\n星期二 · 晴","size":80,"weight":700,"align":0,"position":[0.1,0.5],"line":1,"line_color":[1,0.62,0.2,1],"line_width":6,"anim_in":22,"anim_in_dur":0.8,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":14,"shadow_color":[0,0,0,0.76],"shadow_strength":1600}"#)
        .tall(r#"{"max_width":0.74}"#),
    preset("part_bar", "Part Label", "分段标签", "chapter", r#"{"text":"PART 2","size":42,"weight":800,"tracking":200,"align":0,"valign":0,"position":[0.075,0.13],"box":1,"box_color":[0,0,0,0.28],"box_stroke":2,"box_stroke_color":[1,1,1,0.95],"box_pad":[22,10],"box_radius":0,"anim_in":10,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":11,"shadow_color":[0,0,0,0.48],"shadow_strength":700}"#)
        .tall(r#"{"size":48,"position":[0.1,0.16],"shadow_blur":12}"#)
        .square(r#"{"size":44,"position":[0.09,0.13],"shadow_blur":11}"#),
    preset("social_headline", "Headline", "竖屏大标题", "social", r#"{"text":"三分钟看懂\n胶片色彩","size":104,"weight":900,"valign":0,"position":[0.46,0.15],"max_width":0.78,"line_spacing":1.2,"color":[1,0.9,0.2,1],"stroke_width":8,"stroke_color":[0,0,0,1],"shadow":1,"shadow_offset":[0,5],"shadow_blur":10,"anim_in":16,"anim_in_dur":0.6,"anim_out":1}"#),
    preset("social_caption", "Line Caption", "逐行底色字幕", "social", r#"{"text":"今天我们聊聊\n怎么拍好一杯咖啡","size":62,"weight":700,"valign":2,"position":[0.46,0.72],"max_width":0.78,"line_spacing":1.5,"box":1,"box_scope":1,"box_color":[0,0,0,0.82],"box_pad":[20,9],"box_radius":10,"anim_in":2,"anim_in_dur":0.35,"anim_out":1,"anim_out_dur":0.2}"#),
    preset("social_marker", "Marker", "荧光笔", "social", r#"{"text":"记住这一点","size":84,"weight":900,"position":[0.46,0.5],"max_width":0.8,"color":[0.08,0.08,0.08,1],"box":1,"box_scope":1,"box_color":[1,0.88,0.2,1],"box_pad":[14,2],"box_radius":4,"anim_in":10,"anim_in_dur":0.5,"anim_out":1,"anim_out_dur":0.3}"#),
    preset("social_hook", "Hook", "开场钩子", "social", r#"{"text":"别再这样调色了","size":112,"weight":900,"position":[0.46,0.4],"max_width":0.8,"stroke_width":6,"stroke_color":[0.85,0.05,0.1,1],"shadow":1,"shadow_blur":16,"anim_in":18,"anim_in_dur":0.7,"anim_out":42,"anim_out_dur":0.3}"#),
    preset("social_card", "Card", "文字卡片", "social", r#"{"text":"好的光线\n胜过昂贵的镜头","size":68,"weight":600,"position":[0.46,0.45],"max_width":0.72,"line_spacing":1.4,"color":[0.1,0.1,0.12,1],"box":1,"box_color":[1,1,1,0.96],"box_pad":[46,34],"box_radius":28,"anim_in":42,"anim_in_dur":0.5,"anim_out":42,"anim_out_dur":0.3}"#),
    preset("social_tag", "Tag", "话题标签", "social", r##"{"text":"#日常","size":46,"weight":700,"align":0,"valign":0,"position":[0.09,0.15],"color":[1,1,1,1],"box":1,"box_color":[0.8,0.1,0.27,1],"box_pad":[24,10],"box_radius":60,"anim_in":15,"anim_in_dur":0.5,"anim_out":6,"anim_out_dur":0.3}"##),
    preset("social_cta", "Call to Action", "行动按钮", "social", r#"{"text":"点击关注","size":62,"weight":800,"position":[0.46,0.66],"box":1,"box_color":[0.93,0.13,0.26,1],"box_pad":[48,20],"box_radius":80,"anim_in":16,"anim_in_dur":0.5,"anim_out":6,"anim_out_dur":0.3,"anim_hold":4,"hold_period":1.2}"#),
    preset("social_number", "Big Number", "大数字", "social", r#"{"text":"98%","size":260,"weight":900,"position":[0.46,0.4],"fill":1,"color":[1,0.83,0.2,1],"color2":[1,0.36,0.2,1],"fill_angle":90,"anim_in":44,"anim_in_dur":0.9,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":31,"shadow_color":[0,0,0,0.8],"shadow_strength":900}"#),
    preset("social_bubble", "Comment Bubble", "评论气泡", "social", r#"{"text":"求同款滤镜！","size":54,"weight":600,"align":0,"position":[0.12,0.5],"color":[0.1,0.1,0.12,1],"box":1,"box_color":[0.96,0.96,0.97,1],"box_pad":[34,22],"box_radius":40,"anim_in":16,"anim_in_dur":0.4,"anim_out":1,"anim_out_dur":0.2}"#),
    preset("credits_columns", "Two-Column Credits", "双栏片尾", "credits", r#"{"text":"导演\t林晓\n摄影\t陈远\n剪辑\t周宁\n调色\t赵一鸣\n声音\t沈清源","size":44,"weight":400,"line_spacing":1.7,"roll":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":11,"shadow_color":[0,0,0,0.66],"shadow_strength":1000}"#)
        .tall(r#"{"max_width":0.72,"size":46,"shadow_blur":12}"#),
    preset("credits_card", "Credit Card", "片尾字卡", "credits", r#"{"text":"导演\n林晓","size":60,"weight":400,"tracking":120,"line_spacing":1.6,"anim_in":1,"anim_in_dur":0.8,"anim_out":1,"anim_out_dur":0.8,"shadow":1,"shadow_offset":[0,2],"shadow_blur":14,"shadow_color":[0,0,0,0.56],"shadow_strength":1200}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("end_card", "The End", "剧终", "credits", r#"{"text":"剧终","font":"Songti SC","weight":900,"size":150,"tracking":600,"anim_in":28,"anim_in_dur":1.6,"anim_out":1,"anim_out_dur":1.2,"shadow":1,"shadow_offset":[0,2],"shadow_blur":24,"shadow_color":[0,0,0,0.6],"shadow_strength":1100}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("crawl", "News Crawl", "滚动新闻", "credits", r#"{"text":"本片由实景拍摄完成，未使用任何生成画面。","size":44,"weight":500,"valign":2,"position":[0.5,0.94],"roll":2,"box":1,"box_color":[0,0,0,0.6],"box_pad":[60,14],"box_radius":0}"#)
        .tall(r#"{"size":50}"#),
    preset("copyright", "Copyright", "版权行", "credits", r#"{"text":"© 2026  保留所有权利","size":32,"weight":400,"valign":2,"position":[0.5,0.92],"color":[1,1,1,0.92],"tracking":60,"anim_in":1,"anim_out":1,"shadow":1,"shadow_offset":[0,2],"shadow_blur":10,"shadow_color":[0,0,0,0.72],"shadow_strength":1200}"#)
        .tall(r#"{"size":38,"max_width":0.72,"shadow_blur":11}"#)
        .square(r#"{"size":34,"shadow_blur":10}"#),
    preset("info_box", "Note", "提示框", "info", r#"{"text":"注意：此处逆光拍摄","size":46,"weight":500,"align":0,"position":[0.08,0.2],"line":1,"line_color":[0.2,0.75,1,1],"line_width":6,"box":1,"box_color":[0.04,0.07,0.1,0.82],"box_pad":[28,18],"box_radius":6,"anim_in":10,"anim_out":1,"second_weight":500,"second_opacity":90}"#)
        .tall(r#"{"size":52,"position":[0.1,0.2],"max_width":0.74}"#)
        .square(r#"{"size":48,"position":[0.09,0.2]}"#),
    preset("spec", "Camera Data", "参数条", "info", r#"{"text":"35mm  f/1.8  1/50  ISO 800","font":"SF Mono","size":40,"weight":500,"valign":2,"position":[0.5,0.92],"features":"tnum","color":[1,1,1,0.92],"box":1,"box_color":[0,0,0,0.62],"box_pad":[24,12],"box_radius":6,"anim_in":36,"anim_in_dur":1.2,"anim_out":1}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("price", "Price", "价格", "info", r#"{"text":"¥ 128","size":120,"weight":900,"font":"SF Pro Condensed","features":"tnum","color":[0.9,0.1,0.06,1],"stroke_width":6,"stroke_color":[1,1,1,1],"shadow":1,"anim_in":15,"anim_in_dur":0.5,"anim_out":6}"#)
        .tall(r#"{"max_width":0.72}"#),
    preset("recipe", "Step", "步骤", "info", r#"{"text":"第 1 步\n开水烫杯","size":64,"weight":700,"align":0,"valign":2,"position":[0.08,0.86],"line":1,"line_color":[1,0.83,0.2,1],"line_width":6,"anim_in":2,"anim_out":1,"second_weight":500,"second_opacity":90,"shadow":1,"shadow_offset":[0,2],"shadow_blur":14,"shadow_color":[0,0,0,0.78],"shadow_strength":900}"#)
        .tall(r#"{"size":72,"max_width":0.74,"shadow_blur":16}"#),
];
