//! Two applications in one process, each with a copy of one project (two windows, an agent's session beside the person's): what one of them did is
//! not answered to the other.
mod cutting;
mod photos;
use photos::*;
use pn_commands::Ctx;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// A copy of the album that 0.4.1 saved (judge 39), with its uuid and its ids, in a folder of its own.
fn copy_of_the_album(name: &str) -> Desk {
    let d = desk(name);
    for n in ["a.jpg", "b.jpg", "c.jpg"] {
        let px = vec![[0.706, 0.706, 0.706, 1.0]; 600 * 400];
        std::fs::write(d.dir.join(n), pn_media::encode_image(&Image { w: 600, h: 400, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap()).unwrap();
    }
    let f = d.dir.join("album.pounce");
    std::fs::write(&f, include_str!("judge39_album_041.json").replace("\"@/", &format!("\"{}/", d.dir.display()))).unwrap();
    d.f.call("project", json!({"op": "open", "path": f}));
    d
}
/// A moment that another thread waits for: at most two minutes, then it goes on (and the test says what it saw).
#[derive(Default)]
struct Moment(Mutex<bool>, Condvar);
impl Moment {
    fn now(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all()
    }
    fn wait(&self) {
        drop(self.1.wait_timeout_while(self.0.lock().unwrap(), Duration::from_secs(120), |came| !*came).unwrap())
    }
}
/// `photo op=export` of the three photos into `out`, waited for: once its job is written (its writer has answered), `then` is called, before the call
/// takes that answer. The answer, and the files that it names.
fn export(d: &Desk, out: &str, then: &(dyn Fn() + Sync)) -> (Value, Vec<String>) {
    let ex = d.f.app.engine.exporter.clone();
    let once = std::sync::Once::new();
    let progress = |_: f64, _: &str| {
        let jobs = ex.list();
        if !jobs.is_empty() && jobs.iter().all(|j| !j.live()) {
            once.call_once(then)
        }
    };
    let ctx = Ctx { progress: &progress, cancelled: &|| false, actor: "cli" };
    let a = json!({"op": "export", "ids": ["clip:6", "clip:7", "clip:8"], "folder": d.dir.join(out), "format": "png", "space": "srgb", "metadata": "none"});
    let o = pn_gpu::autorelease(|| d.f.app.call(&ctx, "photo", a)).unwrap_or_else(|e| panic!("{e:#}")).json;
    let files = o["photos"].as_array().into_iter().flatten().filter_map(|p| p["path"].as_str().map(str::to_string)).collect();
    (o, files)
}
/// Each export answers with the photos that it wrote, in its own folder: also where the other application's job of the same number, of a copy of the
/// same project, was written between its job and its answer.
#[test]
fn copies_of_one_project_in_two_applications_each_get_their_own_photos() {
    let (written, other_written, answered) = (Moment::default(), Moment::default(), Moment::default());
    let (one, other) = std::thread::scope(|s| {
        let one = s.spawn(|| {
            let d = copy_of_the_album("flake-one");
            // (its job is written; the other one's job is written too before this call takes what its writer answered)
            let o = export(&d, "out", &|| {
                written.now();
                other_written.wait()
            });
            answered.now();
            o
        });
        let other = s.spawn(|| {
            let d = copy_of_the_album("flake-other");
            written.wait();
            export(&d, "out", &|| {
                other_written.now();
                answered.wait()
            })
        });
        (one.join(), other.join())
    });
    let (one, other) = (one.unwrap(), other.unwrap());
    assert_eq!(one.0["job"], other.0["job"], "the test is of something else: the jobs of the two copies are not of one number");
    let own = |name: &str, files: &[String]| files.len() == 3 && files.iter().all(|f| f.contains(&format!("/pn-sets-{name}-")));
    assert!(own("flake-one", &one.1) && own("flake-other", &other.1), "the first wrote into its folder and was answered {:?}; the second {:?}", one.1, other.1);
}
