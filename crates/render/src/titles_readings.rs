//! Readings of characters, from the dictionaries of the system: pinyin over Han, furigana over kanji.
use super::linebreak::{is_han, is_kana};
use crate::text_ffi::{Letters, Unit, rewrite, tokens, transcriptions, utf16_map};
use std::ops::Range;

/// Words of a text (bytes), in its language.
pub fn words_of(text: &str) -> Vec<Range<usize>> {
    let map = utf16_map(text);
    let lang = super::layout::detect_language(text);
    tokens(text, Unit::Word, lang)
        .into_iter()
        .map(|r| map[r.start] as usize..map[r.end] as usize)
        .filter(|r| text[r.clone()].chars().any(char::is_alphanumeric))
        .collect()
}
/// Words whose characters are read otherwise than alone; the dictionary of the system reads every character by itself.
const PHRASES: &[(&str, &str)] = &[
    ("重庆", "chóng qìng"),
    ("重新", "chóng xīn"),
    ("重复", "chóng fù"),
    ("重叠", "chóng dié"),
    ("重逢", "chóng féng"),
    ("重阳", "chóng yáng"),
    ("重温", "chóng wēn"),
    ("重播", "chóng bō"),
    ("音乐", "yīn yuè"),
    ("乐器", "yuè qì"),
    ("乐队", "yuè duì"),
    ("乐章", "yuè zhāng"),
    ("乐曲", "yuè qǔ"),
    ("声乐", "shēng yuè"),
    ("民乐", "mín yuè"),
    ("奏乐", "zòu yuè"),
    ("银行", "yín háng"),
    ("行业", "háng yè"),
    ("行列", "háng liè"),
    ("同行", "tóng háng"),
    ("内行", "nèi háng"),
    ("外行", "wài háng"),
    ("一行字", "yì háng zì"),
    ("成长", "chéng zhǎng"),
    ("长大", "zhǎng dà"),
    ("生长", "shēng zhǎng"),
    ("增长", "zēng zhǎng"),
    ("校长", "xiào zhǎng"),
    ("家长", "jiā zhǎng"),
    ("队长", "duì zhǎng"),
    ("市长", "shì zhǎng"),
    ("船长", "chuán zhǎng"),
    ("长辈", "zhǎng bèi"),
    ("都市", "dū shì"),
    ("首都", "shǒu dū"),
    ("成都", "chéng dū"),
    ("古都", "gǔ dū"),
    ("都城", "dū chéng"),
    ("京都", "jīng dū"),
    ("了解", "liǎo jiě"),
    ("了不起", "liǎo bù qǐ"),
    ("为了", "wèi le"),
    ("因为", "yīn wèi"),
    ("为什么", "wèi shén me"),
    ("作为", "zuò wéi"),
    ("成为", "chéng wéi"),
    ("认为", "rèn wéi"),
    ("行为", "xíng wéi"),
    ("觉得", "jué de"),
    ("睡觉", "shuì jiào"),
    ("午觉", "wǔ jiào"),
    ("感觉", "gǎn jué"),
    ("还给", "huán gěi"),
    ("归还", "guī huán"),
    ("还原", "huán yuán"),
    ("还乡", "huán xiāng"),
    ("一只", "yì zhī"),
    ("两只", "liǎng zhī"),
    ("船只", "chuán zhī"),
    ("大夫", "dài fu"),
    ("会计", "kuài jì"),
    ("便宜", "pián yi"),
    ("朝阳", "zhāo yáng"),
    ("朝霞", "zhāo xiá"),
    ("朝夕", "zhāo xī"),
    ("传记", "zhuàn jì"),
    ("自传", "zì zhuàn"),
    ("水浒传", "shuǐ hǔ zhuàn"),
    ("降落", "jiàng luò"),
    ("投降", "tóu xiáng"),
    ("下降", "xià jiàng"),
    ("教书", "jiāo shū"),
    ("校对", "jiào duì"),
    ("空闲", "kòng xián"),
    ("填空", "tián kòng"),
    ("空白", "kòng bái"),
    ("弹琴", "tán qín"),
    ("子弹", "zǐ dàn"),
    ("调色", "tiáo sè"),
    ("调整", "tiáo zhěng"),
    ("调节", "tiáo jié"),
    ("调和", "tiáo hé"),
    ("空调", "kōng tiáo"),
    ("色调", "sè diào"),
    ("曲调", "qǔ diào"),
    ("调查", "diào chá"),
    ("歌曲", "gē qǔ"),
    ("曲子", "qǔ zi"),
    ("散步", "sàn bù"),
    ("散文", "sǎn wén"),
    ("分散", "fēn sàn"),
    ("好奇", "hào qí"),
    ("爱好", "ài hào"),
    ("好客", "hào kè"),
    ("角色", "jué sè"),
    ("主角", "zhǔ jué"),
    ("配角", "pèi jué"),
    ("中奖", "zhòng jiǎng"),
    ("看中", "kàn zhòng"),
    ("种植", "zhòng zhí"),
    ("种树", "zhòng shù"),
    ("应该", "yīng gāi"),
    ("答应", "dā ying"),
    ("反应", "fǎn yìng"),
    ("适应", "shì yìng"),
    ("供应", "gōng yìng"),
    ("处理", "chǔ lǐ"),
    ("相处", "xiāng chǔ"),
    ("处暑", "chǔ shǔ"),
    ("到处", "dào chù"),
    ("数学", "shù xué"),
    ("数一数", "shǔ yi shǔ"),
    ("要求", "yāo qiú"),
    ("邀约", "yāo yuē"),
    ("占卜", "zhān bǔ"),
    ("差别", "chā bié"),
    ("出差", "chū chāi"),
    ("参差", "cēn cī"),
    ("漂流", "piāo liú"),
    ("漂亮", "piào liang"),
    ("漂白", "piǎo bái"),
    ("切实", "qiè shí"),
    ("一切", "yí qiè"),
    ("亲切", "qīn qiè"),
    ("将军", "jiāng jūn"),
    ("露营", "lù yíng"),
    ("露面", "lòu miàn"),
    ("薄荷", "bò he"),
    ("薄雾", "bó wù"),
    ("胶片", "jiāo piàn"),
    ("相片", "xiàng piàn"),
    ("照片", "zhào piàn"),
    ("相机", "xiàng jī"),
    ("照相", "zhào xiàng"),
    ("相貌", "xiàng mào"),
    ("宰相", "zǎi xiàng"),
    ("晕影", "yùn yǐng"),
    ("日晕", "rì yùn"),
    ("兴奋", "xīng fèn"),
    ("高兴", "gāo xìng"),
    ("兴趣", "xìng qù"),
    ("地方", "dì fang"),
    ("慢慢地", "màn màn de"),
    ("目的", "mù dì"),
    ("的确", "dí què"),
    ("得到", "dé dào"),
    ("必得", "bì děi"),
    ("着急", "zháo jí"),
    ("着陆", "zhuó lù"),
    ("着色", "zhuó sè"),
    ("衣着", "yī zhuó"),
    ("卷发", "juǎn fà"),
    ("头发", "tóu fa"),
    ("理发", "lǐ fà"),
];
/// Readings as (from, to, reading), characters. `kind`: pinyin, pinyin_plain (without tones), furigana.
pub fn readings(text: &str, kind: &str) -> Vec<(u32, u32, String)> {
    let map = utf16_map(text);
    let mut out: Vec<(u32, u32, String)> = vec![];
    let lang = if kind == "furigana" { "ja" } else { "zh-Hans" };
    let all: Vec<char> = text.chars().collect();
    let mut known = vec![false; all.len()];
    if kind != "furigana" {
        let mut i = 0;
        while i < all.len() {
            // the longest word that stands here
            let here = |w: &str| w.chars().enumerate().all(|(k, c)| all.get(i + k) == Some(&c));
            let Some((w, said)) = PHRASES.iter().filter(|p| here(p.0)).max_by_key(|p| p.0.len()) else {
                i += 1;
                continue;
            };
            for (k, p) in said.split(' ').enumerate() {
                let p = if kind == "pinyin_plain" { rewrite(p, Letters::Plain) } else { p.to_string() };
                out.push(((i + k) as u32, (i + k) as u32 + 1, p));
                known[i + k] = true
            }
            i += w.chars().count()
        }
    }
    for (r, said) in transcriptions(text, lang) {
        let (a, b) = (map[r.start] as usize, map[r.end] as usize);
        let chars: Vec<char> = text[a..b].chars().collect();
        if !chars.iter().copied().any(is_han) {
            continue;
        }
        let first = text[..a].chars().count() as u32;
        if kind == "furigana" {
            let kana: Vec<char> = rewrite(&said, Letters::Hiragana).chars().filter(|c| !c.is_whitespace()).collect();
            out.extend(furigana(&chars, &kana, first));
            continue;
        }
        let han: Vec<usize> = (0..chars.len()).filter(|i| is_han(chars[*i])).collect();
        let parts: Vec<String> = said.split([' ', '\'', '’']).filter(|p| !p.is_empty()).map(str::to_string).collect();
        // a word whose syllables are its characters, else each character by itself
        let parts =
            if parts.len() == han.len() { parts } else { han.iter().map(|i| rewrite(&chars[*i].to_string(), Letters::Pinyin)).collect() };
        for (i, p) in han.iter().zip(parts) {
            let p = if kind == "pinyin_plain" { rewrite(&p, Letters::Plain) } else { p };
            if p.chars().any(is_han) || p.trim().is_empty() || known[first as usize + *i] {
                continue;
            }
            out.push((first + *i as u32, first + *i as u32 + 1, p.trim().to_lowercase()))
        }
    }
    out.sort_by_key(|r| r.0);
    out
}
/// Kana of a word over the part of it that is kanji: 食べる, たべる → た over 食.
fn furigana(word: &[char], kana: &[char], first: u32) -> Option<(u32, u32, String)> {
    let same = |a: char, b: char| {
        // katakana stands for the hiragana 96 places before it
        let h = |c: char| if (0x30A1..=0x30F6).contains(&(c as u32)) { char::from_u32(c as u32 - 96).unwrap_or(c) } else { c };
        h(a) == h(b)
    };
    let head = word.iter().zip(kana).take_while(|(a, b)| is_kana(**a) && same(**a, **b)).count();
    let tail = word[head..].iter().rev().zip(kana[head..].iter().rev()).take_while(|(a, b)| is_kana(**a) && same(**a, **b)).count();
    let (a, b) = (head, word.len() - tail);
    let reading: String = kana[head..kana.len() - tail].iter().collect();
    (a < b && !reading.is_empty() && reading.chars().all(is_kana)).then(|| (first + a as u32, first + b as u32, reading))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_phrase_has_a_syllable_per_character() {
        for (w, said) in PHRASES {
            assert_eq!(w.chars().count(), said.split(' ').count(), "{w}");
            assert!(w.chars().all(is_han) && !said.chars().any(is_han), "{w}");
        }
    }
    #[test]
    fn words_and_readings() {
        let t = "光是时间的笔触, hello";
        let w: Vec<&str> = words_of(t).into_iter().map(|r| &t[r]).collect();
        assert!(w.contains(&"时间") && w.contains(&"hello"), "{w:?}");
        let r = readings("赛里木湖的清晨", "pinyin");
        assert_eq!(r.len(), 7, "{r:?}");
        assert!(r.iter().any(|x| x == &(3, 4, "hú".to_string())), "{r:?}");
        assert_eq!(readings("湖", "pinyin_plain"), vec![(0, 1, "hu".to_string())]);
        assert_eq!(
            readings("重庆的音乐", "pinyin").iter().map(|x| x.2.as_str()).collect::<Vec<_>>(),
            ["chóng", "qìng", "de", "yīn", "yuè"],
            "a word decides how its characters are read"
        );
        let r = readings("食べる漢字", "furigana");
        assert!(r.contains(&(0, 1, "た".to_string())), "{r:?}");
        assert!(r.iter().any(|x| x.2 == "かんじ"), "{r:?}");
        assert!(readings("hello かな", "pinyin").is_empty());
    }
}
