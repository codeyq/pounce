//! A reader that has gone (`pounce tools | head`) ends no command: nothing more is shown, the work is done, and nothing panics.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pipe");
    std::fs::create_dir_all(d.join("home")).unwrap();
    d
}
fn pounce(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pounce"));
    c.args(args).env("POUNCE_HOME", dir().join("home")).env("POUNCE_AUDIO", "null").stdin(Stdio::null());
    c
}
/// The pipe has no reader before the program starts: every line it prints meets that.
fn unread(c: &mut Command) -> Output {
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    c.stdout(w).stderr(Stdio::piped()).spawn().unwrap().wait_with_output().unwrap()
}
fn quiet(what: &str, o: &Output) {
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && !said.contains("panicked") && !said.to_lowercase().contains("broken pipe"), "{what}: {:?}\n{said}", o.status);
}
#[test]
fn no_printing_command_minds() {
    let wav = dir().join("a.wav");
    let data = [0u8; 9600];
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    std::fs::write(&wav, b).unwrap();
    let (wav, png) = (wav.display().to_string(), dir().join("a.png").display().to_string());
    let _ = std::fs::remove_file(&png);
    for args in [&["tools"][..], &["tools", "trim"], &["help"], &["probe", &wav], &["call", "app_info"], &["shot", &png, "--page", "media", "--size", "800x600"]] {
        quiet(&args.join(" "), &unread(&mut pounce(args)));
        // with a reader the same command says something
        if args[0] != "shot" {
            let o = pounce(args).output().unwrap();
            assert!(o.status.success() && !o.stdout.is_empty(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        }
    }
    assert!(Path::new(&png).exists(), "the picture is made all the same");
}
/// Answers to nobody are no reason to stop: every line is done and the project is saved. The report beside them may have no reader either.
#[test]
fn a_session_is_done_to_its_end() {
    let (p, ops) = (dir().join("a.pounce"), dir().join("ops"));
    for both in [false, true] {
        let _ = std::fs::remove_file(&p);
        std::fs::write(&ops, "{\"tool\":\"timeline\",\"args\":{\"op\":\"create\",\"name\":\"First\"}}\n{\"tool\":\"timeline\",\"args\":{\"op\":\"create\",\"name\":\"Last\"}}\n").unwrap();
        let mut c = pounce(&["run", "-p", p.to_str().unwrap(), "--new"]);
        c.stdin(std::fs::File::open(&ops).unwrap());
        let o = if both {
            let (r, w) = std::io::pipe().unwrap();
            drop(r);
            let status = c.stdout(w.try_clone().unwrap()).stderr(w).status().unwrap();
            Output { status, stdout: vec![], stderr: vec![] }
        } else {
            unread(&mut c)
        };
        quiet("run", &o);
        let saved = std::fs::read_to_string(&p).expect("saved");
        assert!(saved.contains("First") && saved.contains("Last"), "{saved}");
    }
    // a line that fails is still a failure
    std::fs::write(&ops, "{\"tool\":\"no_such_tool\",\"args\":{}}\nnot json\n").unwrap();
    let o = unread(pounce(&["run"]).stdin(std::fs::File::open(&ops).unwrap()));
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.code() == Some(1) && said.contains("2 operation(s) failed") && !said.contains("panicked"), "{:?}\n{said}", o.status);
}
