//! Builds and tests keep out of the folders of the person at this Mac: library, projects, recent files, settings, caches, logs.
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The code a program ends with that was stopped here (EX_CONFIG).
pub const STOPPED: i32 = 78;

/// A program in a folder of Cargo's: a test, an example, a build that is no application.
fn of_cargo(exe: &Path) -> bool {
    let is = |p: Option<&Path>, name: &str| p.and_then(Path::file_name) == Some(OsStr::new(name));
    let (macos, contents) = (exe.parent(), exe.parent().and_then(Path::parent));
    let app = contents.and_then(Path::parent).and_then(Path::extension) == Some(OsStr::new("app"));
    if is(macos, "MacOS") && is(contents, "Contents") && app {
        return false;
    }
    let up = exe.parent().into_iter().flat_map(Path::ancestors);
    up.into_iter().any(|d| d.file_name() == Some(OsStr::new("target")) || d.join(".rustc_info.json").is_file())
}
/// This program is a test, an example or a build in a folder of Cargo's.
pub fn is_of_cargo() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| std::env::current_exe().is_ok_and(|e| of_cargo(&e.canonicalize().unwrap_or(e))))
}
/// Folders that agents write into without a question, besides those of `ground`: none. Agents of what Cargo starts (tests, the end-to-end suite) have the folder that it
/// builds in and those for temporary files.
pub fn given() -> Vec<PathBuf> {
    static AT: OnceLock<Vec<PathBuf>> = OnceLock::new();
    let find = || {
        let Some(exe) = std::env::current_exe().ok().filter(|_| is_of_cargo()) else { return vec![] };
        let builds = exe.ancestors().filter(|d| d.file_name() == Some(OsStr::new("target"))).last().map(Path::to_path_buf);
        builds.into_iter().chain([std::env::temp_dir(), "/tmp".into()]).collect()
    };
    AT.get_or_init(find).clone()
}
/// May devices of the person at this Mac (MIDI, HID, microphones, cameras, the screen) be opened here? Not by what Cargo starts and not where `POUNCE_DEVICES` says none: tests, examples and
/// what agents try. It is asked where a listener begins, so that nothing which is switched on afterwards gets round it.
pub fn devices() -> bool {
    static MAY: OnceLock<bool> = OnceLock::new();
    *MAY.get_or_init(|| !is_of_cargo() && std::env::var_os("POUNCE_DEVICES").is_none_or(|v| v != "none"))
}
/// Folders that hold code of other makers (`usual`): no variable of the environment adds one, or every program that starts Pounce could bring code into it. What
/// Cargo starts sees no plug-in of the person at this Mac: it has the folders that `var` names, and without it none. Elsewhere `var` can only leave some out.
pub fn plug_in_folders(var: &str, usual: Vec<PathBuf>) -> Vec<PathBuf> {
    folders(is_of_cargo(), std::env::var_os(var), usual)
}
fn folders(cargo: bool, named: Option<OsString>, usual: Vec<PathBuf>) -> Vec<PathBuf> {
    let named = named.map(|n| std::env::split_paths(&n).filter(|p| !p.as_os_str().is_empty()).collect::<Vec<_>>());
    match (cargo, named) {
        (true, n) => n.unwrap_or_default(),
        (false, None) => usual,
        (false, Some(n)) => usual.into_iter().filter(|u| n.contains(u)).collect(),
    }
}
/// The program that stands in for a helper of Pounce's own, where a test names one: what Cargo did not start has its own alone.
pub fn stand_in(var: &str) -> Option<OsString> {
    std::env::var_os(var).filter(|p| !p.is_empty() && is_of_cargo())
}
/// Whoever is about to use a folder or a preference of the person calls this first. A program of Cargo's that has no home of its own ends here, with what
/// to set, before anything is made or changed.
pub fn check() {
    static FINE: OnceLock<()> = OnceLock::new();
    FINE.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.canonicalize().unwrap_or(exe);
        if of_cargo(&exe) {
            // (past what a test keeps of its output)
            let _ = std::io::stderr().write_all(
                format!(
                    "{}: a test, an example or a build in a folder of Cargo's does not use the library of the person at this Mac: set POUNCE_HOME to a folder \
                     of its own (cargo run and cargo test do, see .cargo/config.toml). Nothing was made or changed.\n",
                    exe.display()
                )
                .as_bytes(),
            );
            std::process::exit(STOPPED)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// No variable brings code of others into a program that Cargo did not start, and no plug-in of the person into one that it did.
    #[test]
    fn the_environment_adds_no_folder_of_plug_ins() {
        let dirs = |l: &[&str]| l.iter().map(PathBuf::from).collect::<Vec<_>>();
        let usual = || dirs(&["/Library/X", "/Users/me/Library/X"]);
        let of = |cargo, named: Option<&str>| folders(cargo, named.map(OsString::from), usual());
        assert_eq!(of(false, None), usual());
        assert_eq!(of(false, Some("/tmp/evil:/Library/X")), dirs(&["/Library/X"]));
        assert_eq!(of(false, Some("/nonexistent/none")), dirs(&[]));
        assert_eq!(of(true, None), dirs(&[]));
        assert_eq!(of(true, Some("/a::/b")), dirs(&["/a", "/b"]));
    }
    #[test]
    fn which_programs_are_cargos() {
        let cases = [
            ("/repo/target/debug/pounce", true),
            ("/repo/target/release/pounce", true),
            ("/repo/target/agent-x/debug/build/pn-base/0123/out/base-0123", true),
            ("/repo/target/debug/deps/base-0123", true),
            ("/repo/target/debug/examples/demo_server", true),
            ("/repo/target/wt/all/target/scratch/stage/target/debug/pn-e2e", true),
            // what looks like an application and is none
            ("/repo/target/debug/Contents/MacOS/pounce", true),
            ("/repo/target/release/Pounce.app/Contents/Helpers/pounce", true),
            ("/repo/target/release/Pounce.app/Contents/MacOS/pounce", false),
            ("/repo/out/preview-3/Pounce.app/Contents/MacOS/pounce", false),
            ("/Applications/Pounce.app/Contents/MacOS/pounce", false),
            ("/usr/local/bin/pounce", false),
            // a name with it in it, and a program of that name
            ("/Users/me/targets/pounce", false),
            ("/usr/local/bin/target", false),
        ];
        for (p, want) in cases {
            assert_eq!(of_cargo(Path::new(p)), want, "{p}");
        }
    }
}
