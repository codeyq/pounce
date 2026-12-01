//! The volumes of this Mac, and asking the system to let one go. Tests put their own in place: no test ejects a disk of the person.
use crate::files::{self, Volume};
use pn_base::*;

pub trait Disks: Send + Sync {
    fn volumes(&self) -> Vec<Volume>;
    /// Asks once and gracefully: (gone, what the system says).
    fn unmount(&self, v: &Volume) -> Result<(bool, String)>;
}
pub struct System;
impl Disks for System {
    fn volumes(&self) -> Vec<Volume> {
        files::volumes()
    }
    fn unmount(&self, v: &Volume) -> Result<(bool, String)> {
        unmount(v, &diskutil)
    }
}
/// One volume; never by force, and not the other volumes of its disk. `run`: arguments of diskutil -> (success, what it says).
pub fn unmount(v: &Volume, run: &dyn Fn(&[&str]) -> Result<(bool, String)>) -> Result<(bool, String)> {
    run(&["unmount", &v.path])
}
fn diskutil(args: &[&str]) -> Result<(bool, String)> {
    let r = std::process::Command::new("/usr/sbin/diskutil").args(args).output().context("diskutil")?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    Ok((r.status.success(), if r.stderr.is_empty() { text(&r.stdout) } else { text(&r.stderr) }))
}
