//! Performance budgets of titles, scopes and the viewer for an M4 Pro: 14 % above what they take at the highest GPU
//! clock, so that a regression of 30 % fails. Only runs between two runs of a reference workload that take what they take at that clock count. A
//! row without enough of them in every round (other processes draw, or keep the clock down) is not judged and the result says so:
//! POUNCE_STRICT_PERF=1 makes that a failure, POUNCE_BENCH=1 judges it anyway.
mod scopes_support;
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_model::{ParamSet, schemas};
use pn_render::scopes::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::viewer::*;
use scopes_support::*;
use std::io::Write;

fn run_reference() -> Fence {
    const SRC: &str = r#"
#include <metal_stdlib>
using namespace metal;
kernel void reference(texture2d<float, access::read> a [[texture(0)]], texture2d<float, access::write> b [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
    float4 c = float4(float2(p), 1, 0) / 2048.0f;
    for (int i = 0; i < 6; i++) { c += a.read((p + uint2(i * 3, i * 5)) & 2047u); c = fract(sin(c * 12.9f) * 43.7f); }
    b.write(c, p);
}"#;
    let (q, g) = (&gpu().main, gpu());
    let k = g.compute_pipeline(&g.compile("reference", SRC).unwrap(), "reference", &[]).unwrap();
    let (a, b) = (q.texture(2048, 2048, fmt::RGBA16F), q.texture(2048, 2048, fmt::RGBA16F));
    let mut cmd = q.cmd("reference");
    cmd.compute("reference", |e| {
        e.pipeline(&k);
        e.tex(0, &a);
        e.tex(1, &b);
        e.dispatch(2048, 2048);
    });
    cmd.commit()
}
fn reference() -> f64 {
    run_reference().wait().unwrap().gpu_ms
}
/// The reference on an M4 Pro at its highest GPU clock, ms. (At the lower clocks of a GPU with less work it takes 0.51, 0.57, 0.65, 0.75 …)
const REFERENCE: f64 = 0.381;
/// Milliseconds at the highest clock, and whether the machine was ours alone meanwhile. The clock rises while there is work without gaps. Runs
/// between references that are not those of the highest clock are left out: somebody else was drawing, and a reference that was disturbed
/// makes the run next to it look fast.
fn gpu_best(n: usize, mut f: impl FnMut() -> f64) -> (f64, bool) {
    let (mut clean, mut all) = (vec![], vec![]);
    while clean.len() < n && all.len() < 3 * n {
        for r in [0; 6].map(|_| run_reference()) {
            r.wait().unwrap();
        }
        let before = reference();
        let ms = f();
        let after = reference();
        let ratio = ms / before.max(after);
        all.push(ratio);
        if before.max(after) < 1.06 * REFERENCE {
            clean.push(ratio)
        }
    }
    let alone = clean.len() >= n / 2;
    let mut r = if alone { clean } else { all };
    r.sort_by(f64::total_cmp);
    (r[r.len() / 4] * REFERENCE, alone && r[r.len() * 3 / 4] < 1.2 * r[r.len() / 4])
}
fn scopes_ms(src: &Source) -> (f64, bool) {
    let q = &gpu().main;
    let want = [Scope::RgbParade, Scope::Vectorscope, Scope::Histogram, Scope::Waveform];
    gpu_best(25, || {
        let mut cmd = q.cmd("scopes");
        let a = analyze(&mut cmd, q, src, &want, &AnalyzeOpts::default()).unwrap();
        for k in want {
            let t = a.draw(&mut cmd, q, k, &ScopeStyle::default(), 800, 400).unwrap();
            cmd.keep(t);
        }
        cmd.commit().wait().unwrap().gpu_ms
    })
}
fn viewer_ms(src: &Source, still: Option<&Source>, w: u32, h: u32, resample: bool, f: impl Fn(&mut ViewerParams)) -> (f64, bool) {
    let q = &gpu().main;
    let mut p = ViewerParams::new([0.0, 0.0, w as f32, h as f32], [0.0, 0.0, w as f32, h as f32]);
    f(&mut p);
    let out = q.texture(w, h, fmt::BGR10A2);
    let mut v = Viewer::new();
    gpu_best(15, || {
        if resample {
            v = Viewer::new();
        }
        let mut cmd = q.cmd("viewer");
        v.draw(&mut cmd, q, src, still, &p, &out).unwrap();
        cmd.commit().wait().unwrap().gpu_ms
    })
}
/// CPU milliseconds of a frame in the middle of an animation, the fastest, and the GPU row.
fn title_ms(json: &str) -> (f64, (f64, bool)) {
    let q = &gpu().main;
    let mut p = ParamSet::default();
    for (k, v) in serde_json::from_str::<serde_json::Value>(json).unwrap().as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
    let mut cpu = f64::INFINITY;
    const T: f64 = 0.6;
    let r = Request {
        params: &p,
        t: Time::from_secs(T),
        tau: T,
        dur: 6.0,
        // large: the clock of the GPU falls while it waits for short commands
        w: 7680,
        h: 4320,
        enc: Encoding::new(space("rec709"), 203.0, 100.0),
    };
    let g = gpu_best(15, || {
        let ms = [0; 2].map(|_| {
            let s = std::time::Instant::now();
            // (what a frame of the timeline draws of it)
            let tex = titles::render_part(q, &r).unwrap().0;
            cpu = cpu.min(s.elapsed().as_secs_f64() * 1e3);
            let mut cmd = q.cmd("sync");
            cmd.keep(tex);
            cmd.commit().wait().unwrap();
            perf::stat("titles.gpu").snapshot().last as f64
        });
        ms.iter().sum::<f64>() / ms.len() as f64
    });
    (cpu, g)
}
/// CPU milliseconds of frames of a title whose size is keyframed (every one another picture, and wrapped differently now and then), and how
/// many of 60 had to be laid out.
fn keyframed_title() -> (f64, u64) {
    let (q, t) = (&gpu().main, schemas::title());
    titles::purge();
    let mut p = ParamSet::default();
    p.set_text("text", "The quick brown fox 敏捷的棕色狐狸\n跳过了懒狗 jumps over the lazy dog");
    p.add_key(t, "size", pn_model::Keyframe::new(Time::ZERO, 60.0)).unwrap();
    p.add_key(t, "size", pn_model::Keyframe::new(Time::SECOND, 140.0)).unwrap();
    let before = perf::stat("titles.layout").snapshot().count;
    let mut ms: Vec<f64> = (0..60)
        .map(|i| {
            let tau = i as f64 / 60.0;
            let s = std::time::Instant::now();
            let enc = Encoding::new(space("rec709"), 203.0, 100.0);
            let tex =
                titles::render_title(q, &Request { params: &p, t: Time::from_secs(tau), tau, dur: 2.0, w: 3840, h: 2160, enc }).unwrap();
            let ms = s.elapsed().as_secs_f64() * 1e3;
            let mut cmd = q.cmd("sync");
            cmd.keep(tex);
            cmd.commit().wait().unwrap();
            ms
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    (ms[30], perf::stat("titles.layout").snapshot().count - before)
}
struct Row<'a> {
    name: &'static str,
    limit: f64,
    /// Milliseconds, and whether the machine was ours alone.
    measure: Box<dyn FnMut() -> (f64, bool) + 'a>,
    /// Measurements that count, within the limit and over it.
    within: u32,
    over: u32,
}
fn rows(src: &Source) -> Vec<Row<'_>> {
    fn row<'a>(name: &'static str, limit: f64, measure: impl FnMut() -> (f64, bool) + 'a) -> Row<'a> {
        Row { name, limit, measure: Box::new(measure), within: 0, over: 0 }
    }
    let all = |p: &mut ViewerParams| {
        p.false_color = Some(FalseColor::Display);
        p.peaking = Some(Peaking::default());
        p.zebra = Zebra { high: Some(0.95), mid: Some([0.6, 0.05]) };
        p.warnings = Warnings { highlights: true, shadows: true, gamut: Some(Gamut::Rec709), illegal: true };
    };
    const RISE: &str = r##"{"text":"Sayram Lake 2026\n赛里木湖的清晨","size":104,"shadow":1,"anim_in":2,"anim_in_dur":2.0}"##;
    const BLUR: &str =
        r##"{"text":"Sayram Lake 2026\n赛里木湖的清晨","size":104,"shadow":1,"stroke_width":4,"anim_in":7,"anim_in_dur":2.0}"##;
    vec![
        row("title with keyframed size, CPU per frame", 1.0, || {
            let (ms, laid_out) = keyframed_title();
            // a few steps of size and line breaks, some of them made by two threads at once
            assert!(laid_out <= 20, "{laid_out} layouts in 60 frames");
            (ms, true)
        }),
        row("title rise + shadow, CPU per frame", 1.0, || (title_ms(RISE).0, true)),
        row("title rise + shadow 8K, GPU", 1.5, || title_ms(RISE).1),
        row("title blur + stroke + shadow, CPU per frame", 1.0, || (title_ms(BLUR).0, true)),
        row("title blur + stroke + shadow 8K, GPU", 2.95, || title_ms(BLUR).1),
        row("four scopes of a UHD picture, GPU", 1.4, || scopes_ms(src)),
        row("viewer UHD 1:1, GPU", 0.73, || viewer_ms(src, None, 3840, 2160, false, |_| {})),
        row("viewer UHD 1:1 with every overlay, GPU", 1.45, move || viewer_ms(src, None, 3840, 2160, false, all)),
        row("viewer UHD 1:1 beside a still, GPU", 0.99, || {
            viewer_ms(src, Some(src), 3840, 2160, false, |p| p.compare = Compare::Wipe { at: [0.5, 0.5], angle: 0.0, soft: 0.0 })
        }),
        row("viewer UHD to 1920x1080, resampled, GPU", 1.05, || viewer_ms(src, None, 1920, 1080, true, |_| {})),
        row("viewer UHD to 1920x1080, cached, GPU", 0.2, || viewer_ms(src, None, 1920, 1080, false, |_| {})),
    ]
}
/// A busy machine can spoil any single measurement, a regression spoils all of them.
const ROUNDS: usize = 3;
#[test]
fn budgets() {
    let picture4k = tex16(3840, 2160, |x, y| {
        let (u, v) = (x as f32 / 3840.0, y as f32 / 2160.0);
        let b = 0.5 + 0.4 * (u * 9.0 + (v * 5.0).sin()).sin();
        [b, b * b, 0.3 + 0.5 * v]
    });
    let src = source(picture4k, "rec709");
    let given = |k: &str| std::env::var_os(k).is_some();
    let always = given("POUNCE_BENCH");
    let mut rows = rows(&src);
    for _ in 0..ROUNDS {
        for r in rows.iter_mut().filter(|r| r.within == 0) {
            let (ms, calm) = (r.measure)();
            println!("{}: {ms:.2} ms of {}{}", r.name, r.limit, if calm { "" } else { " (shared with other work)" });
            match calm || always {
                true if ms < r.limit => r.within += 1,
                true => r.over += 1,
                false => {}
            }
        }
    }
    let names = |f: &dyn Fn(&Row) -> bool| rows.iter().filter(|r| r.within == 0 && f(r)).map(|r| r.name).collect::<Vec<_>>();
    let (over, unjudged) = (names(&|r| r.over > 0), names(&|r| r.over == 0));
    for n in &unjudged {
        // not `println`: that is shown for failed tests only
        let _ = writeln!(
            std::io::stderr(),
            "{n}: not judged, the GPU was shared with other work or not at its highest clock in {ROUNDS} of {ROUNDS} rounds"
        );
    }
    assert!(over.is_empty(), "over budget whenever they could be judged, in {ROUNDS} rounds: {over:?}");
    assert!(unjudged.is_empty() || !given("POUNCE_STRICT_PERF"), "not judged (POUNCE_STRICT_PERF): {unjudged:?}");
}
