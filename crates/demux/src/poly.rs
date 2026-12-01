//! What field recorders say about the channels of a polyphonic WAV: names from iXML, else from the description of the broadcast chunk.
use crate::meta::put;
use crate::vendor::{xml_tags, xml_text};
use std::collections::BTreeMap;

/// More channels no recorder has.
const MOST: u32 = 128;
/// "channel.1" = "Boom", ...; what a channel is for in "channel.1.function".
pub fn names(ixml: &str, description: &str, channels: u32, meta: &mut BTreeMap<String, String>) {
    let most = channels.min(MOST);
    let mut any = false;
    for (name, _, at) in xml_tags(ixml).take(1 << 14) {
        if name != "TRACK" {
            continue;
        }
        let Some(end) = ixml.get(at..).and_then(|r| r.find("</TRACK>")) else { continue };
        let one = &ixml[at..at + end];
        let x = |k: &str| xml_text(one, k).unwrap_or("");
        // which channel of the file it is; the index counts what the recorder has armed
        let n = x("INTERLEAVE_INDEX").parse().or_else(|_| x("CHANNEL_INDEX").parse::<u32>()).unwrap_or(0);
        if !(1..=most).contains(&n) {
            continue;
        }
        put(meta, &format!("channel.{n}"), unescape(x("NAME")));
        put(meta, &format!("channel.{n}.function"), unescape(x("FUNCTION")));
        any |= !x("NAME").is_empty();
    }
    if any {
        return;
    }
    // Sound Devices and others: "sTRK1=Boom", "zTRK2=Lav", a line each
    for l in description.lines() {
        let Some((k, v)) = l.trim().split_once('=') else { continue };
        let Some(n) = k.find("TRK").and_then(|i| k[i + 3..].parse::<u32>().ok()) else { continue };
        if (1..=most).contains(&n) {
            put(meta, &format!("channel.{n}"), v.trim().to_string());
        }
    }
}
/// Scene, take, reel and note of the description ("sSCENE=12A", "zTAKE=4", a line each), where iXML says nothing of them.
pub fn said(description: &str, meta: &mut BTreeMap<String, String>) {
    let whole = |m: &BTreeMap<String, String>| m.get("comment").is_some_and(|x| x.trim() == description.trim());
    let mut list = false;
    for (k, v) in description.lines().filter_map(|l| l.trim().split_once('=')) {
        // the first letter is the kind of recorder
        let to = match k.get(1..).map(str::to_ascii_uppercase).as_deref() {
            Some("SCENE") => "scene",
            Some("TAKE") => "take",
            Some("TAPE") => "reel",
            Some("NOTE") => "comment",
            _ => continue,
        };
        // (a list is no comment)
        if !std::mem::replace(&mut list, true) && whole(meta) {
            meta.remove("comment");
        }
        if !meta.contains_key(to) {
            put(meta, to, v.trim().to_string());
        }
    }
}
pub fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&amp;", "&")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channels_have_the_names_of_their_tracks() {
        let x = "<BWFXML><SCENE>12A</SCENE><TRACK_LIST><TRACK_COUNT>3</TRACK_COUNT>\
            <TRACK><CHANNEL_INDEX>4</CHANNEL_INDEX><INTERLEAVE_INDEX>1</INTERLEAVE_INDEX><NAME>Boom</NAME><FUNCTION>M-MID_SIDE</FUNCTION></TRACK>\
            <TRACK><CHANNEL_INDEX>5</CHANNEL_INDEX><INTERLEAVE_INDEX>2</INTERLEAVE_INDEX><NAME>Lav &amp; 领夹</NAME></TRACK>\
            <TRACK><CHANNEL_INDEX>9</CHANNEL_INDEX><INTERLEAVE_INDEX>99</INTERLEAVE_INDEX><NAME>not here</NAME></TRACK></TRACK_LIST></BWFXML>";
        let mut m = BTreeMap::new();
        names(x, "sTRK1=other", 3, &mut m);
        assert_eq!((m["channel.1"].as_str(), m["channel.2"].as_str(), m["channel.1.function"].as_str(), m.len()), ("Boom", "Lav & 领夹", "M-MID_SIDE", 3));
        let mut m = BTreeMap::new();
        names("", "sSPEED=024.000-ND\r\nsTRK1=MixL\r\nsTRK2=MixR\r\nzTRK9=x", 2, &mut m);
        assert_eq!((m["channel.1"].as_str(), m["channel.2"].as_str(), m.len()), ("MixL", "MixR", 2));
        for bad in ["<TRACK>", "<TRACK><NAME>", "<TRACK><INTERLEAVE_INDEX>-1</INTERLEAVE_INDEX></TRACK>", "<TRACK></TRACK><TRACK"] {
            names(bad, "TRK=1\nTRK99999999999=x", 2, &mut m);
        }
    }
}
