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
static DE_CLICK: [ParamDef; 4] = [
    pct("sensitivity", "Sensitivity", "灵敏度", 50., "click"),
    ms("width", "Max Click Width", "最大爆音宽度", 2., [0.05, 20.], [0.1, 10.], "click"),
    on("crackle", "Crackle", "去除细碎爆裂声", false, "click"),
    on("listen", "Listen to Clicks", "监听爆音", false, "output"),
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
};
