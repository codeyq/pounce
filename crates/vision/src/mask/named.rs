//! What stands in a picture by its name: the things that stand out of it, each looked at alone by the classifier of the system. Nothing is downloaded: the words
//! are those of the system (`apple::known_labels`), English ones, and the everyday Chinese words of `WORDS`.
use super::segment::{covered, witnesses};
use super::{Mask, Subject};
use crate::apple::{self, Instances};
use crate::frames::*;
use pn_base::*;
use pn_media::VideoSource;
use std::sync::Arc;

/// Something that stands in a frame.
#[derive(Clone, Debug)]
pub struct Named {
    pub subject: Subject,
    pub mask: Mask,
    /// What it is called, best first.
    pub labels: Vec<(String, f32)>,
}
/// Words that people say, and what the classifier calls them (a word may lead to several: the classifier calls a person seen alone "people", "adult" or
/// "child", a car "car" or "automobile"; a duck, a goose and a hen it knows only as birds).
const WORDS: &[(&str, &[&str])] = &[
    ("person", &["people", "man", "woman", "boy", "girl", "human", "face", "人", "人物", "男人", "女人", "男孩", "女孩", "人脸"]),
    ("people", &["person", "man", "woman", "boy", "girl", "human", "人", "人物", "男人", "女人", "男孩", "女孩"]),
    ("adult", &["person", "man", "woman", "human", "人", "人物", "男人", "女人", "大人"]),
    ("child", &["person", "boy", "girl", "kid", "人", "孩子", "儿童", "小孩", "男孩", "女孩"]),
    ("baby", &["child", "kid", "婴儿", "孩子", "儿童", "小孩"]),
    ("dog", &["puppy", "狗", "小狗"]),
    ("cat", &["kitten", "猫", "小猫"]),
    ("bird", &["duck", "goose", "geese", "hen", "鸟", "鸭", "鸭子", "鹅", "母鸡"]),
    ("horse", &["马"]),
    ("fish", &["鱼"]),
    ("car", &["automobile", "auto", "汽车", "车", "轿车"]),
    ("automobile", &["car", "auto", "汽车", "车", "轿车"]),
    ("bus", &["公交车", "巴士"]),
    ("train", &["火车", "列车"]),
    ("bicycle", &["bike", "自行车", "单车"]),
    ("motorcycle", &["motorbike", "摩托车"]),
    ("boat", &["ship", "船"]),
    ("aircraft", &["airplane", "plane", "飞机"]),
    ("flower", &["花", "花朵"]),
    ("tree", &["树"]),
    ("plant", &["植物"]),
    ("food", &["食物"]),
    ("fruit", &["水果"]),
    ("apple", &["苹果"]),
    ("drink", &["beverage", "饮料"]),
    ("cup", &["mug", "杯子"]),
    ("bottle", &["瓶子"]),
    ("chair", &["椅子"]),
    ("table", &["desk", "桌子"]),
    ("computer", &["laptop", "电脑", "笔记本电脑"]),
    ("phone", &["smartphone", "telephone", "手机", "电话"]),
    ("book", &["书"]),
    ("toy", &["玩具"]),
    ("stuffed_animals", &["teddy", "plush", "泰迪熊", "毛绒玩具"]),
    ("ball", &["球"]),
    ("hat", &["帽子"]),
    ("shoes", &["shoe", "鞋", "鞋子"]),
    ("bag", &["handbag", "包"]),
    ("guitar", &["吉他"]),
    ("clock", &["watch", "钟", "手表"]),
    ("camera", &["相机", "摄影机"]),
    ("building", &["house", "建筑", "房子"]),
];
/// The words that a text asks for: what was said, and what the classifier calls that.
pub fn asked(text: &str) -> Vec<String> {
    let t = text.trim().to_lowercase();
    let mut v: Vec<String> = vec![];
    let parts = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "the" | "a" | "an" | "of" | "on" | "in" | "and"));
    for w in parts {
        // (one and several of them)
        let one = w.strip_suffix("es").filter(|x| x.ends_with(['s', 'x']) || x.ends_with("ch") || x.ends_with("sh")).or(w.strip_suffix('s').filter(|x| x.len() > 2 && !x.ends_with('s'))).unwrap_or(w);
        for x in [w, one] {
            v.push(x.to_string());
            v.extend(WORDS.iter().filter(|(k, l)| *k == x || l.contains(&x)).map(|(k, _)| k.to_string()))
        }
    }
    v.sort();
    v.dedup();
    v
}
impl Named {
    /// How sure it is that it is one of these.
    pub fn is(&self, asked: &[String]) -> f32 {
        let hit = |l: &str| asked.iter().any(|w| l == w || l.split('_').any(|p| p == w));
        self.labels.iter().filter(|(l, _)| hit(l)).map(|x| x.1).fold(0.0, f32::max)
    }
}
/// Everything that stands in a frame, people first, then things, with what it is called. `view` must be a display view.
pub fn named(src: &Arc<dyn VideoSource>, frame: i64, view: View, size: u32) -> Result<Vec<Named>> {
    let pic = grab(src, frame, &Want::picture(size.max(640), view))?.picture.context("no picture")?;
    let masks = |k: Instances| -> Result<Vec<Mask>> { Ok(apple::instance_masks(&pic, k)?.iter().map(|m| Mask::from_raw(m, pic.w, pic.h)).filter(|m| m.area() > 2e-4).collect()) };
    let boxes = witnesses(&pic)?;
    let people: Vec<Mask> = masks(Instances::Person)?.into_iter().filter(|m| boxes.iter().any(|b| covered(m, b) > 0.3)).collect();
    let mut out = vec![];
    // (what the system takes for one thing may be several: each is looked at by itself)
    let things: Vec<Mask> = masks(Instances::Foreground)?.iter().flat_map(super::one::apart).filter(|m| m.area() > 2e-4).collect();
    for (subject, list) in [(Subject::EachPerson, &people), (Subject::Objects, &things)] {
        for m in list {
            // (a person is among the things that stand out, too)
            if subject == Subject::Objects && people.iter().any(|p| p.iou(m) > 0.5) {
                continue;
            }
            let mut labels = apple::labels(&alone(&pic, m), 0.02)?;
            if subject == Subject::EachPerson {
                labels.insert(0, ("person".into(), 1.0))
            }
            out.push(Named { subject, mask: m.clone(), labels })
        }
    }
    Ok(out)
}
/// A thing by itself: what is round it is grey.
fn alone(p: &Picture, m: &Mask) -> Picture {
    let mut out = p.clone();
    for (px, v) in out.bgra.as_chunks_mut::<4>().0.iter_mut().zip(&m.v) {
        let k = *v as u32;
        for c in &mut px[..3] {
            *c = ((*c as u32 * k + 118 * (255 - k)) / 255) as u8
        }
    }
    let Some(b) = m.bounds() else { return out };
    // square and with some room, as pictures of things are
    let (w, h) = (p.w as f32, p.h as f32);
    let side = (b.w * w).max(b.h * h) * 1.15;
    let (cx, cy) = ((b.x + b.w * 0.5) * w, (b.y + b.h * 0.5) * h);
    let b = crate::geom::Box2::new((cx - side * 0.5) / w, (cy - side * 0.5) / h, side / w, side / h);
    let mut c = out.crop(&b);
    // (what lies outside of the picture is grey, not its last row)
    let (x0, y0) = ((b.x * w).floor() as i64, (b.y * h).floor() as i64);
    for (i, px) in c.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (x0 + (i as u32 % c.w) as i64, y0 + (i as u32 / c.w) as i64);
        if x < 0 || y < 0 || x >= p.w as i64 || y >= p.h as i64 {
            *px = [118, 118, 118, 255]
        }
    }
    c
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_said_is_what_the_classifier_calls_it() {
        let n = |l: &[(&str, f32)]| Named { subject: Subject::Objects, mask: Mask::empty(1, 1), labels: l.iter().map(|x| (x.0.to_string(), x.1)).collect() };
        let dog = n(&[("golden_retriever_dog", 0.4), ("animal", 0.9)]);
        for (t, want) in [("dog", 0.4), ("the dogs", 0.4), ("puppy", 0.4), ("狗", 0.4), ("Animal", 0.9), ("cat", 0.0), ("do", 0.0)] {
            assert_eq!(dog.is(&asked(t)), want, "{t}: {:?}", asked(t));
        }
        assert!(asked("boxes").contains(&"box".to_string()) && asked("  ").is_empty() && asked("glass").contains(&"glass".to_string()));
        // what the classifier says of the things that people name otherwise
        for (t, want) in [("ducks", "bird"), ("鹅", "bird"), ("person", "people"), ("person", "adult"), ("car", "automobile"), ("teddy bear", "stuffed_animals")] {
            assert!(asked(t).contains(&want.to_string()), "{t}: {:?}", asked(t));
        }
        // every word of the table leads to one that the system has
        let known = apple::known_labels().unwrap();
        assert!(known.len() > 500, "{}", known.len());
        for (k, _) in WORDS.iter().filter(|x| x.0 != "person") {
            assert!(known.iter().any(|l| l == k || l.split('_').any(|p| p == *k)), "{k} is no word of the system");
        }
    }
}
