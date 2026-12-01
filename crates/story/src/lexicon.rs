//! Words people use for what footage shows, and what this program measures: labels of the system's classifier, light, framing, movement.
use crate::facts::{Sample, Shot};
use pn_vision::shot::ShotSize;

/// What a word of a search means.
#[derive(Clone, Debug, PartialEq)]
pub enum Meaning {
    /// One of these labels.
    Labels(Vec<&'static str>),
    Dark,
    Bright,
    Warm,
    Cold,
    Colour(&'static str),
    People,
    Nobody,
    Face,
    Size(&'static [ShotSize]),
    Moves(&'static [&'static str]),
    Lively,
    Calm,
    /// A label by its own name.
    Word(String),
}
/// Label sets of the classifier (macOS, English names) by the words that mean them.
const WORDS: &[(&[&str], &[&str])] = &[
    (&["mountain", "mountains", "summit", "peak", "ridge", "valley", "alps", "山", "山峰", "山顶", "雪山", "山谷", "山脊"], &["mountain", "hill", "mountain_range", "glacier", "volcano", "cliff", "valley", "canyon"]),
    (&["sea", "ocean", "waves", "wave", "海", "大海", "海面", "海洋", "海浪", "浪"], &["ocean", "sea", "water", "water_body", "beach", "shore", "coast", "wave"]),
    (&["beach", "shore", "coast", "沙滩", "海滩", "海岸"], &["beach", "shore", "coast", "sand"]),
    (&["lake", "pond", "湖", "湖泊", "湖面"], &["lake", "water_body", "water", "pond", "river"]),
    (&["river", "stream", "waterfall", "河", "溪", "瀑布"], &["river", "waterfall", "water_body", "creek"]),
    (&["desert", "dune", "dunes", "sand", "沙漠", "沙丘", "沙子", "沙"], &["desert", "sand", "sand_dune", "dune"]),
    (&["road", "street", "highway", "drive", "driving", "driven", "公路", "马路", "道路", "街", "街道", "开车"], &["road", "street", "highway", "vehicle", "car", "automobile", "freeway", "path"]),
    (&["car", "cars", "vehicle", "truck", "bus", "汽车", "车", "车辆"], &["car", "vehicle", "automobile", "truck", "bus", "sportscar"]),
    (&["train", "火车", "列车"], &["train", "train_real", "rail", "railroad"]),
    (&["boat", "ship", "船"], &["boat", "watercraft", "ship", "sailboat"]),
    (&["plane", "airplane", "aircraft", "飞机"], &["aircraft", "airplane", "airport"]),
    (&["city", "town", "urban", "skyline", "城市", "都市", "城里"], &["cityscape", "city", "street", "skyscraper", "building", "structure", "neon", "billboards", "night_life"]),
    (&["building", "house", "architecture", "建筑", "房子", "楼"], &["building", "house_single", "structure", "skyscraper", "architecture", "tower", "castle", "temple"]),
    (&["sky", "天空", "天"], &["sky", "blue_sky", "cloudy", "night_sky", "sunset_sunrise"]),
    (&["cloud", "clouds", "云", "云海", "云层"], &["cloudy", "sky", "cloud", "fog", "storm"]),
    (&["fog", "mist", "haze", "雾"], &["fog", "haze", "mist", "cloudy"]),
    (&["sunset", "sunrise", "dawn", "dusk", "日出", "日落", "黄昏", "清晨"], &["sunset_sunrise", "sun", "sunset", "sunrise", "golden"]),
    (&["stars", "star", "galaxy", "milky", "星空", "银河", "星星"], &["night_sky", "star", "stars", "milky_way", "galaxy", "astronomy"]),
    (&["aurora", "northern", "极光"], &["aurora", "northern_lights", "night_sky"]),
    (&["moon", "月亮"], &["moon", "night_sky"]),
    (&["snow", "ice", "雪", "冰"], &["snow", "ice", "glacier", "frost"]),
    (&["forest", "tree", "trees", "wood", "woods", "森林", "树", "树林"], &["forest", "tree", "conifer", "foliage", "plant", "evergreen"]),
    (&["flower", "flowers", "花"], &["flower", "blossom", "flower_arrangement", "plant"]),
    (&["grass", "field", "meadow", "草", "草地", "田野"], &["grass", "meadow", "field", "land"]),
    (&["water", "水"], &["water", "water_body", "ocean", "lake", "river"]),
    (&["animal", "animals", "动物"], &["animal", "mammal", "dog", "cat", "bird", "horse"]),
    (&["dog", "狗"], &["dog", "canine"]),
    (&["cat", "猫"], &["cat", "feline", "adult_cat"]),
    (&["bird", "birds", "鸟"], &["bird"]),
    (&["food", "meal", "美食", "食物", "吃"], &["food", "meal", "dessert", "fruit", "vegetable"]),
    (&["fireworks", "烟花"], &["fireworks"]),
    (&["sign", "text", "标志", "文字", "招牌"], &["sign", "billboards", "text", "document"]),
    (&["neon", "霓虹"], &["neon", "light", "illuminations", "billboards", "cityscape"]),
    (&["inside", "indoor", "interior", "room", "室内", "房间"], &["interior_room", "interior", "room", "house_interior"]),
    (&["outside", "outdoor", "户外", "室外"], &["outdoor"]),
    (&["summer", "夏天"], &["outdoor"]),
];
pub fn meaning(word: &str) -> Vec<Meaning> {
    use ShotSize::*;
    let w = word.to_lowercase();
    let mut v = vec![];
    let is = |l: &[&str]| l.contains(&w.as_str());
    if is(&["night", "dark", "silent", "夜", "夜晚", "夜里", "夜景", "黑暗", "整夜", "寂静"]) {
        v.push(Meaning::Dark);
    }
    if is(&["day", "bright", "daylight", "白天", "明亮"]) {
        v.push(Meaning::Bright);
    }
    if is(&["warm", "gold", "golden", "sunset", "sunrise", "暖", "暖色", "金色", "日出", "日落", "黄昏"]) {
        v.push(Meaning::Warm);
    }
    if is(&["cold", "cool", "冷", "冷色"]) {
        v.push(Meaning::Cold);
    }
    for (n, l) in [("red", ["red", "红", "红色"]), ("green", ["green", "绿", "绿色"]), ("blue", ["blue", "蓝", "蓝色"]), ("yellow", ["yellow", "黄", "黄色"]), ("orange", ["orange", "橙", "橙色"]), ("purple", ["purple", "紫", "紫色"])] {
        if is(&l) {
            v.push(Meaning::Colour(n));
        }
    }
    if is(&["people", "person", "man", "woman", "walker", "hiker", "人", "人物", "行人"]) {
        v.push(Meaning::People);
    }
    if is(&["nobody", "empty", "无人"]) {
        v.push(Meaning::Nobody);
    }
    if is(&["face", "faces", "portrait", "脸", "人脸", "肖像"]) {
        v.push(Meaning::Face);
    }
    if is(&["close-up", "closeup", "close", "特写", "近景"]) {
        v.push(Meaning::Size(&[MediumClose, Close, ExtremeClose]));
    }
    if is(&["wide", "establishing", "全景", "远景", "大全景"]) {
        v.push(Meaning::Size(&[ExtremeWide, Wide]));
    }
    if is(&["medium", "中景"]) {
        v.push(Meaning::Size(&[MediumWide, Medium]));
    }
    if is(&["pan", "摇"]) {
        v.push(Meaning::Moves(&["pan_left", "pan_right"]));
    }
    if is(&["tilt", "俯仰"]) {
        v.push(Meaning::Moves(&["tilt_up", "tilt_down"]));
    }
    if is(&["push", "push-in", "pushing", "forward", "推", "推进", "前进"]) {
        v.push(Meaning::Moves(&["push_in", "zoom_in"]));
    }
    if is(&["pull", "pull-out", "拉", "拉远"]) {
        v.push(Meaning::Moves(&["pull_out", "zoom_out"]));
    }
    if is(&["truck", "tracking", "sideways", "横移", "跟拍"]) {
        v.push(Meaning::Moves(&["truck_left", "truck_right"]));
    }
    if is(&["handheld", "hand-held", "手持"]) {
        v.push(Meaning::Moves(&["handheld"]));
    }
    if is(&["static", "tripod", "still", "固定", "静止"]) {
        v.push(Meaning::Moves(&["static"]));
    }
    if is(&["fast", "lively", "action", "动感", "快"]) {
        v.push(Meaning::Lively);
    }
    if is(&["calm", "quiet", "slow", "平静", "安静", "慢"]) {
        v.push(Meaning::Calm);
    }
    let mut labels: Vec<&'static str> = vec![];
    for (words, l) in WORDS {
        if is(words) {
            labels.extend(*l);
        }
    }
    if !labels.is_empty() {
        labels.dedup();
        v.push(Meaning::Labels(labels));
    }
    if v.is_empty() {
        v.push(Meaning::Word(w));
    }
    v
}
/// Words of a text that can be searched for: Latin words, and for Chinese every word of the list that occurs in it.
pub fn words(text: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "this", "that", "was", "were", "had", "has", "have", "all", "are", "from", "into", "out", "our", "you", "they", "what", "where", "when", "never", "really", "everything", "before", "after", "few", "first", "between", "somewhere", "is", "of", "to", "in", "on", "at", "a", "an", "we", "then", "not", "by", "my", "us", "so", "but", "which", "nobody", "that's", "one", "single", "every", "way", "why", "who", "how", "there", "here", "just", "very", "more", "most", "some", "any", "no", "it", "its", "by", "or", "as", "be", "i",
    ];
    let mut out: Vec<String> = vec![];
    for w in text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')) {
        if w.is_ascii() && w.len() > 1 && !STOP.contains(&w) && !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    let known = WORDS.iter().flat_map(|w| w.0).copied().chain(ZH.iter().copied());
    // the longest match counts, not what is inside of it
    let mut zh: Vec<&str> = known.filter(|k| !k.is_ascii() && text.contains(*k)).collect();
    zh.sort_by_key(|k| std::cmp::Reverse(k.len()));
    let mut taken: Vec<&str> = vec![];
    for k in zh {
        if !taken.iter().any(|t| t.contains(k)) && !out.iter().any(|o| o == k) {
            taken.push(k);
            out.push(k.to_string());
        }
    }
    out
}
const ZH: &[&str] = &[
    "夜", "夜晚", "夜里", "夜景", "黑暗", "整夜", "寂静", "白天", "明亮", "暖色", "冷色", "金色", "红色", "绿色", "蓝色", "黄色", "橙色", "紫色", "人物", "行人", "无人", "人脸", "肖像", "特写", "近景", "全景", "远景", "大全景", "中景", "推进", "拉远", "横移", "跟拍", "手持", "固定", "动感", "平静", "安静",
];
/// How much a meaning says about what a picture shows: things say more than light, light more than mood.
pub fn tells(m: &Meaning) -> f32 {
    match m {
        Meaning::Labels(_) | Meaning::Word(_) | Meaning::Face => 1.0,
        Meaning::People | Meaning::Nobody | Meaning::Colour(_) => 0.7,
        Meaning::Dark | Meaning::Bright | Meaning::Warm | Meaning::Cold => 0.55,
        Meaning::Size(_) | Meaning::Moves(_) | Meaning::Lively | Meaning::Calm => 0.35,
    }
}
/// How well a looked-at frame of a shot agrees with a meaning, 0..1.
pub fn agrees(m: &Meaning, shot: &Shot, s: &Sample) -> f32 {
    let label = |f: &dyn Fn(&str) -> bool| {
        let one = |l: &[(String, f32)]| l.iter().filter(|x| f(&x.0)).map(|x| x.1).fold(0.0, f32::max);
        // what the shot shows most of the time counts for frames where the classifier was not sure
        (one(&s.labels)).max(0.8 * one(&shot.labels))
    };
    let chroma = s.lab[1].hypot(s.lab[2]);
    let hue = s.lab[2].atan2(s.lab[1]).to_degrees().rem_euclid(360.0);
    match m {
        Meaning::Labels(l) => label(&|x| l.contains(&x)).min(1.0),
        Meaning::Word(w) => label(&|x| x == w || x.split('_').any(|p| p == w)),
        Meaning::Dark => ((0.48 - s.lab[0]) / 0.2).clamp(0.0, 1.0),
        Meaning::Bright => ((s.lab[0] - 0.5) / 0.2).clamp(0.0, 1.0),
        Meaning::Warm => (s.lab[2] / 0.06).clamp(0.0, 1.0),
        Meaning::Cold => (-s.lab[2] / 0.05).clamp(0.0, 1.0),
        Meaning::Colour(c) => {
            let h = match *c {
                "red" => 25.0,
                "orange" => 60.0,
                "yellow" => 105.0,
                "green" => 145.0,
                "blue" => 255.0,
                _ => 310.0,
            };
            let d = (hue - h + 540.0).rem_euclid(360.0) - 180.0;
            (chroma / 0.07).clamp(0.0, 1.0) * (1.0 - (d.abs() / 45.0)).clamp(0.0, 1.0)
        }
        Meaning::People => if s.people > 0 || s.faces > 0 { 1.0 } else { label(&|x| matches!(x, "people" | "adult" | "crowd" | "child" | "person")) },
        Meaning::Nobody => (s.people == 0 && s.faces == 0) as u8 as f32,
        Meaning::Face => if s.faces > 0 { (0.6 + s.face).min(1.0) } else { 0.0 },
        Meaning::Size(l) => match shot.size {
            Some(z) => l.contains(&z) as u8 as f32,
            // nobody to measure by: a landscape
            None => l.contains(&ShotSize::ExtremeWide) as u8 as f32 * 0.7,
        },
        Meaning::Moves(l) => shot.moves.iter().filter(|x| l.contains(&x.kind.as_str()) && s.t >= x.start - 0.3 && s.t <= x.end + 0.3).map(|x| x.confidence.max(0.5)).fold(0.0, f32::max),
        Meaning::Lively => shot.energy(s.t - 0.5, s.t + 0.5),
        Meaning::Calm => 1.0 - shot.energy(s.t - 0.5, s.t + 0.5),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_are_found_in_both_languages() {
        assert_eq!(words("Out on the open sea, the wind never really stops."), ["open", "sea", "wind", "stops"]);
        let w = words("在沙漠与城市之间，我们渐渐忘记了日期。");
        assert!(w.contains(&"沙漠".to_string()) && w.contains(&"城市".to_string()) && !w.contains(&"沙".to_string()), "{w:?}");
        assert!(matches!(&meaning("海面")[0], Meaning::Labels(l) if l.contains(&"ocean")));
        assert_eq!(meaning("zebra"), vec![Meaning::Word("zebra".into())]);
        assert!(meaning("golden").contains(&Meaning::Warm));
    }
    #[test]
    fn colours_and_light_are_measured() {
        let shot = Shot::default();
        let s = |lab: [f32; 3]| Sample { lab, ..Default::default() };
        let v = |w: &str, lab| agrees(&meaning(w)[0], &shot, &s(lab));
        assert!(v("night", [0.15, 0.0, 0.0]) > 0.9 && v("night", [0.7, 0.0, 0.0]) == 0.0);
        assert!(v("blue", [0.5, -0.02, -0.1]) > 0.7 && v("red", [0.5, -0.02, -0.1]) == 0.0);
        assert!(v("warm", [0.5, 0.02, 0.08]) > 0.9);
    }
}
