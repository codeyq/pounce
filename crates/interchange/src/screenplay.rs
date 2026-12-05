//! Screenplays: what is said in them, by whom, in which scene (txt-script-align). Three kinds are read:
//!  * Fountain, by its published syntax (fountain.io/syntax, version 1.1): title page, scene headings (INT, EXT, EST, INT./EXT., INT/EXT, I/E,
//!    or forced by a leading `.`), characters (a line in capitals after an empty one, with a line under it; forced by `@`; extensions in
//!    brackets; `^` of dual dialogue), parentheticals, dialogue, transitions, centred text, notes `[[ ]]`, boneyard `/* */`, sections `#`,
//!    synopses `=`, page breaks `===`, lyrics `~`, emphasis `*` `_` and the escape `\`. Scripts without capitals (Chinese, Japanese, Korean,
//!    Arabic, Hebrew) force their characters by `@`; where such a script forces none, a short line that is a name and no sentence is one.
//!    Brackets may be full-width.
//!  * Final Draft FDX, its XML (`FinalDraft/Content/Paragraph` with `Type` Scene Heading, Character, Dialogue, Parenthetical, Action,
//!    Transition; `Text` runs; `DualDialogue` around two speeches), as Final Draft writes it.
//!  * Plain text that is set as a script is (Final Draft, Highland and others write it so: scenes with headings, the name on a line of its own) is read as Fountain. Else a line `NAME: words` is said by NAME (`NAME:` alone: the next line), a heading as in Fountain or as scripts are typed (a number first, "第一场",
//!    "内景 厨房 夜", "○台所") starts a scene, lines behind a triangle are what is done, other lines are said by nobody named.
//!
//! Only what is spoken is a line: actions, parentheticals (how it is said stands in brackets, before or among the words), transitions and notes are not looked for in recordings.
use crate::xml;
use pn_base::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fountain,
    Fdx,
    Text,
}
impl Kind {
    pub const NAMES: [&'static str; 3] = ["fountain", "fdx", "text"];
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "fountain" => Some(Kind::Fountain),
            "fdx" => Some(Kind::Fdx),
            "text" | "txt" => Some(Kind::Text),
            _ => None,
        }
    }
    /// By the name of a file, else by what is in it.
    pub fn of(name: &str, text: &str) -> Kind {
        let ext = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "fdx" => Kind::Fdx,
            "fountain" | "spmd" => Kind::Fountain,
            "txt" | "text" if !typeset(text) => Kind::Text,
            _ if text.trim_start().starts_with("<?xml") || text.contains("<FinalDraft") => Kind::Fdx,
            // (scenes are headed alike in both: who speaks stands on a line of its own, or before a colon)
            _ if text.lines().any(|l| heading(l).is_some()) && fountain(text).lines.len() >= plain(text).lines.iter().filter(|l| !l.speaker.is_empty()).count() => Kind::Fountain,
            _ => Kind::Text,
        }
    }
}
/// Plain text as screenwriting programs write a script: who speaks stands on a line of its own, in capitals or again and again, and what is said below it.
fn typeset(text: &str) -> bool {
    let said = fountain(text).lines;
    let mut names: Vec<&str> = said.iter().map(|l| &*l.speaker).collect();
    names.sort_unstable();
    names.iter().any(|n| !n.chars().any(caseless)) || names.windows(2).any(|w| w[0] == w[1])
}
/// A line that somebody says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spoken {
    /// Counted from 1, in the order of the script.
    pub number: usize,
    /// Its scene heading, "" before the first.
    pub scene: String,
    /// Who says it, without extensions; "" = not named.
    pub speaker: String,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screenplay {
    pub title: String,
    pub scenes: Vec<String>,
    pub lines: Vec<Spoken>,
}
pub fn read(bytes: &[u8], kind: Kind) -> Result<Screenplay> {
    let mut s = match kind {
        Kind::Fdx => fdx(bytes)?,
        _ => {
            let text = crate::text::decode(bytes, None)?.text;
            if kind == Kind::Fountain { fountain(&text) } else { plain(&text) }
        }
    };
    for (i, l) in s.lines.iter_mut().enumerate() {
        l.number = i + 1
    }
    ensure!(!s.lines.is_empty(), "nobody says anything in this script: no dialogue was found");
    Ok(s)
}
/// A scene heading: without the dot that forces one in Fountain.
fn heading(line: &str) -> Option<String> {
    let l = line.trim();
    if let Some(rest) = l.strip_prefix('.').filter(|r| !r.starts_with('.') && !r.is_empty()) {
        return Some(rest.trim().to_string());
    }
    let up = l.to_ascii_uppercase();
    const STARTS: [&str; 6] = ["INT./EXT", "INT/EXT", "I/E", "INT", "EXT", "EST"];
    let hit = STARTS.iter().any(|s| up.strip_prefix(s).is_some_and(|r| r.starts_with(['.', ' '])));
    (hit || typed(l)).then(|| l.to_string())
}
/// A heading as scripts are typed: its number first ("12. INT. HOUSE", "3、外景 车站 日"), "第一场 …", where and when in Chinese ("内景 厨房 夜", "厨房 夜 内"), "○台所".
fn typed(l: &str) -> bool {
    if l.starts_with(['○', '〇']) && l.chars().count() > 1 {
        return true;
    }
    if l.chars().count() > 48 || l.contains(['。', '！', '？', '!', '?', '；', ';']) {
        return false;
    }
    // (of what stands before a colon: "内景：厨房", not "导演：外景拍完了")
    let head = l.split([':', '：']).next().unwrap_or("").trim();
    let number = |c: char| c.is_ascii_digit() || "〇零一二三四五六七八九十百０１２３４５６７８９".contains(c);
    let ends = |r: &str| r.is_empty() || r.starts_with([' ', '\u{3000}', '\t', '、', '.', '．', '，', '-', '—', '（', '(']);
    for (open, close) in [("第", &["场", "幕", "集", "折"][..]), ("场景", &[""]), ("场次", &[""]), ("场", &[""])] {
        let Some(r) = head.strip_prefix(open).map(str::trim_start).filter(|r| r.starts_with(number)) else { continue };
        let r = r.trim_start_matches(number);
        if close.iter().any(|c| r.strip_prefix(c).is_some_and(ends)) {
            return true;
        }
    }
    let rest = head.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-').trim_start_matches(['.', '、', '．', ')', '）', ' ', '\u{3000}', '\t']);
    let numbered = rest.len() < head.len() && head.starts_with(|c: char| c.is_ascii_digit());
    if numbered && rest != l && ["INT", "EXT", "EST", "I/E"].iter().any(|s| rest.to_ascii_uppercase().strip_prefix(s).is_some_and(|r| r.starts_with(['.', ' ', '/']))) {
        return true;
    }
    let words: Vec<&str> = rest.split([' ', '\u{3000}', '\t', '，', '、', '/', '·', '-', '—', '.', '．']).filter(|w| !w.is_empty()).collect();
    const WHERE: [&str; 10] = ["内景", "外景", "内外景", "日内", "日外", "夜内", "夜外", "晨内", "晨外", "昏外"];
    const WHEN: [&str; 16] = ["日", "夜", "晨", "昏", "清晨", "早晨", "上午", "中午", "午后", "下午", "黄昏", "傍晚", "晚上", "夜晚", "深夜", "凌晨"];
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    has(&WHERE) || words.len() > 1 && has(&["内", "外"]) && (numbered || has(&WHEN))
}
/// What is done, behind a triangle.
fn done(t: &str) -> bool {
    t.starts_with(['△', '▲', '∆', 'Δ'])
}
/// From one scene into the next.
fn transition(t: &str) -> bool {
    let x = t.trim_end_matches(['.', '。', ':', '：', ' ']);
    const ALL: [&str; 17] = ["FADE IN", "FADE OUT", "FADE TO BLACK", "CUT TO BLACK", "THE END", "切至", "切", "淡入", "淡出", "淡入淡出", "叠化", "化入", "化出", "黑场", "剧终", "全剧终", "完"];
    ALL.contains(&x) || x.ends_with(" TO") && t.ends_with(':') && !x.contains(char::is_lowercase)
}
/// Without notes, boneyard and the marks of emphasis.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n)
                }
            }
            '*' | '_' => {}
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn without(text: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(open) {
        out.push_str(&rest[..i]);
        match rest[i + open.len()..].find(close) {
            Some(j) => rest = &rest[i + open.len() + j + close.len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}
/// Brackets around what is not said, or what is not of the name.
const OPEN: [char; 2] = ['(', '（'];
fn in_brackets(t: &str) -> bool {
    t.starts_with(OPEN) && t.ends_with([')', '）'])
}
/// Without what stands in brackets: how it is said. `all`: wherever it stands; else in full-width brackets, and before the first word.
fn unsaid(t: &str, all: bool) -> String {
    let (mut out, mut held, mut depth, mut skip) = (String::with_capacity(t.len()), String::new(), 0, false);
    for c in t.chars() {
        if "(（[【〔".contains(c) {
            if depth == 0 {
                skip = all || "（【〔".contains(c) || out.trim().is_empty();
                held.clear()
            }
            depth += 1
        }
        if depth == 0 {
            out.push(c);
            continue;
        }
        held.push(c);
        if ")）]】〕".contains(c) {
            depth -= 1;
            if depth == 0 && !skip {
                out.push_str(&held)
            }
        }
    }
    // (a bracket that nobody closed is none)
    if depth > 0 {
        out.push_str(&held)
    }
    out.trim().to_string()
}
/// Who says a line of plain text, and what: `NAME: words`, where the name may have something in brackets behind it. None: nobody is named.
fn named(t: &str) -> Option<(String, &str)> {
    let (mut depth, mut last, mut colon) = (0, ' ', None);
    for (i, c) in t.char_indices() {
        match c {
            '(' | '（' | '[' | '【' => depth += 1,
            ')' | '）' | ']' | '】' => depth -= 1,
            // (6:30 is a time)
            ':' | '：' if depth == 0 && !(last.is_ascii_digit() && t[i + c.len_utf8()..].starts_with(|c: char| c.is_ascii_digit())) => {
                colon = Some((i, i + c.len_utf8()));
                break;
            }
            _ => {}
        }
        last = c
    }
    let (i, rest) = colon?;
    let who = unsaid(&t[..i], true);
    // a title before a name is no end of a sentence
    let title = |w: &str| !w.contains('.') || w.len() <= 4 && w.starts_with(char::is_uppercase);
    let name = who.chars().any(char::is_alphabetic) && who.chars().count() <= 24 && !who.contains([',', '，', '。', '！', '？', '!', '?']) && who.split_whitespace().all(title);
    name.then(|| (who, t[rest..].trim()))
}
/// What stands before a colon and is nobody: what is heard, read or needed in a scene.
fn nobody(who: &str) -> bool {
    const THEY: [&str; 20] = ["人物", "出场人物", "登场人物", "时间", "地点", "场景", "场次", "道具", "字幕", "音乐", "音效", "备注", "super", "title", "sfx", "music", "characters", "location", "setting", "note"];
    THEY.contains(&who.to_lowercase().as_str())
}
/// A letter of a script that has no capitals.
fn caseless(c: char) -> bool {
    c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase()
}
/// A character cue: the name without extensions and marks; None when the line is none. `marked`: the script says with `@` who speaks where
/// there are no capitals.
fn cue(line: &str, marked: bool) -> Option<String> {
    let l = line.trim();
    let (l, forced) = match l.strip_prefix('@') {
        Some(r) => (r, true),
        None => (l, false),
    };
    let l = l.trim_end_matches('^').trim();
    let name = l.split(OPEN).next().unwrap_or("").trim();
    if name.is_empty() {
        return None;
    }
    // letters without capitals are no capitals: a name of them is short and no sentence
    let plain = || !marked && name.chars().count() <= 12 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '·' | '・' | '-' | '\''));
    let capitals = !name.chars().any(char::is_lowercase) && if name.chars().any(caseless) { plain() } else { name.chars().any(char::is_alphabetic) };
    (forced || capitals && !name.ends_with("TO:") && heading(name).is_none()).then(|| name.to_string())
}
pub fn fountain(text: &str) -> Screenplay {
    let text = without(&without(&text.replace("\r\n", "\n").replace('\r', "\n"), "/*", "*/"), "[[", "]]");
    let mut s = Screenplay::default();
    let all: Vec<&str> = text.lines().collect();
    let mut i = 0;
    // a title page: keys and values up to the first empty line
    if all.first().is_some_and(|l| l.split_once(':').is_some_and(|(k, _)| !k.is_empty() && !k.contains(' ') || k.trim().eq_ignore_ascii_case("draft date"))) {
        while i < all.len() && !all[i].trim().is_empty() {
            if let Some((k, v)) = all[i].split_once(':') {
                if k.trim().eq_ignore_ascii_case("title") {
                    s.title = clean(v.trim());
                    // a title over several lines goes on indented
                    let mut j = i + 1;
                    while j < all.len() && all[j].starts_with([' ', '\t']) && !all[j].trim().is_empty() {
                        s.title = format!("{} {}", s.title, clean(all[j].trim())).trim().to_string();
                        j += 1;
                    }
                }
            }
            i += 1;
        }
    }
    let marked = all.iter().filter_map(|l| l.trim().strip_prefix('@')).any(|l| l.chars().any(caseless));
    let mut scene = String::new();
    while i < all.len() {
        let line = all[i];
        let t = line.trim();
        let before_empty = i == 0 || all[i - 1].trim().is_empty();
        if t.is_empty() || t.starts_with('#') || t.starts_with('=') || t.starts_with('~') || t.starts_with('!') || done(t) {
            i += 1;
            continue;
        }
        if before_empty {
            if let Some(h) = heading(t) {
                scene = clean(&h);
                s.scenes.push(scene.clone());
                i += 1;
                continue;
            }
        }
        let next = all.get(i + 1).map(|l| l.trim()).unwrap_or("");
        if before_empty && !next.is_empty() {
            if let Some(name) = cue(t, marked) {
                // dialogue up to the next empty line; parentheticals are not said
                let mut said: Vec<String> = vec![];
                let mut j = i + 1;
                while j < all.len() && !all[j].trim().is_empty() {
                    let d = all[j].trim();
                    if !in_brackets(d) && !done(d) {
                        said.push(clean(&unsaid(d, false)));
                    }
                    j += 1;
                }
                let text = said.join(" ").trim().to_string();
                // (the first page, as it is set: the title, and below it who wrote it)
                let first = said.first().map_or(String::new(), |l| l.to_lowercase());
                let by = first == "by" || ["written by", "screenplay by", "编剧：", "编剧:"].iter().any(|w| first.starts_with(w));
                if s.scenes.is_empty() && by {
                    if s.title.is_empty() {
                        s.title = clean(&name)
                    }
                } else if !text.is_empty() {
                    s.lines.push(Spoken { number: 0, scene: scene.clone(), speaker: clean(&name), text });
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    s
}
pub fn plain(text: &str) -> Screenplay {
    let mut s = Screenplay::default();
    let mut scene = String::new();
    // a name by itself: the next line is said by it
    let mut next = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            next.clear();
            continue;
        }
        if let Some(h) = heading(t) {
            scene = clean(&h);
            s.scenes.push(scene.clone());
            next.clear();
            continue;
        }
        // stage directions are not said
        if t.starts_with(['(', '[', '（', '【']) && t.ends_with([')', ']', '）', '】']) && unsaid(t, true).is_empty() || done(t) || transition(t) {
            continue;
        }
        let (speaker, said) = match named(t) {
            Some((who, _)) if nobody(&who) => continue,
            Some((who, "")) => {
                next = who;
                continue;
            }
            Some((who, said)) => (who, unsaid(said, true)),
            None if !next.is_empty() => (next.clone(), unsaid(t, true)),
            None => (String::new(), t.to_string()),
        };
        next.clear();
        let text = clean(&said);
        if !text.is_empty() {
            s.lines.push(Spoken { number: 0, scene: scene.clone(), speaker, text })
        }
    }
    s
}
pub fn fdx(bytes: &[u8]) -> Result<Screenplay> {
    let root = xml::parse(bytes).context("not a Final Draft document (FDX): its XML is broken")?;
    ensure!(root.name == "FinalDraft", "not a Final Draft document (FDX): its root is <{}>, not <FinalDraft>", root.name);
    let content = root.child("Content").context("a Final Draft document without <Content>")?;
    let mut s = Screenplay::default();
    if let Some(t) = root.path(&["TitlePage", "Content"]) {
        s.title = t.all("Paragraph").map(|p| p.deep_text().trim().to_string()).find(|x| !x.is_empty()).unwrap_or_default();
    }
    let mut scene = String::new();
    let mut speaker = String::new();
    let mut paragraphs: Vec<&xml::Element> = vec![];
    for e in content.elements() {
        match e.name.as_str() {
            "Paragraph" => {
                paragraphs.push(e);
                // two speeches side by side
                for d in e.all("DualDialogue") {
                    paragraphs.extend(d.all("Paragraph"))
                }
            }
            "DualDialogue" => paragraphs.extend(e.all("Paragraph")),
            _ => {}
        }
    }
    for p in paragraphs {
        let text: String = p.all("Text").map(|t| t.deep_text()).collect::<String>();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text = if p.get("Type") == Some("Dialogue") { unsaid(&text, false) } else { text };
        match p.get("Type").unwrap_or("") {
            "Scene Heading" => {
                scene = text;
                s.scenes.push(scene.clone());
                speaker.clear();
            }
            "Character" => {
                if let Some(l) = s.lines.last_mut() {
                    l.number = 0
                }
                speaker = text.split(OPEN).next().unwrap_or("").trim().to_string()
            }
            "Dialogue" if !text.is_empty() => match s.lines.last_mut() {
                // a speech that a parenthetical interrupted goes on
                Some(l) if l.speaker == speaker && !speaker.is_empty() && l.scene == scene && l.number == usize::MAX => l.text = format!("{} {text}", l.text),
                _ => s.lines.push(Spoken { number: usize::MAX, scene: scene.clone(), speaker: speaker.clone(), text }),
            },
            "Parenthetical" => {}
            _ => {
                // anything else ends a speech
                if let Some(l) = s.lines.last_mut() {
                    l.number = 0
                }
                speaker.clear()
            }
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fountain_by_its_syntax() {
        let doc = "Title: Brick & Steel\nCredit: Written by\nAuthor: Nobody\n\nINT. HOUSE - DAY\n\nANNA walks in. [[a note]]\n\nANNA (V.O.)\n(quietly)\nWe had *driven* all night.\nTo see _this_.\n\n@McCLANE\nYippee \\*ki\\* yay.\n\nBOB ^\nNot me.\n\nCUT TO:\n\n.FLASHBACK\n\n/* BOB\nCut line. */\n\nanna\nlowercase is no cue.\n\n# Act two\n\nEXT. FIELD - NIGHT\n\nBOB\nIt was cold.\n";
        let s = read(doc.as_bytes(), Kind::Fountain).unwrap();
        assert_eq!(s.title, "Brick & Steel");
        assert_eq!(s.scenes, ["INT. HOUSE - DAY", "FLASHBACK", "EXT. FIELD - NIGHT"]);
        let l: Vec<(usize, &str, &str, &str)> = s.lines.iter().map(|l| (l.number, l.scene.as_str(), l.speaker.as_str(), l.text.as_str())).collect();
        assert_eq!(
            l,
            [
                (1, "INT. HOUSE - DAY", "ANNA", "We had driven all night. To see this."),
                (2, "INT. HOUSE - DAY", "McCLANE", "Yippee *ki* yay."),
                (3, "INT. HOUSE - DAY", "BOB", "Not me."),
                (4, "EXT. FIELD - NIGHT", "BOB", "It was cold."),
            ]
        );
        assert_eq!(Kind::of("x.fountain", ""), Kind::Fountain);
        assert_eq!(Kind::of("x", doc), Kind::Fountain);
    }
    /// Letters without capitals are no capitals: what is described is not said, whether the script says with `@` who speaks or not.
    #[test]
    fn scripts_without_capitals() {
        let of = |t: &str| read(t.as_bytes(), Kind::Fountain).unwrap().lines.into_iter().map(|l| (l.speaker, l.text)).collect::<Vec<_>>();
        let want = [("安娜", "我们明天早上就离开这里。"), ("老王", "好。")].map(|(a, b)| (a.to_string(), b.to_string()));
        let described = "夜色很深，风很大。\n他站在窗边，没有说话。\n\n";
        assert_eq!(of(&format!("{described}@安娜\n（小声）\n我们明天早上就离开这里。\n\n她关上了灯\n然后出去\n\n@老王（画外音）\n好。\n")), want);
        assert_eq!(of(&format!("{described}安娜\n（小声）\n我们明天早上就离开这里。\n\n老王（画外音）\n好。\n")), want);
    }
    #[test]
    fn final_draft_and_plain_text() {
        let fdx = br#"<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<FinalDraft DocumentType="Script" Template="No" Version="5">
<Content>
<Paragraph Type="Scene Heading"><Text>INT. HOUSE - DAY</Text></Paragraph>
<Paragraph Type="Action"><Text>Anna walks in.</Text></Paragraph>
<Paragraph Type="Character"><Text>ANNA</Text><Text> (V.O.)</Text></Paragraph>
<Paragraph Type="Dialogue"><Text>We had </Text><Text Style="Italic">driven</Text><Text> all night.</Text></Paragraph>
<Paragraph Type="Parenthetical"><Text>(beat)</Text></Paragraph>
<Paragraph Type="Dialogue"><Text>To see this.</Text></Paragraph>
<DualDialogue>
<Paragraph Type="Character"><Text>BOB</Text></Paragraph>
<Paragraph Type="Dialogue"><Text>Not me.</Text></Paragraph>
<Paragraph Type="Character"><Text>CARL</Text></Paragraph>
<Paragraph Type="Dialogue"><Text>Nor me.</Text></Paragraph>
</DualDialogue>
<Paragraph Type="Transition"><Text>CUT TO:</Text></Paragraph>
</Content>
<TitlePage><Content><Paragraph><Text>Brick &amp; Steel</Text></Paragraph></Content></TitlePage>
</FinalDraft>"#;
        let s = read(fdx, Kind::Fdx).unwrap();
        assert_eq!(s.title, "Brick & Steel");
        let l: Vec<(&str, &str)> = s.lines.iter().map(|l| (l.speaker.as_str(), l.text.as_str())).collect();
        assert_eq!(l, [("ANNA", "We had driven all night. To see this."), ("BOB", "Not me."), ("CARL", "Nor me.")]);
        assert_eq!(s.lines.iter().map(|l| l.number).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(read(b"<html/>", Kind::Fdx).is_err());
        let typed = "1. 内景 厨房 夜\n人物：安娜，老王\n△灯灭了。\n安娜：（小声）我们走吧。（停顿）现在。\n老王（画外音）：\n（笑）好。\n切至：\n第二场 车站 日 外\nDr. Who (to Anna: quietly): At 6:30 [beat] it leaves.\n火车六点开。\n导演：外景拍完了\n第一场雨下得很大，我们没有伞\nBOB: (nods)\n";
        let of = |k: Kind| read(typed.as_bytes(), k).unwrap();
        let l: Vec<(String, String)> = of(Kind::Text).lines.into_iter().map(|l| (l.speaker, l.text)).collect();
        let want = [("安娜", "我们走吧。现在。"), ("老王", "好。"), ("Dr. Who", "At 6:30 it leaves."), ("", "火车六点开。"), ("导演", "外景拍完了"), ("", "第一场雨下得很大，我们没有伞")];
        assert_eq!(l, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(of(Kind::Text).scenes, ["1. 内景 厨房 夜", "第二场 车站 日 外"]);
        assert_eq!((Kind::of("", typed), Kind::of("", "INT. HOUSE\nAnna: We go.\n"), Kind::of("", "INT. HOUSE\n\nShe waits.\n\nANNA\nWe go.\n")), (Kind::Text, Kind::Text, Kind::Fountain));
        let t = read("INT. HOUSE\nAnna: We had driven all night.\n(she sits)\nIt was cold.\n日出：山谷里\n".as_bytes(), Kind::Text).unwrap();
        let l: Vec<(&str, &str)> = t.lines.iter().map(|l| (l.speaker.as_str(), l.text.as_str())).collect();
        assert_eq!(l, [("Anna", "We had driven all night."), ("", "It was cold."), ("日出", "山谷里")]);
        assert_eq!(t.scenes, ["INT. HOUSE"]);
        assert!(read(b"(nothing)\n", Kind::Text).is_err());
    }
}
