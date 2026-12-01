//! Screenshots of every page without a window: `cargo run --release -p pn-views --example shots -- OUT_DIR [project.pounce] [--size 1728x1117] [--lang zh] [--script file] [--page edit]`.
//! Prints the consistency audit; with --dump also the automation tree. `--at 2.5` places the playhead, `--sel clip:30,window:5` selects, `--run FILE` runs
//! newline-delimited {"tool","args"} first; every shot waits until the player shows the frame of the playhead.
use pn_base::{Context, Result, Time};
use pn_engine::playback::Playback;
use pn_ui::prelude::*;
use pn_views::{PAGES, Page, Shell};

/// Frames until the player shows the playhead's frame (at most a few seconds).
fn wait(hl: &mut Headless, f: &mut dyn FnMut(&mut Ui), p: &std::sync::Arc<Playback>) {
    for i in 0..600 {
        hl.step(1.0 / 60.0, f);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let at = p.sequence().map(|q| q.rate.to_frame(p.position()));
        if i > 30 && (at.is_none() || p.current().map(|c| c.frame) == at) {
            break;
        }
    }
    for _ in 0..6 {
        hl.step(1.0 / 60.0, f);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
fn main() -> Result<()> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let mut opt = |name: &str, has_value: bool| -> Option<String> {
        let i = a.iter().position(|x| x == name)?;
        a.remove(i);
        if has_value && i < a.len() { Some(a.remove(i)) } else { Some(String::new()) }
    };
    let size = opt("--size", true).unwrap_or_else(|| "1728x1117".into());
    let lang = opt("--lang", true).unwrap_or_else(|| "zh".into());
    let script = opt("--script", true);
    let page = opt("--page", true);
    let dump = opt("--dump", false).is_some();
    let at = opt("--at", true).and_then(|s| s.parse::<f64>().ok());
    let sel = opt("--sel", true).unwrap_or_default();
    let run = opt("--run", true);
    // real seconds before the picture is taken (pictures made in the background)
    let hold = opt("--hold", true).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let scale: f32 = opt("--scale", true).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let out = a.first().context("give an output directory")?.clone();
    std::fs::create_dir_all(&out)?;
    let (w, h) = size.split_once('x').context("--size WxH")?;
    pn_ui::i18n::set_lang(pn_ui::i18n::Lang::parse(&lang).context("--lang")?);
    let engine = pn_engine::Engine::new();
    if let Some(p) = a.get(1) {
        engine.doc.open(std::path::Path::new(p))?;
    }
    let app = pn_commands::App::new(engine);
    for l in run.map(std::fs::read_to_string).transpose()?.iter().flat_map(|t| t.lines()).filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(l)?;
        app.call(&pn_commands::Ctx::none(), v["tool"].as_str().unwrap_or(""), v["args"].clone())?;
    }
    let mut shell = Shell::new(app);
    let mut hl = Headless::new(w.parse()?, h.parse()?, scale);
    hl.platform().inset = 84.0;
    let pages: Vec<Page> = match page {
        Some(p) => vec![Page::parse(&p).context("--page")?],
        None => PAGES.to_vec(),
    };
    let player = shell.s.app.engine.playback.clone();
    hl.step(0.0, &mut |ui| shell.ui(ui));
    if let Some(t) = at {
        player.seek(Time::from_secs(t), false);
        hl.step(0.0, &mut |ui| shell.ui(ui));
    }
    for (i, o) in sel.split(',').filter_map(pn_views::owner_of).enumerate() {
        let o = shell.s.settle(o);
        if o.kind().is_part() {
            shell.s.set_sub(o)
        } else if i == 0 {
            shell.s.click(o, None)
        } else {
            shell.s.sel.add(o);
            shell.s.hold()
        }
    }
    for p in pages {
        shell.s.page = p;
        let mut f = |ui: &mut Ui| shell.ui(ui);
        // frames from the player arrive asynchronously
        wait(&mut hl, &mut f, &player);
        if let Some(s) = &script {
            hl.run(&std::fs::read_to_string(s)?, &mut f)?;
        }
        wait(&mut hl, &mut f, &player);
        let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(hold);
        while std::time::Instant::now() < end {
            hl.step(1.0 / 60.0, &mut f);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        hl.settle(1.0, &mut f);
        hl.save_png(format!("{out}/{}.png", p.id()))?;
        println!("{}: cpu {:.2} ms, gpu {:.2} ms", p.id(), hl.cpu_ms, hl.gpu_ms);
        if dump {
            println!("{}", hl.dump());
        }
    }
    Ok(())
}
