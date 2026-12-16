//! Files that somebody else names: in a call, in a project, in a document that a stranger made. Only what is a file is read (a pipe is never waited for, a device
//! never gives its end), and not more of it than there can be of what is asked for.
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result};
use std::path::Path;

/// Settings, presets, lists, subtitles, transcripts, templates: what is written down.
pub const DOCUMENT: u64 = 256 << 20;
/// A project, its backups, a timeline of another program.
pub const PROJECT: u64 = 1 << 30;
/// A picture or a table of colours that is read whole.
pub const PICTURE: u64 = 4 << 30;

fn no_file(m: &std::fs::Metadata) -> Option<Error> {
    if m.is_file() {
        return None;
    }
    Some(if m.is_dir() { Error::from_raw_os_error(libc::EISDIR) } else { Error::new(ErrorKind::InvalidInput, "it is a pipe, a device or a socket, not a file") })
}
/// A file to read from, and how long it is. Nothing is waited for: what is no file is said.
pub fn open(p: &Path) -> Result<(File, u64)> {
    use std::os::unix::fs::OpenOptionsExt;
    // (looked at before it is opened: some devices do something when they are opened; and after it, because it can be another one by then)
    if let Some(e) = no_file(&std::fs::metadata(p)?) {
        return Err(e);
    }
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(p)?;
    let m = f.metadata()?;
    match no_file(&m) {
        Some(e) => Err(e),
        None => Ok((f, m.len())),
    }
}
/// The whole of a file that is reached through no link at all, not in a folder on the way either (macOS 11, `O_NOFOLLOW_ANY` of <sys/fcntl.h>): of a folder where
/// anybody writes. Nothing of it is read when it has more than `most` bytes.
pub fn read_through_no_link(p: &Path, most: u64) -> Result<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;
    const NOFOLLOW_ANY: i32 = 0x2000_0000;
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | NOFOLLOW_ANY).open(p)?;
    let m = f.metadata()?;
    if let Some(e) = no_file(&m) {
        return Err(e);
    }
    if m.len() > most {
        return Err(too_large(most));
    }
    let mut v = Vec::with_capacity(m.len() as usize);
    f.take(most.saturating_add(1)).read_to_end(&mut v)?;
    if v.len() as u64 > most { Err(too_large(most)) } else { Ok(v) }
}
fn too_large(most: u64) -> Error {
    let (n, unit) = if most >= 1 << 30 { (most >> 30, "GB") } else if most >= 1 << 20 { (most >> 20, "MB") } else { (most >> 10, "KB") };
    Error::new(ErrorKind::FileTooLarge, format!("it is larger than {n} {unit}"))
}
/// The whole of a file that has at most so many bytes; nothing of it is read when it has more.
pub fn read(p: &Path, most: u64) -> Result<Vec<u8>> {
    let (f, n) = open(p)?;
    if n > most {
        return Err(too_large(most));
    }
    let mut v = Vec::with_capacity(n as usize);
    // (it may grow meanwhile)
    f.take(most.saturating_add(1)).read_to_end(&mut v)?;
    if v.len() as u64 > most { Err(too_large(most)) } else { Ok(v) }
}
/// The same of a text (UTF-8).
pub fn text(p: &Path, most: u64) -> Result<String> {
    String::from_utf8(read(p, most)?).map_err(|_| Error::new(ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}
/// The same in pages of its own, which go when it is let go (`sys::Pages`): a text that is large and needed for a moment.
pub fn text_for_now(p: &Path, most: u64) -> Result<crate::sys::PageText> {
    let (mut f, n) = open(p)?;
    if n > most {
        return Err(too_large(most));
    }
    let v = crate::sys::Pages::read(&mut f, n as usize, most as usize)?;
    if v.len() as u64 > most {
        return Err(too_large(most));
    }
    crate::sys::PageText::of(v).ok_or_else(|| Error::new(ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}
/// How a file begins: as many bytes, or the whole of it.
pub fn head(p: &Path, n: usize) -> Result<Vec<u8>> {
    let mut v = vec![];
    open(p)?.0.take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    /// A text in pages of its own is the text of the file: none, less than a page, exactly some pages, more; what is no text and what is too large is said
    /// as by `text`; and what grew while it was read is read whole.
    #[test]
    fn a_text_for_now_is_the_text_of_the_file() {
        let d = std::env::temp_dir().join(format!("pn-bounded-now-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("t");
        for n in [0, 1, 16_383, 16_384, 16_385, 65_536, 1_000_003] {
            let t: String = (0..n).map(|i| if i % 7 == 0 { 'a' } else { (b'b' + (i % 23) as u8) as char }).collect();
            std::fs::write(&f, &t).unwrap();
            assert!(*text_for_now(&f, 1 << 20).unwrap() == *t, "{n}");
            // (told that there is less)
            assert!(*crate::sys::Pages::read(&mut t.as_bytes(), n / 3, 1 << 20).unwrap() == *t.as_bytes(), "{n}");
        }
        let said = |e: Error| (e.kind(), e.to_string());
        assert_eq!(text_for_now(&f, 1000).err().map(said), text(&f, 1000).err().map(said));
        assert_eq!(crate::sys::Pages::read(&mut &[7u8; 100_000][..], 10, 1000).unwrap().len(), 1001, "one more than there may be, and no more");
        std::fs::write(&f, [b'a', 0xff]).unwrap();
        assert_eq!(text_for_now(&f, 1000).err().map(said), text(&f, 1000).err().map(said));
        assert_eq!(text_for_now(&d, 1000).err().map(said), text(&d, 1000).err().map(said));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn what_is_no_file_is_said_at_once() {
        let d = std::env::temp_dir().join(format!("pn-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = |n: &str| d.join(n);
        std::fs::write(f("a"), b"0123456789").unwrap();
        let _ = std::fs::remove_file(f("pipe"));
        assert!(std::process::Command::new("mkfifo").arg(f("pipe")).status().unwrap().success());
        std::os::unix::fs::symlink(f("pipe"), f("to-pipe")).ok();
        std::os::unix::fs::symlink(f("a"), f("to-a")).ok();
        let at = Instant::now();
        for p in [f("pipe"), f("to-pipe"), "/dev/zero".into(), "/dev/null".into(), "/dev/random".into()] {
            for e in [open(&p).err(), read(&p, 100).err(), text(&p, 100).err(), head(&p, 1).err()] {
                let e = e.unwrap_or_else(|| panic!("{}", p.display()));
                assert!(e.kind() == ErrorKind::InvalidInput && e.to_string().contains("not a file"), "{e}");
            }
        }
        assert!(at.elapsed() < Duration::from_secs(5));
        assert_eq!(read(&d, 100).unwrap_err().raw_os_error(), Some(libc::EISDIR));
        assert_eq!(read(&f("none"), 100).unwrap_err().kind(), ErrorKind::NotFound);
        for n in ["a", "to-a"] {
            assert_eq!((read(&f(n), 10).unwrap(), text(&f(n), 11).unwrap().as_str(), head(&f(n), 3).unwrap(), open(&f(n)).unwrap().1), (b"0123456789".to_vec(), "0123456789", b"012".to_vec(), 10));
        }
        let e = read(&f("a"), 9).unwrap_err();
        assert!(e.kind() == ErrorKind::FileTooLarge, "{e}");
        assert_eq!(head(&f("a"), 99).unwrap().len(), 10);
        // one of 1 TB that takes no room is not read at all
        std::fs::File::create(f("large")).unwrap().set_len(1 << 40).unwrap();
        let e = read(&f("large"), DOCUMENT).unwrap_err();
        assert!(e.to_string().contains("larger than 256 MB"), "{e}");
        assert!(read(&f("large"), PICTURE).unwrap_err().to_string().contains("4 GB"));
        assert_eq!(head(&f("large"), 5).unwrap(), [0; 5]);
        std::fs::write(f("latin"), [0xe9, 0x20]).unwrap();
        assert_eq!(text(&f("latin"), 100).unwrap_err().kind(), ErrorKind::InvalidData);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Of a folder where anybody writes: a link is followed nowhere on the way, not as the file, not as a folder of it.
    #[test]
    fn through_no_link() {
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("pn-bounded-links-{}", std::process::id()));
        std::fs::create_dir_all(d.join("in")).unwrap();
        std::fs::write(d.join("in/a"), b"mine").unwrap();
        std::os::unix::fs::symlink(d.join("in/a"), d.join("to-a")).unwrap();
        std::os::unix::fs::symlink(d.join("in"), d.join("to-in")).unwrap();
        assert_eq!(read_through_no_link(&d.join("in/a"), 10).unwrap(), b"mine");
        for p in [d.join("to-a"), d.join("to-in/a")] {
            assert!(read_through_no_link(&p, 10).is_err(), "{}", p.display());
            assert_eq!(read(&p, 10).unwrap(), b"mine", "(read follows them)");
        }
        assert_eq!(read_through_no_link(&d.join("in/a"), 3).unwrap_err().kind(), ErrorKind::FileTooLarge);
        for f in ["to-a", "to-in", "in/a"] {
            std::fs::remove_file(d.join(f)).unwrap();
        }
        std::fs::remove_dir(d.join("in")).unwrap();
        std::fs::remove_dir(&d).unwrap();
    }
}
