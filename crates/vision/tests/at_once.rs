//! People are cut out on several threads at once, the first time in a process: Vision must not fall (`apple::first_alone`).
use pn_vision::apple::{Level, PersonSegmenter};
use pn_vision::frames::Picture;
use std::sync::{Arc, Barrier};

const CHILD: &str = "PN_AT_ONCE";
#[test]
fn people_are_first_cut_out_on_many_threads() {
    if std::env::var_os(CHILD).is_some() {
        let start = Arc::new(Barrier::new(4));
        let one = |_| {
            let start = start.clone();
            std::thread::spawn(move || {
                let p = Picture::from_rgb(320, 240, &[90; 320 * 240 * 3]);
                start.wait();
                PersonSegmenter::new(Level::Balanced).next(&p).map(|_| ()).unwrap()
            })
        };
        let all: Vec<_> = (0..4).map(one).collect();
        return all.into_iter().for_each(|t| t.join().unwrap());
    }
    // (it fell in one process of eight)
    for n in 0..24 {
        let o = std::process::Command::new(std::env::current_exe().unwrap()).env(CHILD, "1").output().unwrap();
        assert!(o.status.success(), "process {n}: {} {}", o.status, String::from_utf8_lossy(&o.stderr))
    }
}
