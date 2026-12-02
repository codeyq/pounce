//! Subtitles in another language by the translation of macOS (sub-translate): on this Mac, as many as there were, in their times, the glossary enforced; what
//! is not installed is refused with what to do, and nothing is loaded.
mod common;
use common::*;
use pn_speech::apple::translate::{Status, pretend, status};
use serde_json::{Value, json};

static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
const LINES: [(f64, f64, &str); 5] = [(1.0, 3.0, "Before sunrise the valley\nis completely silent."), (3.5, 6.0, "We stayed at Sayram Lake."), (6.5, 8.0, "The lakes were frozen."), (9.0, 11.0, "Nobody spoke."), (12.0, 14.0, "Sayram lake, again.")];
fn film_with_subtitles(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    for (a, b, t) in LINES {
        k.ok("subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
    }
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    k
}
fn texts(k: &Kit, n: usize) -> Vec<String> {
    let l = k.ok("subtitle", json!({"op": "list", "track": format!("S{n}")}));
    l["subtitles"].as_array().unwrap().iter().map(|x| x["text"].as_str().unwrap().replace('\n', "")).collect()
}
fn times(k: &Kit, n: usize) -> Vec<(i64, i64)> {
    k.p().active().unwrap().subs[n].clips.iter().map(|c| (c.start.0, c.dur.0)).collect()
}
/// Five subtitles are five, in their times; one step, taken back whole; rehearsed, nothing is asked for and nothing written. (With the translation of macOS
/// itself: pounce/tests/translate.rs.)
#[test]
fn as_many_as_there_were_in_their_times() {
    let _g = ONE.lock();
    let k = film_with_subtitles("b-translate");
    let before = serde_json::to_string(&*k.p()).unwrap();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = asked.clone();
    pretend(Some(Box::new(move |from, to, t| {
        assert_eq!((from, to), ("en", "zh-Hans"));
        n.fetch_add(t.is_some() as usize, std::sync::atomic::Ordering::SeqCst);
        Ok(t.unwrap_or(&[]).iter().map(|x| format!("译{}", x.len())).collect())
    })));
    let dry = k.ok("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple", "dry_run": true}));
    assert_eq!((dry["count"].as_u64(), serde_json::to_string(&*k.p()).unwrap() == before), (Some(5), true), "{dry}");
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0, "a rehearsal gives nothing to the translator");
    let steps = k.app.engine.doc.history().len();
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple"}));
    assert_eq!((o["count"].as_u64(), o["new"].as_u64(), o["language"].as_str(), k.app.engine.doc.history().len()), (Some(5), Some(5), Some("zh-Hans"), steps + 1), "{o}");
    let p = k.p();
    let subs = &p.active().unwrap().subs;
    let (en, zh) = (subs.iter().position(|t| t.language != "zh-Hans").unwrap(), subs.iter().position(|t| t.language == "zh-Hans").unwrap());
    assert_eq!(times(&k, en), times(&k, zh), "in their times");
    assert_eq!(texts(&k, zh + 1), LINES.map(|l| format!("译{}", l.2.len())));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().subs.len(), 1);
    pretend(None);
    // without the application there is nobody to ask
    assert_eq!(status("en", "zh"), Status::Unavailable);
}
/// What macOS does not have is refused before anything is written, each with its own reason and what to do; a translator that drops a text, loses a term or
/// its sign, or stops, leaves nothing half done; another provider is none.
#[test]
fn what_is_not_there_is_refused() {
    let _g = ONE.lock();
    let k = film_with_subtitles("b-translate-no");
    let a = |more: Value| {
        let mut x = json!({"op": "translate", "language": "zh", "provider": "apple"});
        x.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        x
    };
    let before = serde_json::to_string(&*k.p()).unwrap();
    for (s, words) in [(Status::NotInstalled, &["not installed", "System Settings", "downloads nothing"][..]), (Status::Unsupported, &["does not translate from en"]), (Status::Unavailable, &["no translation here"]), (Status::NoAnswer, &["does not answer"])] {
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = calls.clone();
        pretend(Some(Box::new(move |_, _, t| {
            c.fetch_add(t.is_some() as usize, std::sync::atomic::Ordering::SeqCst);
            Err(s)
        })));
        let e = k.no("subtitle", a(json!({})));
        assert!(words.iter().all(|w| e.contains(w)), "{s:?}: {e}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0, "{s:?}: nothing was given to it");
    }
    // one that does as it likes with a term: the sentence is asked for again with a sign, which stays
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|x| format!("译{}", x.replace("Sayram Lake", "某湖").replace("Sayram lake", "某湖"))).collect()))));
    let o = k.ok("subtitle", a(json!({"glossary": {"Sayram Lake": "赛湖"}})));
    assert_eq!(o["count"], 5);
    let zh = k.p().active().unwrap().subs.iter().position(|t| t.language == "zh-Hans").unwrap() + 1;
    assert!(texts(&k, zh)[1].contains("赛湖") && texts(&k, zh)[4].contains("赛湖"), "{:?}", texts(&k, zh));
    k.ok("history", json!({"op": "undo"}));
    // one that loses the sign as well
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|_| "译文".to_string()).collect()))));
    let e = k.no("subtitle", a(json!({"glossary": {"Sayram Lake": "赛湖"}})));
    assert!(e.contains("glossary: 2 terms") && e.contains("'Sayram Lake' is '赛湖'"), "{e}");
    // empty texts are not written
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|_| String::new()).collect()))));
    assert!(k.no("subtitle", a(json!({}))).contains("empty"));
    pretend(None);
    for (bad, word) in [(a(json!({"texts": ["a"]})), "provider=caller"), (json!({"op": "translate", "language": "zh", "provider": "cloud"}), "there is no 'cloud'")] {
        assert!(k.no("subtitle", bad).contains(word));
    }
    assert!(serde_json::to_string(&*k.p()).unwrap().len() == before.len());
}
/// A term that lies in another one, a term with signs, one that begins a word, and a text that is Chinese already: each term of the glossary as it says, the longer one
/// first (judged on fcab7fa9).
#[test]
fn terms_that_lie_in_each_other() {
    let _g = ONE.lock();
    let k = empty("b-translate-terms");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "23.976", "size": [320, 180]}));
    let lines = ["Lake Sayram is a lake.", "Sayram is near C++ (the lake).", "The lakeside sleeps.", "a.b is not aXb"];
    for (i, t) in lines.iter().enumerate() {
        k.ok("subtitle", json!({"op": "add", "text": t, "at": 1.0 + 3.0 * i as f64, "dur": 2.0}));
    }
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    // a translator that keeps signs and drops every Latin word it knows
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|x| format!("译{}", x.replace("Sayram", "某").replace("Lake", "湖").replace("lake", "湖").replace("C++", "丙").replace("a.b", "点"))).collect()))));
    let before = k.p().active().unwrap().subs[0].clone();
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple", "glossary": {"Lake Sayram": "赛里木湖", "Sayram": "赛里木", "C++": "西加加", "a.b": "甲乙"}}));
    assert_eq!(o["count"], 4, "{o}");
    let p = k.p();
    let subs = &p.active().unwrap().subs;
    let zh = subs.iter().find(|t| t.language == "zh-Hans").unwrap();
    let t: Vec<String> = zh.clips.iter().map(|c| c.gen_params.text("text").to_string()).collect();
    println!("{t:?}");
    assert!(t[0].contains("赛里木湖") && t[1].contains("赛里木") && t[1].contains("西加加") && t[3].contains("甲乙"), "{t:?}");
    assert!(zh.clips.iter().zip(&before.clips).all(|(a, b)| (a.start, a.dur) == (b.start, b.dur)));
    pretend(None);
}
/// A term that begins as another one does: the longer one is meant where it stands (judged on fcab7fa9).
#[test]
fn a_term_that_begins_another_one() {
    let _g = ONE.lock();
    let k = empty("b-translate-prefix");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    for (i, t) in ["We stayed at Sayram Lake.", "Sayram is far."].iter().enumerate() {
        k.ok("subtitle", json!({"op": "add", "text": t, "at": 1.0 + 3.0 * i as f64, "dur": 2.0}));
    }
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|x| format!("译{}", x.replace("Sayram", "某").replace("Lake", "湖"))).collect()))));
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple", "glossary": {"Sayram": "赛里木", "Sayram Lake": "赛里木湖"}}));
    assert_eq!(o["count"], 2, "{o}");
    let p = k.p();
    let zh = p.active().unwrap().subs.iter().find(|t| t.language == "zh-Hans").unwrap().clone();
    assert!(zh.clips[0].gen_params.text("text").contains("赛里木湖") && zh.clips[1].gen_params.text("text").contains("赛里木"), "{:?}", zh.clips.iter().map(|c| c.gen_params.text("text").to_string()).collect::<Vec<_>>());
    pretend(None);
}
/// A term that lies in a longer one is asked for where it stands by itself, whatever the glossary calls the longer one; inside of a word it is none.
#[test]
fn a_term_is_meant_where_it_stands_by_itself() {
    let _g = ONE.lock();
    let k = empty("b-translate-alone");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let lines = ["We stayed at Sayram Lake.", "Sayram Lake lies north of Sayram.", "The lakeside of the lake.", "Great Sayram Lake and Sayram Lake"];
    for (i, t) in lines.iter().enumerate() {
        k.ok("subtitle", json!({"op": "add", "text": t, "at": 1.0 + 3.0 * i as f64, "dur": 2.0}));
    }
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    let glossary = json!({"Sayram": "赛里木", "Sayram Lake": "净海", "Great Sayram Lake": "大净海", "lake": "湖泊"});
    // by the caller: what each line asks for
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "glossary": glossary}));
    let terms = |i: usize| o["items"][i]["terms"].as_object().map(|m| { let mut v = m.keys().cloned().collect::<Vec<_>>(); v.sort(); v }).unwrap_or_default();
    assert_eq!([terms(0), terms(1), terms(2), terms(3)], [vec!["Sayram Lake"], vec!["Sayram", "Sayram Lake"], vec!["lake"], vec!["Great Sayram Lake", "Sayram Lake"]], "{o}");
    let texts = json!(["我们住在净海。", "净海在赛里木以北。", "湖泊岸边。", "大净海和净海"]);
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "glossary": glossary, "texts": texts}));
    assert_eq!(o["count"], 4, "{o}");
    k.ok("history", json!({"op": "undo"}));
    // by the translation of macOS (one that leaves signs and knows none of the words): the sign of each stands where that term stands, and nowhere else
    let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let s2 = seen.clone();
    pretend(Some(Box::new(move |_, _, t| {
        let t = t.unwrap_or(&[]);
        s2.lock().unwrap().push(t.to_vec());
        Ok(t.iter().map(|x| format!("译{x}")).collect())
    })));
    let o = k.ok("subtitle", json!({"op": "translate", "language": "zh", "provider": "apple", "glossary": glossary}));
    assert_eq!(o["count"], 4, "{o}");
    let p = k.p();
    let zh = p.active().unwrap().subs.iter().find(|t| t.language == "zh-Hans").unwrap().clone();
    let t: Vec<String> = zh.clips.iter().map(|c| c.gen_params.text("text").replace('\n', "")).collect();
    let want = [("净海", 1, 0), ("净海", 1, 1), ("湖泊", 1, 0), ("净海", 2, 0)];
    for (x, (term, n, places)) in t.iter().zip(want) {
        assert_eq!((x.matches(term).count(), x.matches("赛里木").count()), (n, places), "{t:?}");
    }
    assert!(t[2].contains("lakeside") && t[3].contains("大净海"), "{t:?}");
    pretend(None);
}
/// A language without spaces that is not written in wide letters (Thai): a term is found inside of what is written without a break, from it and into it (judged on
/// a5a9f8ab).
#[test]
fn a_term_in_thai_is_found_and_enforced() {
    let _g = ONE.lock();
    let mut said = vec![];
    // into Thai: the translator has it right, word beside word
    let k = empty("b-translate-thai");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("subtitle", json!({"op": "add", "text": "We stayed at Sayram Lake.", "at": 1.0, "dur": 2.0}));
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|_| "เราพักที่ทะเลสาบไซรัมเมื่อวาน".to_string()).collect()))));
    let o = k.run("subtitle", json!({"op": "translate", "language": "th", "provider": "apple", "glossary": {"Sayram Lake": "ทะเลสาบไซรัม"}}));
    said.push(("into", o.map(|o| o["count"] == 1).map_err(|e| format!("{e:#}"))));
    // from Thai: a translator that does not know it and leaves signs as they are
    let k = empty("b-translate-thai-from");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("subtitle", json!({"op": "add", "text": "เราพักที่ทะเลสาบไซรัมเมื่อวาน", "at": 1.0, "dur": 2.0}));
    k.ok("subtitle", json!({"op": "language", "language": "th"}));
    pretend(Some(Box::new(|_, _, t| Ok(t.unwrap_or(&[]).iter().map(|x| if x.contains("QX0Z") { "We stayed at QX0Z.".to_string() } else { "We stayed at a lake.".to_string() }).collect()))));
    let o = k.run("subtitle", json!({"op": "translate", "language": "en", "provider": "apple", "glossary": {"ทะเลสาบไซรัม": "Sayram Lake"}}));
    let there = k.p().active().unwrap().subs.iter().flat_map(|t| t.clips.iter().map(|c| c.gen_params.text("text").replace('\n', " ")).collect::<Vec<_>>()).any(|t| t.contains("Sayram Lake"));
    said.push(("from", o.map(|_| there).map_err(|e| format!("{e:#}"))));
    pretend(None);
    println!("{said:?}");
    assert!(said.iter().all(|s| s.1 == Ok(true)), "{said:?}");
}
/// The same of the other scripts that part no words, of a Latin name that stands among such letters, and of a term that is a part of a syllable of another word: each
/// way, by the caller.
#[test]
fn terms_of_scripts_that_part_no_words() {
    let _g = ONE.lock();
    let lake = ("Sayram Lake", "We stayed at Sayram Lake.");
    for (language, term, line, other) in [
        ("th", "ทะเลสาบไซรัม", "เราพักที่ทะเลสาบไซรัมเมื่อวาน", "เราพักที่ทะเลเมื่อวาน"),
        // (a term and the same letters with a tone, or behind a vowel that is written in front, are two words)
        ("th", "ที", "มาที", "มาที่นี่"),
        ("th", "กม", "ไปกม", "เกม"),
        ("th", "Sayram", "เราไปSayramเมื่อวาน", "เราไปSayramsเมื่อวาน"),
        ("lo", "ທະເລສາບ", "ພວກເຮົາໄປທະເລສາບມື້ວານ", "ພວກເຮົາໄປທະເລມື້ວານ"),
        ("km", "បឹងសៃរ៉ាំ", "យើងស្នាក់នៅបឹងសៃរ៉ាំម្សិលមិញ", "យើងស្នាក់នៅបឹងម្សិលមិញ"),
        ("my", "ဆိုင်ရမ်ကန်", "မနေ့ကဆိုင်ရမ်ကန်မှာတည်းတယ်", "မနေ့ကကန်မှာတည်းတယ်"),
    ] {
        if pn_speech::Language::find(language).is_none() {
            println!("{language} is no language of captions here");
            continue;
        }
        // from it: the term is asked for where it stands, and nowhere else
        let k = empty("b-translate-unparted");
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        for (i, t) in [line, other].iter().enumerate() {
            k.ok("subtitle", json!({"op": "add", "text": t, "at": 1.0 + 3.0 * i as f64, "dur": 2.0}));
        }
        k.ok("subtitle", json!({"op": "language", "language": language}));
        let o = k.ok("subtitle", json!({"op": "translate", "language": "en", "glossary": {term: lake.0}}));
        assert_eq!((o["items"][0]["terms"][term].as_str(), o["items"][1].get("terms")), (Some(lake.0), None), "{language} {term}: {o}");
        let wrong = k.no("subtitle", json!({"op": "translate", "language": "en", "glossary": {term: lake.0}, "texts": ["We were there.", "We were there."]}));
        assert!(wrong.contains("0:") && !wrong.contains("1:"), "{language} {term}: {wrong}");
        // into it: what has the term is taken, what has none is not
        let k = empty("b-translate-unparted-into");
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        k.ok("subtitle", json!({"op": "add", "text": lake.1, "at": 1.0, "dur": 2.0}));
        k.ok("subtitle", json!({"op": "language", "language": "en"}));
        k.no("subtitle", json!({"op": "translate", "language": language, "glossary": {lake.0: term}, "texts": [other]}));
        let o = k.ok("subtitle", json!({"op": "translate", "language": language, "glossary": {lake.0: term}, "texts": [line]}));
        assert_eq!(o["count"], 1, "{o}");
    }
}
