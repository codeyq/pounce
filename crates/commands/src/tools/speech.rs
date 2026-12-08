//! What is said: listening (transcripts), reading and finding words, cutting by words. The listening and the arithmetic are in `pn_speech`; here
//! is what it is asked about and what its results are written into.
use super::*;
use crate::permit;
use pn_audio::Assets;
use pn_media::AudioAsset;
use pn_model::edit as ed;
use pn_speech::timeline::{self, Said};
use pn_speech::{Language, State, filler, paper, recognise, search, speakers, store, text, which};
use std::sync::Arc;

pub(super) mod cut;
mod listen;
pub use listen::{As, HeardAs};
mod read;
mod write;

const OPS: &[&str] = &[
    "languages",
    "get",
    "set",
    "import",
    "export",
    "remove",
    "search",
    "speaker",
    "delete",
    "move",
    "place",
    "fillers",
    "pauses",
    "assemble",
    "allow",
    "align_script",
];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "transcribe", title: "Transcribe", zh: "转写语音", core: false, ro: false, destr: false, idem: true, ops: &["create", "speakers"],
            desc: "Listens to recordings on this Mac (nothing is sent anywhere). op=create(ids | clips, language=auto, stream=0, hints?:[names and terms], again?, instead?) writes the words of each media item with their times, confidence and punctuation into the project; what was heard once is kept in the cache, a cancelled run goes on where it stopped. language: zh-Hans, zh-Hant, yue, en, ja, … or auto: found out from short pieces of what is said; auto in the answer says why, which others there are (others) and whether two are spoken (mixed). A second language stands beside the first (instead=en: in place of that one). Corrected words are kept unless again=true. ; op=speakers(ids, count?, stream?) tells the voices in a transcript apart and numbers them in the order they begin to speak (count when you know how many there are). Needs the permission for speech recognition and the language on this Mac (transcript op=languages): where one is missing the person is asked in the window, and the call waits for them.",
            schema: || obj(json!({"ids": strs("Media (\"media:7\")."), "clips": clips_s(), "language": st("Language, or auto (default)."), "stream": int("Audio stream of the media (default 0)."), "hints": strs("Names and terms that are likely."), "again": boolean("Listen again and replace corrected words."), "instead": st("Language of a transcript that goes when this one is there (one that was taken for the wrong language)."), "count": int("Number of speakers."), "timeline": tl_s()})), run: listen::run }.into(),
        D { name: "transcript", title: "Transcript", zh: "转写文本", core: false, ro: false, destr: true, idem: false, ops: OPS,
            desc: "Words of recordings and of the timeline that plays them. Without ids the words are those of the timeline (what its audible clips say, in order, numbered from 0); with ids those of media. op=languages: permission and languages on this Mac ; get(ids?, from?, to?, words:[[first,last]]?, detail=sentences|words|text, speaker? | name?) ; search(query, fuzzy?, in=media|timeline|all, mark?, speaker? | name?) finds words in all transcripts, case, width and punctuation do not matter ; set(id, words:[first,last], text) corrects the spelling, times stay with the words ; import(id, path | items:[{text, start, end}] in source seconds, language?, stream?) takes the words of a subtitle file, or of somebody else who listened ; import(id, path, corrected) puts a corrected document (.txt and .csv always, .srt with corrected=true) in the place of the words that are there: those that stay keep their times, new ones are timed by the sound, who speaks is taken over ; export(path, id? | timeline, from?, to?, speaker?, detail?) writes .txt (paragraphs with timecode and speaker), .csv (a row per sentence, or word) or .srt ; speaker(id, speaker, name?, color?, into? | words?) names or merges speakers, or gives words to one ; remove(ids). Editing the timeline by words: delete(words | text, close=true, all?) takes the words out with picture and sound, ripples (close=false leaves a gap) ; move(words:[first,last], before: word | \"end\") ; place(id, words | from,to in source seconds, mode=insert|append|overwrite, at?, handles?) ; fillers(clips?, phrases?, repeats?, more?:[..], action=preview|delete|lift|mark) finds um, uh, 嗯 … ; pauses(clips?, longest=0.8, keep=0.15, action) shortens pauses between words ; assemble(spans:[{id, words:[first,last] | from,to}] | text | path, handles=0.1, name?, timeline?) builds a rough cut in that order; text is a script whose lines are looked for in all transcripts. Cuts fall into the pauses between words. Word ranges are inclusive. align_script(script: a Fountain, Final Draft (.fdx) or text file | text, format?, ids?, handles=0.1, alternates=8, name?) looks for every line that is said in the script in the transcripts and makes a timeline of them in its order, each said by the take that fits it best (V1, A1), the other takes of a line beside it on the tracks above, switched off; markers name the scenes ; allow is for the person alone (transcribe asks them).",
            schema: || obj(json!({"ids": strs("Media (\"media:7\")."), "id": st("One media item."), "stream": int("Audio stream (default: the first with a transcript)."), "clips": clips_s(), "from": st("Start: timeline time, or source seconds with ids."), "to": st("End."), "words": json!({"type": "array", "description": "Words by number: [first, last] or [[first, last], …], inclusive.", "items": {"type": ["integer", "array"], "items": {"type": "integer"}}}), "text": st("delete: the words; set: the new spelling; assemble, align_script: the script."), "query": st("What is looked for."), "fuzzy": boolean("Also what sounds similar: a quarter of the letters may differ."), "in": en(&["media", "timeline", "all"], "Where (default all)."), "mark": boolean("Put a marker on every hit of the timeline."), "detail": en(&["sentences", "words", "text"], "Default sentences."), "all": boolean("Every place where the text is said, not only one."), "close": boolean("Close the gaps (default true)."), "before": json!({"type": ["integer", "string"], "description": "Word in front of which they go, or \"end\"."}), "mode": en(&["insert", "append", "overwrite"], "Default insert."), "at": time_s(), "handles": num("Seconds kept around the words, never into others."), "phrases": boolean("Also 'you know', 'I mean', 那个, 然后 … that stand apart."), "repeats": boolean("Also words said twice."), "more": strs("Fillers of your own."), "longest": num("Seconds: pauses up to this stay."), "keep": num("Seconds kept on each side."), "action": en(&["preview", "delete", "lift", "mark"], "preview (default) lists only."), "spans": objs("Parts in order: {id, words:[first,last]} or {id, from, to} in source seconds."), "path": st("Text file with the script; import: subtitle file or corrected document; export: .txt, .csv or .srt."), "corrected": boolean("import: the file is the transcript that is there, corrected."), "overwrite": boolean("export: replace an existing file."), "items": objs("import: {text, start, end} in source seconds."), "language": st("import: language, e.g. zh-Hans (default: by the text)."), "name": st("Name of the new timeline, or of a speaker."), "script": st("align_script: the screenplay file."), "format": en(&pn_interchange::screenplay::Kind::NAMES, "align_script: of the script (default: by its name and what is in it)."), "alternates": int("align_script: takes of a line kept beside it (default 8)."), "speaker": int("Speaker number."), "color": st("Label colour of a speaker."), "into": int("Speaker that this one becomes part of."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run: transcript }.into(),
    ]
}
fn transcript(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "languages" => read::languages(),
        "get" => read::get(app, a),
        "search" => read::search(app, a),
        "set" => read::set(app, a),
        "import" if write::is_corrected(a) => write::corrected(app, a),
        "import" => read::import(app, a),
        "export" => write::export(app, a),
        "speaker" => read::speaker(app, a),
        "remove" => read::remove(app, a),
        "allow" => listen::allow(app, c),
        _ => cut::run(app, c, a),
    }
}

// ------------------------------------------------------------------ shared
/// A media item and its transcript: of `stream`, else the first there is. One of another recording (the file was replaced) is told of, not read.
fn transcript_of(p: &Project, id: Id, a: &Args) -> Result<(Arc<MediaItem>, usize)> {
    let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
    let hit = |of: bool| m.transcripts.iter().position(|t| a.u32("stream").is_none_or(|s| t.stream == s) && (!of || t.is_of(&m.info)));
    let i = hit(true);
    ensure!(i.is_some() || hit(false).is_none(), "the transcript of '{}' is of another recording than the one that lies there now; transcribe(op=create, ids=[\"media:{id}\"]) listens to this one", m.name);
    let of = a.u32("stream").filter(|_| !m.transcripts.is_empty()).map_or(String::new(), |s| format!(" of stream {s} (there is one of stream {})", m.transcripts.iter().map(|t| t.stream.to_string()).collect::<Vec<_>>().join(", ")));
    Ok((
        m.clone(),
        i.with_context(|| format!("'{}' has no transcript{of}; make one with transcribe(op=create, ids=[\"media:{id}\"])", m.name))?,
    ))
}
/// `words`: [a, b] or [[a, b], c, …] as ranges without overlaps, in the order given.
fn word_ranges(a: &Args, k: &str, n: usize) -> Result<Vec<std::ops::Range<usize>>> {
    let one = |v: &Value| -> Result<std::ops::Range<usize>> {
        let num = |v: &Value| v.as_u64().map(|x| x as usize).with_context(|| format!("{k}: {v} is not the number of a word"));
        let (x, y) = match v {
            Value::Array(l) if l.len() == 2 => (num(&l[0])?, num(&l[1])?),
            v => (num(v)?, num(v)?),
        };
        ensure!(x <= y, "{k}: {x} comes after {y}");
        ensure!(y < n, "{k}: there is no word {y}; they are numbered 0 to {}", n.saturating_sub(1));
        Ok(x..y + 1)
    };
    let l = a.list(k);
    let flat = l.len() == 2 && l.iter().all(Value::is_u64);
    if flat { Ok(vec![one(&Value::Array(l))?]) } else { l.iter().map(one).collect() }
}
fn secs(t: Time) -> Value {
    json!((t.secs() * 1000.0).round() / 1000.0)
}
/// The words that a timeline is heard to say, in the numbering of every operation; an error that says how to get some when there are none.
fn spoken(app: &App, seq: &Sequence) -> Result<Vec<Said>> {
    let p = app.project();
    let w = timeline::said(&p, seq, true);
    ensure!(
        !w.is_empty(),
        "nobody says anything in '{}': its audible clips have no transcript; make them with transcribe(op=create, clips=\"audio\")",
        seq.name
    );
    Ok(w)
}
