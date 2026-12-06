//! What the labels of the system's classifier are called in the words of people, English and Chinese.

/// Label sets of the classifier (macOS, English names) by the words that mean them.
pub const WORDS: &[(&[&str], &[&str])] = &[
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
/// The words that mean just this label: "dog" is a dog and 狗.
pub fn said(label: &str) -> impl Iterator<Item = &'static str> {
    WORDS.iter().filter(move |w| w.1.first() == Some(&label) || w.0.contains(&label)).flat_map(|w| w.0.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_label_has_its_words() {
        assert!(said("dog").eq(["dog", "狗"]));
        assert!(said("car").any(|w| w == "汽车") && !said("car").any(|w| w == "公路"));
        assert_eq!(said("no such label").count(), 0);
    }
}
