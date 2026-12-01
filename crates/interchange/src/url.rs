//! File URLs ↔ paths.
use pn_base::*;
use std::path::Path;

/// file:///…, every byte outside the unreserved set percent-encoded.
pub(crate) fn from_path(path: &str) -> String {
    format!("file://{}", encode(path))
}
/// file://localhost/…, as Final Cut Pro 7 XML has it.
pub(crate) fn from_path_localhost(path: &str) -> String {
    format!("file://localhost{}", encode(path))
}
fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 1);
    if !path.starts_with('/') {
        out.push('/');
    }
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}
/// Path of a file URL, an absolute path, or a path relative to `base`. Windows paths come back as they are (only their file name can match).
/// None for other schemes and for relative paths without a base.
pub(crate) fn to_path(url: &str, base: Option<&Path>) -> Option<String> {
    let url = url.trim();
    if let Some(rest) = strip_scheme(url, "file:") {
        let rest = match rest.strip_prefix("//") {
            Some(r) if r.starts_with('/') => r.to_string(),
            Some(r) => match r.split_once('/') {
                Some((host, path)) if host.eq_ignore_ascii_case("localhost") => format!("/{path}"),
                // a network share; only its file name can match
                Some(_) => format!("//{r}"),
                None => return None,
            },
            None => rest.to_string(),
        };
        let path = decode(&rest);
        let drive = path.strip_prefix('/').filter(|p| is_drive(p));
        return Some(drive.map_or_else(|| normal(&path), str::to_string));
    }
    if url.is_empty() || url.contains("://") {
        return None;
    }
    if is_drive(url) || url.starts_with("\\\\") {
        return Some(url.replace('\\', "/"));
    }
    if url.starts_with('/') {
        return Some(normal(url));
    }
    // a relative reference is percent-encoded only when the plain spelling does not exist
    let base = base?;
    let plain = base.join(url);
    let joined = if plain.exists() { plain } else { base.join(decode(url)) };
    Some(normal(&joined.to_string_lossy()))
}
fn strip_scheme<'a>(s: &'a str, scheme: &str) -> Option<&'a str> {
    s.get(..scheme.len()).filter(|p| p.eq_ignore_ascii_case(scheme)).map(|_| &s[scheme.len()..])
}
fn is_drive(p: &str) -> bool {
    matches!(p.as_bytes(), [c, b':', b'/' | b'\\', ..] if c.is_ascii_alphabetic())
}
fn normal(p: &str) -> String {
    if p.starts_with("//") { p.into() } else { abs_path(p).to_string_lossy().into_owned() }
}
pub(crate) fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        let hex = |j: usize| b.get(j).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        for p in ["/Users/x/A B/é 中&%#?.mov", "/a.mov", "/a+b;c=d/e:f.mxf"] {
            assert_eq!(to_path(&from_path(p), None).as_deref(), Some(p));
            assert_eq!(to_path(&from_path_localhost(p), None).as_deref(), Some(p));
        }
        assert_eq!(from_path("/a b/é.mov"), "file:///a%20b/%C3%A9.mov");
    }
    #[test]
    fn spellings() {
        let base = Some(Path::new("/proj"));
        for (u, want) in [
            ("file://localhost/Volumes/M%201/a.mov", Some("/Volumes/M 1/a.mov")),
            ("FILE:///a/../b.mov", Some("/b.mov")),
            ("file:/a.mov", Some("/a.mov")),
            ("file:///C%3A/clips/a.mov", Some("C:/clips/a.mov")),
            ("file://server/share/a.mov", Some("//server/share/a.mov")),
            ("D:\\clips\\a.mov", Some("D:/clips/a.mov")),
            ("media/a%20b.mov", Some("/proj/media/a b.mov")),
            ("./a.mov", Some("/proj/a.mov")),
            ("https://x/a.mov", None),
            ("file://localhost", None),
            ("", None),
            ("/100%.mov", Some("/100%.mov")),
        ] {
            assert_eq!(to_path(u, base).as_deref(), want, "{u}");
        }
        assert_eq!(to_path("a.mov", None), None);
        assert_eq!(decode("%zz%4"), "%zz%4");
    }
}
