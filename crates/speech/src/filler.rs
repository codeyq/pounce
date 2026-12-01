//! What says nothing: fillers (um, 嗯), words said twice, pauses.
use crate::text::key;
use crate::timeline::Said;
use pn_base::*;
use pn_model::Project;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Filler,
    /// "I mean", 就是说: sometimes it says something.
    Phrase,
    Repeat,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    /// Words from, to (exclusive).
    pub from: usize,
    pub to: usize,
    pub why: Why,
}
/// Sounds that are words in no language here.
const ANY: &[&str] = &["umm", "uhh", "uhm", "erm", "hmm", "hm", "mmm", "mhm", "嗯", "嗯嗯", "呃", "呃呃"];
/// Sounds that are no words in a language, and may be in another: "um" and "er" are in German, "um" is in Portuguese.
const SOUNDS: &[(&str, &[&str])] = &[
    ("en", &["um", "uh", "er", "eh", "mm", "ah"]),
    ("zh", &["额", "額", "唔"]),
    // ("唔" is "not")
    ("yue", &["额", "額", "誒"]),
    ("ja", &["えっと", "ええと", "えーと", "えーっと", "あのー", "うーん", "えー", "あー", "んー"]),
    ("ko", &["음", "어", "으음", "에"]),
    ("fr", &["euh", "heu", "hum"]),
    ("de", &["äh", "ähm", "öh", "öhm", "eh", "ehm"]),
    ("es", &["eh", "ehm", "em", "mm"]),
    ("it", &["ehm", "eh", "em", "mh"]),
    ("pt", &["hum", "ahn", "hã", "éh"]),
    ("ru", &["э", "ээ", "эээ", "эм", "мм", "ммм", "хм", "гм"]),
    ("th", &["เอ่อ", "อืม"]),
    ("vi", &["ờ", "ừm"]),
    ("id", &["eh", "ehm", "em"]),
];
/// Words that often fill, in a language: only on request.
const PHRASES: &[(&str, &[&[&str]])] = &[
    ("en", &[&["you", "know"], &["i", "mean"], &["sort", "of"], &["kind", "of"], &["like"], &["basically"], &["literally"], &["okay", "so"]]),
    ("zh", &[&["那个"], &["这个"], &["就是"], &["就是说"], &["然后"], &["的话"], &["怎么说"], &["对吧"]]),
    ("ja", &[&["あの"], &["まあ"], &["その"]]),
    ("ko", &[&["그"], &["뭐"], &["이제"], &["약간"]]),
    ("fr", &[&["du", "coup"], &["en", "fait"], &["genre"], &["tu", "vois"], &["quoi"], &["ben"]]),
    ("de", &[&["sozusagen"], &["quasi"], &["halt"], &["also"], &["irgendwie"], &["weißt", "du"]]),
    ("es", &[&["o", "sea"], &["este"], &["pues"], &["bueno"], &["sabes"]]),
    ("it", &[&["cioè"], &["tipo"], &["insomma"], &["diciamo"], &["allora"]]),
    ("pt", &[&["tipo"], &["né"], &["sabe"], &["então"]]),
    ("ru", &[&["ну"], &["типа"], &["короче"], &["как", "бы"], &["это", "самое"], &["значит"]]),
];
fn of<T: ?Sized>(table: &'static [(&str, &'static T)], language: &str) -> Option<&'static T> {
    let base = language.split('-').next().unwrap_or("");
    table.iter().find(|t| t.0 == base).map(|t| t.1)
}
/// The language of every transcript: media and stream.
pub type Tongues = HashMap<(Id, u32), String>;
pub fn tongues(p: &Project) -> Tongues {
    crate::timeline::transcripts(p).map(|(m, t)| ((m.id, t.stream), t.language.clone())).collect()
}
/// Fillers among words, by the languages they are in. `phrases`: also words that are not always fillers, when they stand apart (a comma or a pause on a side). `repeats`: a
/// word or two said again at once; the first of them goes. `more`: words of one's own.
pub fn find(w: &[Said], tongues: &Tongues, phrases: bool, repeats: bool, more: &[String]) -> Vec<Found> {
    let keys: Vec<String> = w.iter().map(|w| key(&w.text).into_iter().collect()).collect();
    let own: Vec<Vec<String>> = more
        .iter()
        .map(|m| crate::text::tokens(m).iter().map(|t| key(t).into_iter().collect()).collect())
        .filter(|v: &Vec<String>| !v.is_empty())
        .collect();
    let mut out: Vec<Found> = vec![];
    let mut i = 0;
    while i < w.len() {
        let mut hit = None;
        let is = |p: &[&str]| p.len() <= w.len() - i && p.iter().zip(&keys[i..]).all(|(a, b)| a == b);
        let tongue = tongues.get(&(w[i].media, w[i].stream)).map_or("", String::as_str);
        // ("35 mm" is a length)
        let unit = keys[i] == "mm" && i > 0 && keys[i - 1].ends_with(|c: char| c.is_numeric());
        if !unit && (ANY.contains(&keys[i].as_str()) || of(SOUNDS, tongue).is_some_and(|v| v.contains(&keys[i].as_str()))) {
            hit = Some((1, Why::Filler))
        }
        if hit.is_none() {
            // in scripts without spaces the characters of a word of one's own may have been heard as one word or several
            let joined = |m: &Vec<String>| {
                let want: String = m.concat();
                let mut got = String::new();
                (i..w.len()).take(want.chars().count()).find_map(|j| {
                    got.push_str(&keys[j]);
                    if got == want {
                        Some(Some(j + 1 - i))
                    } else if !want.starts_with(&got) {
                        Some(None)
                    } else {
                        None
                    }
                })
            };
            hit = own.iter().filter_map(|m| joined(m).flatten()).max().map(|n| (n, Why::Filler))
        }
        if hit.is_none() && phrases {
            hit = of(PHRASES, tongue).into_iter().flatten().filter(|p| is(p)).map(|p| p.len()).max().filter(|n| apart(w, i, i + n)).map(|n| (n, Why::Phrase))
        }
        if hit.is_none() && repeats {
            hit = [2usize, 1].into_iter().find(|n| repeated(w, &keys, i, *n)).map(|n| (n, Why::Repeat))
        }
        match hit {
            Some((n, why)) => {
                out.push(Found { from: i, to: i + n, why });
                i += n
            }
            None => i += 1,
        }
    }
    out
}
/// Said by itself: a mark or a pause before or behind it.
fn apart(w: &[Said], a: usize, b: usize) -> bool {
    let rest = Time(FLICKS / 5);
    let mark = |t: &str| t.ends_with([',', '，', '、', '.', '。', '…']);
    let before = a == 0 || mark(&w[a - 1].text) || w[a].start - w[a - 1].end >= rest;
    let behind = b == w.len() || mark(&w[b - 1].text) || w[b].start - w[b - 1].end >= rest;
    before && behind
}
fn repeated(w: &[Said], k: &[String], i: usize, n: usize) -> bool {
    if i + 2 * n > w.len() || (0..n).any(|j| k[i + j] != k[i + n + j] || k[i + j].is_empty()) {
        return false;
    }
    // in Chinese a word is often doubled on purpose (看看, 慢慢): only whole runs of two words or more count
    let wide = k[i].chars().any(crate::text::solid);
    let near = w[i + n].start - w[i + n - 1].end < Time::SECOND;
    let mark = (0..n).any(|j| crate::timeline::ends_sentence(&w[i + j].text));
    near && !mark
        && (!wide || n > 1)
        && !matches!((n, k[i].as_str()), (1, "very" | "really" | "had" | "that" | "no" | "bye" | "many" | "so"))
}
/// Pauses between words that are longer than `longest`, and what of each is kept at both sides: (after which word, from, to).
pub fn pauses(w: &[Said], longest: Time, keep: Time) -> Vec<(usize, Time, Time)> {
    let gap = |i: usize| {
        let (a, b) = (&w[i], &w[i + 1]);
        let same = a.clip == b.clip && b.start - a.end > longest.max(keep + keep);
        same.then_some((i, a.end + keep, b.start - keep))
    };
    (0..w.len().saturating_sub(1)).filter_map(gap).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::of_transcript;
    use crate::timeline::tests::{ms, transcript};
    fn texts(words: &[&str], phrases: bool, repeats: bool, more: &[&str]) -> Vec<String> {
        in_language(if words.iter().any(|w| crate::language::looks_wide(w)) { "zh-Hans" } else { "en" }, words, phrases, repeats, more)
    }
    fn in_language(language: &str, words: &[&str], phrases: bool, repeats: bool, more: &[&str]) -> Vec<String> {
        let w = of_transcript(1, &transcript(words));
        let more: Vec<String> = more.iter().map(|s| s.to_string()).collect();
        find(&w, &Tongues::from([((1, 0), language.to_string())]), phrases, repeats, &more).iter().map(|f| words[f.from..f.to].join(" ")).collect()
    }
    /// What fills in one language is a word of another: it goes by the language of the recording.
    #[test]
    fn fillers_of_every_language() {
        // (language, what is said, what of it fills, what else does on request)
        let said: [(&str, &str, &str, &str); 13] = [
            ("en-GB", "Um, at 35 mm, er, it is mm a uh good lens, like, ah really", "Um,|er,|mm|uh|ah", "like,"),
            ("de", "Ähm, um acht Uhr eh kommt er, äh, halt, ah so", "Ähm,|eh|äh,", "halt,"),
            ("pt", "Um carro, hum, e um amigo, tipo, eh", "hum,", "tipo,"),
            ("fr", "Euh, il est, genre, heu, en retard, um", "Euh,|heu,", "genre,"),
            ("es", "Eh, una casa, o sea, em, de 35 mm", "Eh,|em,", "o sea,"),
            ("it", "Ehm, la casa, cioè, mh, er", "Ehm,|mh,", "cioè,"),
            ("ru", "Эм, это э дом, короче, um", "Эм,|э", "короче,"),
            ("zh-Hans", "嗯， 我们 额 走 吧， 那个， um", "嗯，|额", "那个，"),
            ("yue", "嗯， 我哋 額 唔 行", "嗯，|額", ""),
            ("ja", "えーと、 これ は うーん 山 です、 まあ、 額", "えーと、|うーん", "まあ、"),
            ("ko", "음, 이것은 어 산입니다, 뭐, um", "음,|어", "뭐,"),
            ("nl", "Er is um een hmm huis", "hmm", ""),
            ("", "er um eh mm 嗯 uhh", "嗯|uhh", ""),
        ];
        for (l, t, sounds, phrases) in said {
            let w: Vec<&str> = t.split(' ').collect();
            let list = |s: &str| s.split('|').filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
            assert_eq!(in_language(l, &w, false, false, &[]), list(sounds), "{l}");
            let more: Vec<String> = in_language(l, &w, true, false, &[]).into_iter().filter(|x| !list(sounds).contains(x)).collect();
            assert_eq!(more, list(phrases), "{l}, on request");
        }
        // two recordings in two languages on one timeline: each by its own
        let mut w = of_transcript(1, &transcript(&["um", "er"]));
        w.extend(of_transcript(2, &transcript(&["um", "er"])));
        let t = Tongues::from([((1, 0), "en".to_string()), ((2, 0), "de".to_string())]);
        assert_eq!(find(&w, &t, false, false, &[]).iter().map(|f| f.from).collect::<Vec<_>>(), [0, 1]);
    }
    #[test]
    fn fillers() {
        assert_eq!(texts(&["Um,", "this", "uh", "is", "Hmm.", "umbrella"], false, false, &[]), ["Um,", "uh", "Hmm."]);
        assert_eq!(texts(&["嗯，", "我们", "呃", "开始", "那个"], false, false, &[]), ["嗯，", "呃"]);
        let w = ["I", "mean,", "you", "know,", "the", "sort", "of", "thing"];
        assert!(texts(&w, false, false, &[]).is_empty());
        // "sort of" is said in one go with its neighbours here: words of 300 ms with 200 ms between them count as apart, so mark them
        assert_eq!(texts(&w, true, false, &[])[..2], ["I mean,", "you know,"]);
        assert_eq!(texts(&["好", "来", "吧", "开", "始"], false, false, &["来吧"]), ["来 吧"]);
        assert_eq!(texts(&["so", "right", "then"], false, false, &["Right"]), ["right"]);
    }
    #[test]
    fn repeats() {
        assert_eq!(texts(&["the", "the", "dog", "we", "had", "we", "had", "it"], false, true, &[]), ["the", "we had"]);
        assert_eq!(texts(&["very", "very", "good", "No.", "No."], false, true, &[]), Vec::<String>::new());
        assert_eq!(texts(&["慢慢", "慢慢", "走"], false, true, &[]), Vec::<String>::new());
        assert_eq!(texts(&["我", "想", "我", "想", "走"], false, true, &[]), ["我 想"]);
    }
    #[test]
    fn long_pauses() {
        let mut t = transcript(&["a", "b", "c"]);
        t.words[2].start += Time::SECOND;
        t.words[2].end += Time::SECOND;
        let w = of_transcript(1, &t);
        assert_eq!(pauses(&w, ms(700), ms(100)), [(1, ms(1000), ms(2000))]);
        assert!(pauses(&w, ms(1300), ms(100)).is_empty());
    }
}
