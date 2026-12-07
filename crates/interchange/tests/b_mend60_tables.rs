//! title-data: short tables that nothing says the encoding of. Measured by words that nobody chose for it: those of the interface in its seven languages, each alone and below a
//! heading, in the encodings of Windows and in UTF-8. (The judge's words are in commands judge16_place.)
use pn_interchange::{cells, read_as};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// A text in another encoding, by iconv, what that has not left out.
fn iconv(from: &str, to: &str, b: &[u8]) -> Vec<u8> {
    let mut c = Command::new("iconv").args(["-c", "-f", from, "-t", to]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let (mut i, b) = (c.stdin.take().unwrap(), b.to_vec());
    let w = std::thread::spawn(move || drop(i.write_all(&b)));
    let o = c.wait_with_output().unwrap().stdout;
    w.join().unwrap();
    o
}
/// Words in another encoding; None: it has not all of their characters. (A line for a word: no second byte of these encodings is the end of a line.)
fn written(words: &[String], enc: &str) -> Vec<Option<Vec<u8>>> {
    let there = iconv("UTF-8", enc, words.iter().map(|w| format!("{w}\n")).collect::<String>().as_bytes());
    let back = String::from_utf8(iconv(enc, "UTF-8", &there)).unwrap();
    let v: Vec<&[u8]> = there.split(|c| *c == b'\n').take(words.len()).collect();
    let back: Vec<&str> = back.split('\n').take(words.len()).collect();
    assert_eq!((v.len(), back.len()), (words.len(), words.len()), "{enc}");
    words.iter().zip(v).zip(back).map(|((w, b), x)| (w == x).then(|| b.to_vec())).collect()
}
fn tsv(lang: &str) -> Vec<String> {
    let t = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../ui/src/words/{lang}.tsv"))).unwrap();
    let mut v: BTreeSet<String> = t.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit('\t').next()).map(|w| w.trim().to_string()).collect();
    v.retain(|w| !w.is_ascii() && w.chars().count() <= 8 && !w.contains(['{', '"', ',', '\t', ';', '…', '“', '”', '—', '–', '’', '×', '°', '→', '≥', '±', 'µ', '·', '²', '³', '‘', '«', '»', '〜', '−', '‖', '\u{a0}', '\u{202f}']));
    v.into_iter().collect()
}
/// Chinese words of the interface: literals of the window's source that are two to four characters of Chinese.
fn chinese() -> Vec<String> {
    let mut v = BTreeSet::new();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../views/src")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p)
            } else if p.extension().is_some_and(|x| x == "rs") {
                let t = std::fs::read_to_string(&p).unwrap();
                v.extend(t.split('"').filter(|w| (2..=4).contains(&w.chars().count()) && w.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))).map(str::to_string))
            }
        }
    }
    v.into_iter().collect()
}
/// How many are read as they were written, and which are not.
fn wrong(words: &[String], enc: &str) -> (usize, Vec<String>) {
    let (mut n, mut bad) = (0, vec![]);
    for (w, b) in words.iter().zip(written(words, enc)) {
        let Some(b) = b else { continue };
        for head in ["", "Text\n"] {
            n += 1;
            let b = [head.as_bytes(), &b, b"\n"].concat();
            let got = cells(&b).map(|r| r.iter().map(|c| c.join(",")).collect::<Vec<_>>().join("|")).unwrap_or_else(|e| format!("refused: {e:#}").chars().take(16).collect());
            let want = format!("{}{w}", head.replace('\n', "|"));
            if got != want {
                bad.push(format!("{want}: {got} ({})", read_as(&b, None).map_or("none", |r| r.encoding.name())))
            }
        }
    }
    (n, bad)
}
#[test]
fn words_of_the_interface_as_short_tables() {
    let zh = chinese();
    let all: [(&str, &str, Vec<String>, f64); 12] = [
        ("Chinese", "GB18030", zh.clone(), 0.025),
        ("Chinese", "BIG5", zh.clone(), 0.02),
        ("Japanese", "SHIFT_JIS", tsv("ja"), 0.005),
        ("Korean", "EUC-KR", tsv("ko"), 0.025),
        ("German", "WINDOWS-1252", tsv("de"), 0.01),
        ("French", "WINDOWS-1252", tsv("fr"), 0.025),
        ("Spanish", "WINDOWS-1252", tsv("es"), 0.015),
        ("German", "UTF-8", tsv("de"), 0.0),
        ("French", "UTF-8", tsv("fr"), 0.0),
        ("Spanish", "UTF-8", tsv("es"), 0.0),
        ("Chinese", "UTF-8", zh, 0.0),
        ("Korean", "UTF-8", tsv("ko"), 0.0),
    ];
    let mut red = vec![];
    for (lang, enc, words, most) in all {
        let (n, bad) = wrong(&words, enc);
        let share = bad.len() as f64 / n.max(1) as f64;
        println!("{lang} in {enc}: {} of {n} wrong ({:.1} %): {}", bad.len(), share * 100.0, bad.iter().take(12).cloned().collect::<Vec<_>>().join("; "));
        assert!(n > 100, "{lang} in {enc}: only {n} words");
        if share > most {
            red.push(format!("{lang} in {enc}: {:.1} %", share * 100.0))
        }
    }
    assert!(red.is_empty(), "{red:#?}");
}
