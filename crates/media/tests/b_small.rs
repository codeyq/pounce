//! Every program that a test starts ends by itself (a suite stood still for seven hours on 12-03 because one did not): no ffmpeg of these tests is without a limit.
#[test]
fn no_ffmpeg_runs_without_an_end() {
    fn look(d: &std::path::Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                look(&p, bad)
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("b_small.rs") {
                let t = std::fs::read_to_string(&p).unwrap();
                let starts = t.match_indices("Command::new(\"ffmpeg\")").filter(|(i, m)| !t[i + m.len()..].starts_with(".args([\"-timelimit\""));
                bad.extend(starts.map(|(i, _)| format!("{}:{}", p.display(), t[..i].lines().count())))
            }
        }
    }
    let mut bad = vec![];
    look(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"), &mut bad);
    assert!(bad.is_empty(), "{bad:#?}");
    let common = include_str!("common/mod.rs");
    assert!(common.contains("\"-timelimit\", \"600\"]);"), "what `run` starts has one too");
}
