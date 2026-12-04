//! Documents that are more than one file: `.otioz` (zip), `.otiod` and `.fcpxmld` (folders).

use crate::Format;
use pn_base::*;
use std::path::{Path, PathBuf};

/// Where the document is in an OpenTimelineIO bundle.
const CONTENT: &str = "content.otio";
const VERSION: (&str, &[u8]) = ("version.txt", b"1.0.0");
/// Largest document read; a text format of this size is damaged or hostile.
const MAX_FILE: u64 = 1 << 30;

/// Files of a bundle without media: they stay where they are.
fn files(content: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    vec![(VERSION.0.into(), VERSION.1.to_vec()), (CONTENT.into(), content)]
}
pub(crate) fn write(name: &str, format: Format, content: Vec<u8>) -> Result<Vec<(String, Vec<u8>)>> {
    let files = files(content);
    if format == Format::Otioz {
        return Ok(vec![(format!("{name}.otioz"), zip::write(&files)?)]);
    }
    Ok(files.into_iter().map(|(f, b)| (format!("{name}.otiod/{f}"), b)).collect())
}
/// The document in an `.otioz`.
pub(crate) fn content(bytes: &[u8]) -> Result<Vec<u8>> {
    zip::read(bytes, CONTENT, MAX_FILE as usize)
}

/// A document from disk, as `import` takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceFile {
    pub bytes: Vec<u8>,
    /// Extension, which decides between formats that look alike.
    pub kind: String,
    /// Folder that relative media paths count from.
    pub base_dir: PathBuf,
}
impl SourceFile {
    /// Reads a file, or the document inside a bundle that is a folder.
    pub fn open(path: &Path) -> Result<SourceFile> {
        let mut file = path.to_path_buf();
        if path.is_dir() {
            file = ["Info.fcpxml", CONTENT]
                .iter()
                .map(|n| path.join(n))
                .find(|f| f.is_file())
                .with_context(|| format!("{} is a folder without Info.fcpxml or {CONTENT}", path.display()))?;
        }
        let size = std::fs::metadata(&file).with_context(|| format!("cannot read {}", file.display()))?.len();
        ensure!(size <= MAX_FILE, "{} has {size} bytes; documents of up to {MAX_FILE} bytes are read", file.display());
        let bytes = pn_base::bounded::read(&file, MAX_FILE as u64).with_context(|| format!("cannot read {}", file.display()))?;
        Ok(SourceFile {
            bytes,
            kind: file_ext(&file.to_string_lossy()),
            base_dir: file.parent().map(Path::to_path_buf).unwrap_or_default(),
        })
    }
}
