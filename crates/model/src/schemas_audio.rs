//! Audio effects. Ids and choice order are part of the file format: append only. Every effect whose dry and wet signals can be
//! mixed ends with `mix` (0-100 %). Levels are dBFS, times ms, frequencies Hz.
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{E1, E2, E3, E4, E5, E6, c, ch, f, int, on, txt};

const fn pct(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, [0., 100.], [0., 100.], "%", group) }
const fn db(id: &'static str, en: &'static str, zh: &'static str, def: f32, lim: [f32; 2], group: &'static str) -> ParamDef { f(id, en, zh, def, lim, lim, "dB", group) }
const fn ms(id: &'static str, en: &'static str, zh: &'static str, def: f32, lim: [f32; 2], ui: [f32; 2], group: &'static str) -> ParamDef { f(id, en, zh, def, lim, ui, "ms", group) }
const fn hz(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, [20., 20000.], [20., 20000.], "Hz", group) }
const MIX: ParamDef = pct("mix", "Mix", "混合", 100., "output");
const OUT: ParamDef = db("output", "Output Gain", "输出增益", 0., [-24., 24.], "output");

const FILTER_TYPE: &[&str] = &["low_pass", "high_pass", "band_pass", "notch"];
const SLOPE: &[&str] = &["12", "24", "48"];
const DETECT: &[&str] = &["peak", "rms"];
const DIST: &[&str] = &["soft", "tube", "tape", "hard", "foldback", "bitcrush"];
const CHAR: &[&str] = &["neutral", "warm", "bright", "broadcast", "telephone"];
const STEREO: &[&str] = &["stereo", "swap", "mono", "left", "right", "mid", "side"];
const HUM: &[&str] = &["50", "60"];
const ESS: &[&str] = &["absolute", "relative"];
const NOTES: &[&str] = &["off", "1/1", "1/2", "1/2d", "1/2t", "1/4", "1/4d", "1/4t", "1/8", "1/8d", "1/8t", "1/16", "1/16d", "1/16t"];
const WAVE: &[&str] = &["sine", "triangle", "square"];
const VOICE: &[&str] = &["auto", "apple", "spectral"];
const SPACE: &[&str] = &["room", "chamber", "hall", "plate", "cathedral", "spring"];

static EQ: [ParamDef; 25] = [
    c(&E1[0]), c(&E1[1]), c(&E1[2]), c(&E1[3]), c(&E2[0]), c(&E2[1]), c(&E2[2]), c(&E2[3]), c(&E3[0]), c(&E3[1]), c(&E3[2]), c(&E3[3]),
    c(&E4[0]), c(&E4[1]), c(&E4[2]), c(&E4[3]), c(&E5[0]), c(&E5[1]), c(&E5[2]), c(&E5[3]), c(&E6[0]), c(&E6[1]), c(&E6[2]), c(&E6[3]),
    OUT,
];
static COMPRESSOR: [ParamDef; 9] = [
    db("threshold", "Threshold", "阈值", -18., [-60., 0.], "dynamics"),
    f("ratio", "Ratio", "压缩比", 3., [1., 50.], [1., 20.], ":1", "dynamics"),
    db("knee", "Knee", "拐点", 6., [0., 24.], "dynamics"),
    ms("attack", "Attack", "起始", 8., [0.05, 500.], [0.1, 100.], "dynamics"),
    ms("release", "Release", "释放", 120., [5., 5000.], [10., 1000.], "dynamics"),
    ch("detector", "Detector", "检测方式", DETECT, 1, "dynamics"),
    db("makeup", "Makeup", "补偿增益", 0., [-24., 24.], "output"),
    on("auto_makeup", "Auto Makeup", "自动补偿", false, "output"),
    MIX,
];
static GATE: [ParamDef; 6] = [
    db("threshold", "Threshold", "阈值", -45., [-90., 0.], "dynamics"),
    db("range", "Range", "范围", 24., [0., 90.], "dynamics"),
    db("hysteresis", "Hysteresis", "滞后", 4., [0., 24.], "dynamics"),
    ms("attack", "Attack", "起始", 2., [0.05, 200.], [0.1, 50.], "dynamics"),
    ms("hold", "Hold", "保持", 40., [0., 2000.], [0., 500.], "dynamics"),
    ms("release", "Release", "释放", 150., [5., 5000.], [10., 1000.], "dynamics"),
];
static LIMITER: [ParamDef; 5] = [
    db("gain", "Input Gain", "输入增益", 0., [-24., 24.], "dynamics"),
    f("ceiling", "Ceiling", "上限", -1., [-24., 0.], [-12., 0.], "dBTP", "dynamics"),
    ms("lookahead", "Lookahead", "预读", 3., [0., 20.], [0., 10.], "dynamics"),
    ms("release", "Release", "释放", 60., [1., 1000.], [5., 500.], "dynamics"),
    on("true_peak", "True Peak", "真峰值", true, "dynamics"),
];
static DE_ESSER: [ParamDef; 7] = [
    hz("freq", "Frequency", "频率", 6500., "detect"),
    f("width", "Bandwidth", "带宽", 1., [0.1, 4.], [0.2, 3.], "oct", "detect"),
    db("threshold", "Threshold", "阈值", -30., [-80., 0.], "dynamics"),
    db("range", "Max Reduction", "最大衰减", 9., [0., 36.], "dynamics"),
    on("split", "Split Band", "仅衰减高频段", true, "dynamics"),
    on("listen", "Listen", "监听检测信号", false, "detect"),
    ch("detect", "Detection", "检测", ESS, 0, "detect"),
];
static REVERB: [ParamDef; 11] = [
    ch("space", "Space", "空间类型", SPACE, 0, "space"),
    pct("size", "Room Size", "空间大小", 45., "space"),
    f("decay", "Decay Time", "衰减时间", 1.6, [0.1, 30.], [0.1, 8.], "s", "space"),
    ms("predelay", "Pre-Delay", "预延迟", 15., [0., 500.], [0., 150.], "space"),
    pct("diffusion", "Diffusion", "扩散", 70., "space"),
    pct("early", "Early Reflections", "早期反射", 50., "space"),
    hz("damping", "Damping", "高频阻尼", 6000., "tone"),
    hz("low_cut", "Low Cut", "低切", 120., "tone"),
    hz("high_cut", "High Cut", "高切", 12000., "tone"),
    f("width", "Stereo Width", "立体声宽度", 100., [0., 200.], [0., 200.], "%", "output"),
    pct("mix", "Mix", "混合", 20., "output"),
];
static DELAY: [ParamDef; 8] = [
    ms("time", "Time", "延迟时间", 350., [1., 5000.], [1., 1500.], "delay"),
    ch("sync", "Note Length", "音符时值", NOTES, 0, "delay"),
    f("tempo", "Tempo", "速度", 120., [20., 300.], [60., 200.], "BPM", "delay"),
    pct("feedback", "Feedback", "反馈", 30., "delay"),
    on("ping_pong", "Ping-Pong", "左右交替", false, "delay"),
    hz("low_cut", "Low Cut", "低切", 100., "tone"),
    hz("high_cut", "High Cut", "高切", 8000., "tone"),
    pct("mix", "Mix", "混合", 25., "output"),
];
static NOISE_REDUCTION: [ParamDef; 6] = [
    db("reduction", "Noise Reduction", "降噪量", 12., [0., 48.], "noise"),
    pct("sensitivity", "Sensitivity", "灵敏度", 50., "noise"),
    pct("smoothing", "Smoothing", "平滑", 50., "noise"),
    on("adaptive", "Adaptive Profile", "自适应噪声谱", true, "noise"),
    on("listen", "Listen to Noise", "监听噪声", false, "output"),
    MIX,
];
static FILTER: [ParamDef; 5] = [
    ch("type", "Type", "类型", FILTER_TYPE, 1, "filter"),
    hz("freq", "Frequency", "频率", 80., "filter"),
    f("q", "Q", "Q", 0.71, [0.1, 20.], [0.3, 10.], "", "filter"),
    ch("slope", "Slope (dB/oct)", "斜率 (dB/oct)", SLOPE, 1, "filter"),
    MIX,
];
const VOICE_STYLE: &[&str] = &["child", "deep", "robot", "monster", "cartoon"];
static VOICE_CHANGER: [ParamDef; 1] = [ch("style", "Voice", "声音", VOICE_STYLE, 0, "voice")];
const TUNE_KEYS: &[&str] = &["c", "c_sharp", "d", "e_flat", "e", "f", "f_sharp", "g", "a_flat", "a", "b_flat", "b"];
const TUNE_SCALES: &[&str] = &["chromatic", "major", "minor"];
static PITCH_CORRECT: [ParamDef; 6] = [
    ch("tonic", "Key", "调", TUNE_KEYS, 0, "tune"),
    ch("scale", "Musical Scale", "音阶", TUNE_SCALES, 0, "tune"),
    ms("speed", "Retune Speed", "修正速度", 40., [0., 500.], [0., 400.], "tune"),
    pct("amount", "Amount", "强度", 100., "tune"),
    on("formant", "Preserve Formants", "保留共振峰", true, "tune"),
    MIX,
];
// (a new one at the end: projects keep the number of the one they chose)
const HARMONIES: &[&str] = &["third_up", "fifth_up", "third_fifth_up", "octave_up", "third_down", "octave_down", "fifth_down"];
static HARMONY: [ParamDef; 5] = [
    ch("tonic", "Key", "调", TUNE_KEYS, 0, "harmony"),
    ch("scale", "Musical Scale", "音阶", TUNE_SCALES, 1, "harmony"),
    ch("harmony", "Interval", "音程", HARMONIES, 0, "harmony"),
    pct("level", "Harmony Level", "和声音量", 70., "harmony"),
    on("formant", "Preserve Formants", "保留共振峰", true, "harmony"),
];
const VOCALS: &[&str] = &["remove", "keep"];
static VOCAL_REMOVER: [ParamDef; 3] = [
    ch("vocals", "Vocals", "人声", VOCALS, 0, "vocals"),
    pct("amount", "Amount", "强度", 100., "vocals"),
    f("bass", "Bass Below", "低音分界", 120., [40., 500.], [60., 300.], "Hz", "vocals"),
];
static PITCH_SHIFT: [ParamDef; 4] = [
    f("semitones", "Semitones", "半音", 0., [-24., 24.], [-12., 12.], "st", "pitch"),
    f("cents", "Cents", "音分", 0., [-100., 100.], [-100., 100.], "¢", "pitch"),
    on("formant", "Preserve Formants", "保留共振峰", true, "pitch"),
    MIX,
];
static CHORUS: [ParamDef; 6] = [
    f("rate", "Rate", "速率", 0.8, [0.01, 20.], [0.05, 8.], "Hz", "modulation"),
    ms("depth", "Depth", "深度", 3., [0., 30.], [0., 12.], "modulation"),
    ms("delay", "Delay", "延迟", 18., [1., 80.], [5., 40.], "modulation"),
    int("voices", "Voices", "声部", 3., [1., 8.], "modulation"),
    pct("spread", "Stereo Spread", "立体声扩展", 80., "modulation"),
    pct("mix", "Mix", "混合", 50., "output"),
];
static FLANGER: [ParamDef; 6] = [
    f("rate", "Rate", "速率", 0.25, [0.01, 20.], [0.02, 5.], "Hz", "modulation"),
    ms("depth", "Depth", "深度", 2., [0., 15.], [0., 8.], "modulation"),
    ms("delay", "Delay", "延迟", 1., [0.1, 20.], [0.1, 10.], "modulation"),
    f("feedback", "Feedback", "反馈", 40., [-98., 98.], [-98., 98.], "%", "modulation"),
    f("phase", "Stereo Phase", "立体声相位", 90., [0., 180.], [0., 180.], "°", "modulation"),
    pct("mix", "Mix", "混合", 50., "output"),
];
static DISTORTION: [ParamDef; 5] = [
    ch("type", "Type", "类型", DIST, 1, "drive"),
    db("drive", "Drive", "驱动", 12., [0., 48.], "drive"),
    hz("tone", "Tone", "音色", 8000., "drive"),
    OUT,
    MIX,
];
static DE_HUM: [ParamDef; 5] = [
    ch("base", "Mains Frequency (Hz)", "市电频率 (Hz)", HUM, 0, "hum"),
    int("harmonics", "Harmonics", "谐波数", 6., [1., 16.], "hum"),
    db("reduction", "Reduction", "衰减量", 40., [0., 80.], "hum"),
    f("q", "Q", "Q", 60., [2., 200.], [5., 100.], "", "hum"),
    on("track", "Track Drift", "跟踪频率漂移", true, "hum"),
];
static DE_CLICK: [ParamDef; 5] = [
    pct("sensitivity", "Sensitivity", "灵敏度", 50., "click"),
    ms("width", "Max Click Width", "最大爆音宽度", 2., [0.05, 20.], [0.1, 10.], "click"),
    on("crackle", "Crackle", "去除细碎爆裂声", false, "click"),
    on("listen", "Listen to Clicks", "监听爆音", false, "output"),
    pct("amount", "Amount", "强度", 100., "click"),
];
static DE_REVERB: [ParamDef; 4] = [
    pct("amount", "Amount", "强度", 70., "reverb"),
    f("decay", "Reverb Time", "混响时间", 0.6, [0.1, 5.], [0.1, 3.], "s", "reverb"),
    db("depth", "Max Reduction", "最大衰减", 24., [0., 40.], "reverb"),
    on("listen", "Listen to Reverb", "监听混响", false, "output"),
];
static DE_CLIP: [ParamDef; 3] = [
    // where the recording was cut off
    f("threshold", "Clipped Above", "削波电平", -0.5, [-40., 0.], [-24., 0.], "dBFS", "clip"),
    pct("amount", "Amount", "强度", 100., "clip"),
    on("listen", "Listen to Difference", "监听差异", false, "output"),
];
static DE_PLOSIVE: [ParamDef; 4] = [
    db("amount", "Max Reduction", "最大衰减", 30., [0., 48.], "plosive"),
    pct("sensitivity", "Sensitivity", "灵敏度", 50., "plosive"),
    f("freq", "Below", "频率上限", 150., [60., 400.], [80., 300.], "Hz", "plosive"),
    on("listen", "Listen to Plosives", "监听喷麦", false, "output"),
];
static DE_BREATH: [ParamDef; 3] = [
    db("amount", "Reduction", "衰减量", 24., [0., 48.], "breath"),
    db("floor", "Ignore Below", "忽略低于", -60., [-80., -20.], "breath"),
    on("listen", "Listen to Breaths", "监听呼吸声", false, "output"),
];
const THROUGH: &[&str] = &["telephone", "radio", "next_room", "television", "megaphone"];
const LISTEN_BAND: &[&str] = &["all", "low", "low_mid", "high_mid", "high"];
macro_rules! band {
    ($on:literal, $t:literal, $r:literal, $a:literal, $rel:literal, $g:literal, $group:literal, $att:expr, $release:expr) => {
        [
            on($on, "On", "启用", true, $group),
            db($t, "Threshold", "阈值", -24., [-60., 0.], $group),
            f($r, "Ratio", "压缩比", 2., [1., 20.], [1., 10.], ":1", $group),
            ms($a, "Attack", "起始", $att, [0.05, 500.], [0.1, 100.], $group),
            ms($rel, "Release", "释放", $release, [5., 5000.], [10., 1000.], $group),
            db($g, "Band Gain", "频段增益", 0., [-24., 24.], $group),
        ]
    };
}
const B1: [ParamDef; 6] = band!("band1_on", "band1_threshold", "band1_ratio", "band1_attack", "band1_release", "band1_gain", "band1", 30., 200.);
const B2: [ParamDef; 6] = band!("band2_on", "band2_threshold", "band2_ratio", "band2_attack", "band2_release", "band2_gain", "band2", 15., 150.);
const B3: [ParamDef; 6] = band!("band3_on", "band3_threshold", "band3_ratio", "band3_attack", "band3_release", "band3_gain", "band3", 8., 120.);
const B4: [ParamDef; 6] = band!("band4_on", "band4_threshold", "band4_ratio", "band4_attack", "band4_release", "band4_gain", "band4", 4., 90.);
static MULTIBAND: [ParamDef; 31] = [
    hz("freq1", "Low to Low Mid", "低 / 中低分频", 120., "crossover"),
    hz("freq2", "Low Mid to High Mid", "中低 / 中高分频", 800., "crossover"),
    hz("freq3", "High Mid to High", "中高 / 高分频", 5000., "crossover"),
    c(&B1[0]), c(&B1[1]), c(&B1[2]), c(&B1[3]), c(&B1[4]), c(&B1[5]),
    c(&B2[0]), c(&B2[1]), c(&B2[2]), c(&B2[3]), c(&B2[4]), c(&B2[5]),
    c(&B3[0]), c(&B3[1]), c(&B3[2]), c(&B3[3]), c(&B3[4]), c(&B3[5]),
    c(&B4[0]), c(&B4[1]), c(&B4[2]), c(&B4[3]), c(&B4[4]), c(&B4[5]),
    db("knee", "Knee", "拐点", 6., [0., 24.], "crossover"),
    ch("listen", "Listen to", "监听频段", LISTEN_BAND, 0, "output"),
    OUT,
    MIX,
];
static SOFT_CLIP: [ParamDef; 5] = [
    db("drive", "Drive", "驱动", 0., [0., 24.], "drive"),
    f("ceiling", "Ceiling", "上限", -1., [-24., 0.], [-12., 0.], "dBFS", "drive"),
    db("softness", "Softness", "柔化", 6., [0.1, 24.], "drive"),
    OUT,
    MIX,
];
static HEARD_THROUGH: [ParamDef; 4] = [
    ch("through", "Through", "媒介", THROUGH, 0, "voice"),
    pct("grit", "Grit", "粗糙度", 50., "voice"),
    OUT,
    MIX,
];
static LEVELER: [ParamDef; 10] = [
    f("target", "Target Loudness", "目标响度", -18., [-40., -6.], [-30., -10.], "LUFS", "level"),
    db("max_gain", "Max Boost", "最大提升", 9., [0., 30.], "level"),
    db("max_cut", "Max Cut", "最大衰减", 12., [0., 30.], "level"),
    pct("speed", "Response Speed", "反应速度", 40., "level"),
    db("floor", "Ignore Below", "忽略低于", -50., [-80., -20.], "level"),
    MIX,
    // what is much quieter than the speech (breaths, room) is not raised with it
    on("speech", "Speech Only", "仅提升人声", false, "level"), OUT,
    // what is as far as this from the target, together on both sides of it, stays as it is
    f("range", "Loudness Range", "响度范围", 0., [0., 24.], [0., 12.], "dB", "level"),
    db("breaths", "Reduce Breaths", "压低呼吸声", 0., [0., 24.], "level"),
];
static VOICE_ENHANCE: [ParamDef; 7] = [
    ch("character", "Character", "音色", CHAR, 0, "voice"),
    pct("clarity", "Clarity", "清晰度", 40., "voice"),
    pct("warmth", "Warmth", "温暖度", 20., "voice"),
    pct("noise", "Noise Removal", "去噪", 30., "voice"),
    pct("room", "Room Removal", "去混响", 0., "voice"),
    pct("level", "Level Evenness", "音量均衡", 40., "voice"),
    MIX,
];
static STEREO_TOOL: [ParamDef; 7] = [
    ch("mode", "Mode", "模式", STEREO, 0, "stereo"),
    f("width", "Stereo Width", "立体声宽度", 100., [0., 200.], [0., 200.], "%", "stereo"),
    f("balance", "Balance", "平衡", 0., [-100., 100.], [-100., 100.], "", "stereo"),
    f("bass_mono", "Mono Below", "低频单声道", 0., [0., 500.], [0., 300.], "Hz", "stereo"),
    on("invert_l", "Invert Left", "左声道反相", false, "stereo"),
    on("invert_r", "Invert Right", "右声道反相", false, "stereo"),
    ms("delay", "Right Delay", "右声道延迟", 0., [-50., 50.], [-20., 20.], "stereo"),
];
static VOCAL_CHANNEL: [ParamDef; 15] = [
    on("hpf_on", "Low Cut", "低切", true, "low_cut"),
    f("hpf_freq", "Frequency", "频率", 80., [20., 1000.], [20., 300.], "Hz", "low_cut"),
    on("eq_on", "Tone", "音色", true, "tone"),
    db("low", "Low Frequencies", "低频", 0., [-18., 18.], "tone"),
    db("mid", "Mid", "中频", 0., [-18., 18.], "tone"),
    hz("mid_freq", "Mid Frequency", "中频频率", 2500., "tone"),
    db("high", "High Frequencies", "高频", 0., [-18., 18.], "tone"),
    on("comp_on", "Compressor", "压缩器", true, "compressor"),
    db("comp_threshold", "Threshold", "阈值", -20., [-60., 0.], "compressor"),
    f("comp_ratio", "Ratio", "压缩比", 3., [1., 20.], [1., 10.], ":1", "compressor"),
    db("comp_makeup", "Makeup", "补偿增益", 3., [-24., 24.], "compressor"),
    on("deess_on", "De-Esser", "去齿音", true, "de_esser"),
    db("deess_threshold", "Threshold", "阈值", -28., [-80., 0.], "de_esser"),
    hz("deess_freq", "Frequency", "频率", 6500., "de_esser"),
    OUT,
];
static PHASER: [ParamDef; 7] = [
    f("rate", "Rate", "速率", 0.5, [0.01, 20.], [0.02, 8.], "Hz", "modulation"),
    f("depth", "Depth", "深度", 2., [0., 6.], [0., 4.], "oct", "modulation"),
    hz("center", "Centre", "中心频率", 900., "modulation"),
    int("stages", "Stages", "级数", 6., [2., 12.], "modulation"),
    f("feedback", "Feedback", "反馈", 30., [-95., 95.], [-95., 95.], "%", "modulation"),
    f("phase", "Stereo Phase", "立体声相位", 90., [0., 180.], [0., 180.], "°", "modulation"),
    pct("mix", "Mix", "混合", 50., "output"),
];
static TREMOLO: [ParamDef; 4] = [
    f("rate", "Rate", "速率", 5., [0.01, 40.], [0.1, 20.], "Hz", "modulation"),
    pct("depth", "Depth", "深度", 50., "modulation"),
    ch("shape", "Waveform", "波形", WAVE, 0, "modulation"),
    f("phase", "Stereo Phase", "立体声相位", 0., [0., 180.], [0., 180.], "°", "modulation"),
];
static VIBRATO: [ParamDef; 4] = [
    f("rate", "Rate", "速率", 5., [0.5, 20.], [0.5, 12.], "Hz", "modulation"),
    f("depth", "Depth", "深度", 30., [0., 100.], [0., 100.], "¢", "modulation"),
    f("phase", "Stereo Phase", "立体声相位", 0., [0., 180.], [0., 180.], "°", "modulation"),
    MIX,
];
/// A room that was recorded.
static CONVOLUTION: [ParamDef; 8] = [
    // the path of a sound file
    txt("ir", "Impulse Response", "脉冲响应", "space"),
    ms("predelay", "Pre-Delay", "预延迟", 0., [0., 500.], [0., 150.], "space"),
    f("length", "Length", "长度", 100., [5., 100.], [5., 100.], "%", "space"),
    hz("low_cut", "Low Cut", "低切", 20., "tone"),
    hz("high_cut", "High Cut", "高切", 20000., "tone"),
    f("width", "Stereo Width", "立体声宽度", 100., [0., 200.], [0., 200.], "%", "output"),
    on("normalize", "Match Loudness", "匹配响度", true, "output"),
    pct("mix", "Mix", "混合", 30., "output"),
];
static VOICE_ISOLATION: [ParamDef; 3] = [
    pct("amount", "Amount", "强度", 100., "voice"),
    ch("method", "Method", "方法", VOICE, 0, "voice"),
    pct("room", "Room Removal", "去混响", 0., "voice"),
];

/// The curve that makes one sound like another, thirds of an octave (`audio_process op=match`).
static MATCH_EQ: [ParamDef; 4] = [
    txt("curve", "Curve", "曲线", "match"),
    pct("amount", "Amount", "强度", 100., "match"),
    OUT,
    MIX,
];
static SAMPLE_REPAIR: [ParamDef; 1] = [
    // places and values, see `crate::samples`
    txt("edits", "Samples", "采样点", "repair"),
];
static ROOM_TONE: [ParamDef; 3] = [
    txt("profile", "Noise Profile", "底噪谱", "match"),
    db("level", "Level", "电平", 0., [-60., 24.], "match"),
    pct("amount", "Amount", "强度", 100., "match"),
];

macro_rules! table { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $defs:ident;)*) => { &[$(ParamSchema { id: $id, en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 }),*] } }
pub static AUDIO_FX: &[ParamSchema] = table! {
    "eq", "Equaliser", "均衡器", "eq", EQ;
    "compressor", "Compressor", "压缩器", "dynamics", COMPRESSOR;
    "gate", "Noise Gate", "噪声门", "dynamics", GATE;
    "limiter", "Limiter", "限幅器", "dynamics", LIMITER;
    "de_esser", "De-Esser", "去齿音", "dynamics", DE_ESSER;
    "reverb", "Reverb", "混响", "space", REVERB;
    "delay", "Delay", "延迟", "space", DELAY;
    "noise_reduction", "Noise Reduction", "降噪", "restore", NOISE_REDUCTION;
    "filter", "Filter", "滤波器", "eq", FILTER;
    "pitch_shift", "Pitch Shift", "变调", "pitch", PITCH_SHIFT;
    "voice_changer", "Voice Changer", "变声", "pitch", VOICE_CHANGER;
    "pitch_correct", "Pitch Correction", "音高校正", "pitch", PITCH_CORRECT;
    "harmony", "Harmony", "和声", "pitch", HARMONY;
    "vocal_remover", "Vocal Remover", "去人声", "voice", VOCAL_REMOVER;
    "chorus", "Chorus", "合唱", "modulation", CHORUS;
    "flanger", "Flanger", "镶边", "modulation", FLANGER;
    "distortion", "Distortion", "失真", "modulation", DISTORTION;
    "de_hum", "De-Hum", "去交流声", "restore", DE_HUM;
    "de_click", "De-Click", "去爆音", "restore", DE_CLICK;
    "leveler", "Leveler", "自动电平", "dynamics", LEVELER;
    "voice_enhance", "Voice Enhance", "人声增强", "voice", VOICE_ENHANCE;
    "stereo_tool", "Stereo Tool", "立体声工具", "utility", STEREO_TOOL;
    "vocal_channel", "Vocal Channel", "人声通道", "voice", VOCAL_CHANNEL;
    "phaser", "Phaser", "移相", "modulation", PHASER;
    "tremolo", "Tremolo", "震音", "modulation", TREMOLO;
    "vibrato", "Vibrato", "颤音", "modulation", VIBRATO;
    "voice_isolation", "Voice Isolation", "人声隔离", "voice", VOICE_ISOLATION;
    "convolution", "Convolution Reverb", "卷积混响", "space", CONVOLUTION;
    "de_reverb", "De-Reverb", "去混响", "restore", DE_REVERB;
    "de_clip", "De-Clip", "去削波", "restore", DE_CLIP;
    "de_plosive", "De-Plosive", "去喷麦", "restore", DE_PLOSIVE;
    "de_breath", "Breath Control", "呼吸声控制", "restore", DE_BREATH;
    "multiband", "Multiband Compressor", "多段压缩器", "dynamics", MULTIBAND;
    "soft_clip", "Soft Clip", "软削波", "dynamics", SOFT_CLIP;
    "heard_through", "Heard Through", "传声效果", "voice", HEARD_THROUGH;
    "match_eq", "Match EQ", "匹配均衡", "eq", MATCH_EQ;
    "room_tone", "Room Tone", "环境底噪", "utility", ROOM_TONE;
    "sample_repair", "Sample Repair", "采样点修复", "restore", SAMPLE_REPAIR;
};
