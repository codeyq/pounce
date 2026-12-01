//! A test that cannot run here says so: it did not pass.
use std::io::Write;
use std::path::Path;

/// What a test needs is missing here (ffmpeg, the footage of media/kit): the line goes past the capture of the tests, so that it is seen also when nothing
/// fails, and into the file `POUNCE_SKIPS` where that is set. With `POUNCE_NO_SKIP` it is a failure.
pub fn missing(what: &str) {
    told(what, std::env::var_os("POUNCE_NO_SKIP").is_some(), std::env::var_os("POUNCE_SKIPS").as_deref().map(Path::new), &mut std::io::stderr())
}
fn told(what: &str, fails: bool, file: Option<&Path>, out: &mut dyn Write) {
    let t = std::thread::current();
    let line = format!("SKIPPED {}: {what} is missing\n", t.name().unwrap_or("a test"));
    assert!(!fails, "{line}");
    let _ = out.write_all(line.as_bytes());
    if let Some(f) = file {
        let _ = std::fs::OpenOptions::new().append(true).create(true).open(f).and_then(|mut f| f.write_all(line.as_bytes()));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_skip_is_told() {
        let f = std::env::temp_dir().join(format!("pn-skips-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut out = vec![];
        told("ffmpeg", false, Some(&f), &mut out);
        told("media/kit", false, Some(&f), &mut out);
        let said = String::from_utf8(out).unwrap();
        assert!(said.lines().count() == 2 && said.contains("a_skip_is_told: ffmpeg is missing") && std::fs::read_to_string(&f).unwrap() == said, "{said}");
        assert!(std::panic::catch_unwind(|| told("ffmpeg", true, None, &mut vec![])).is_err());
        let _ = std::fs::remove_file(f);
    }
}
