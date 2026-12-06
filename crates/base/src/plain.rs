//! Text that others wrote, as a person reads it before they say yes to it: nothing in it turns the line round, hides, or is not seen.

/// A letter that is not seen, or changes how others are read (Unicode 16: general categories Cc and Cf, Default_Ignorable_Code_Point, fillers that are drawn as nothing).
pub fn hidden(c: char) -> bool {
    match c {
        '\n' | '\t' => false,
        c if c.is_control() => true,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' => true,
        '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{13430}'..='\u{1343f}' | '\u{16fe4}' | '\u{1d159}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}' => true,
        _ => false,
    }
}
/// The mark of a text: SHA-256, all of it. No other text can be made to have it, which a shorter one would let anybody do: whoever says yes to something says it to what has
/// this mark.
pub fn mark(text: &[u8]) -> String {
    crate::sys::tls::sha256(text).iter().map(|b| format!("{b:02x}")).collect()
}
/// With what hides written out.
pub fn shown(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if hidden(c) { o.push_str(&format!("[U+{:04X}]", c as u32)) } else { o.push(c) }
    }
    o
}
/// In one line, with what hides written out, line breaks and tabs too: a text that somebody else wrote, as a person is asked about it.
pub fn line(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if hidden(c) || c.is_control() { o.push_str(&format!("[U+{:04X}]", c as u32)) } else { o.push(c) }
    }
    o
}
/// A name of up to `most` letters in one line, without what hides.
pub fn name(s: &str, most: usize) -> String {
    let s: String = s.chars().filter(|c| !hidden(*c)).map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().take(most).collect::<String>().trim_end().into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_hides_is_written_out() {
        assert_eq!(shown("a\u{202e}b\n\tc\u{200b}"), "a[U+202E]b\n\tc[U+200B]");
        assert_eq!(shown("调色 🎬 é"), "调色 🎬 é");
        assert_eq!(line("a'\u{202e}b\n\tc\u{2066}"), "a'[U+202E]b[U+000A][U+0009]c[U+2066]");
        assert_eq!(name(" Pad\u{202e}gnihton\u{2066}\u{7}\n  of  mine ", 40), "Padgnihton of mine");
        assert_eq!(name("abcdef", 3), "abc");
        assert_eq!(name("\u{200b}\u{2800}", 9), "");
        assert_eq!(name("Pad\u{fe0f}\u{1d173}", 9), "Pad");
        assert_eq!(mark(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "the example of FIPS 180-4");
    }
}
