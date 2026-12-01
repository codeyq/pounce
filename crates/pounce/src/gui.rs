//! The application: window, interface, and the MCP server behind it.
use crate::mcp;
use pn_base::*;
use pn_commands::App;
use pn_mcp::{HttpConfig, HttpServer, Server, UnixServer, load_token};
use pn_ui::i18n::Lang;
use pn_ui::prelude::{Headless, Ui};
use pn_ui::shell::RunOpts;
use pn_views::agent::Service;
use pn_views::{PAGES, Page, Shell};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// The MCP server as the interface switches it: Unix socket, and HTTP on this Mac when asked for.
struct Mcp {
    srv: Server,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    unix: Option<UnixServer>,
    http: Option<HttpServer>,
}
impl Mcp {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl Service for Mcp {
    fn clients(&self) -> Vec<(String, String)> {
        self.srv.clients().iter().map(|c| (c.name.clone(), c.version.clone())).collect()
    }
    fn address(&self) -> Option<String> {
        self.state().unix.as_ref().map(|u| u.path().to_string_lossy().into_owned())
    }
    fn http(&self) -> Option<(String, String)> {
        self.state().http.as_ref().map(|h| (h.url(), h.token().unwrap_or("").to_string()))
    }
    fn set(&self, on: bool, port: Option<u16>) -> std::result::Result<(), String> {
        self.listen(on, port).map_err(|e| format!("{e:#}"))
    }
}
impl Mcp {
    fn listen(&self, on: bool, port: Option<u16>) -> Result<()> {
        let mut s = self.state();
        if !on {
            *s = State::default();
            return Ok(());
        }
        if s.unix.is_none() {
            s.unix = Some(UnixServer::start(&self.srv)?);
        }
        match port {
            None => s.http = None,
            Some(p) if s.http.as_ref().is_some_and(|h| h.addr().port() == p) => {}
            Some(p) => {
                s.http = None;
                let token = load_token(&support_dir().join("mcp-token"))?;
                s.http = Some(HttpServer::start(
                    &self.srv,
                    HttpConfig { addr: ([127, 0, 0, 1], p).into(), token: Some(token), ..Default::default() },
                )?);
            }
        }
        Ok(())
    }
}
/// The interface of a running application with its server.
fn shell(app: &Arc<App>) -> Shell {
    let sh = pn_views::app::launch(app.clone());
    sh.s.agent.set_service(Some(Arc::new(Mcp { srv: mcp::server(app), state: Mutex::default() })));
    sh
}
/// `pounce [files]`: the window. Returns when the application quits.
pub fn run(opts: RunOpts) -> Result<()> {
    pn_ui::shell::run(opts, |_| {
        let app = App::new(pn_engine::Engine::new());
        Box::new(shell(&app))
    })
}
/// What the window does until its first picture, without a window: the engine, the interface of a new session, its renderer for both formats of drawables,
/// one pass over it and the picture. Says on standard output how far it was after how many milliseconds since the process began, and stays until its input
/// ends: whoever measures reads meanwhile what the process has used. (No window, no display, no drawable: what the window server adds is not in it.)
pub fn first_picture() -> Result<()> {
    let mut at = vec![];
    let mut mark = |what: &'static str| at.push((what, pn_views::app::since_start().as_secs_f64() * 1e3));
    mark("main");
    pn_ui::render::ahead();
    let app = App::new(pn_engine::Engine::new());
    mark("engine");
    let mut sh = shell(&app);
    mark("interface");
    let mut h = Headless::new(1728.0, 1117.0, 2.0);
    h.warm(&[pn_gpu::fmt::BGR10A2, pn_gpu::fmt::RGBA16F])?;
    mark("renderer");
    h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
    mark("pass");
    h.render_timed(pn_gpu::fmt::BGR10A2)?;
    mark("picture");
    let ms: serde_json::Map<String, serde_json::Value> = at.into_iter().map(|(k, v)| (k.into(), serde_json::json!((v * 1e3).round() / 1e3))).collect();
    let count = |k| pn_base::perf::stat(k).snapshot().count;
    crate::say(serde_json::json!({"ms": ms, "libraries": count("gpu.compile_library"), "pipelines": count("gpu.pipeline")}))?;
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    Ok(())
}
/// What a picture of the interface without a window is made from.
pub struct Shot {
    /// What is there is replaced.
    pub overwrite: bool,
    pub out: PathBuf,
    pub size: (f32, f32),
    pub scale: f32,
    pub lang: Option<Lang>,
    pub page: Option<String>,
    pub script: Option<PathBuf>,
}
/// `pounce shot`: pictures of the interface without a window.
pub fn shot(app: Arc<App>, o: Shot) -> Result<()> {
    if let Some(l) = o.lang {
        pn_ui::i18n::set_lang(l);
    }
    let mut sh = Shell::new(app);
    let mut h = Headless::new(o.size.0, o.size.1, o.scale);
    h.platform().inset = 84.0;
    let pages: Vec<Page> = match &o.page {
        Some(p) => vec![Page::parse(p).with_context(|| format!("no page '{p}'. Pages: media, edit, color, audio, deliver"))?],
        None => PAGES.to_vec(),
    };
    let one = pages.len() == 1 && o.out.extension().is_some();
    if !one {
        std::fs::create_dir_all(&o.out)?;
    }
    for p in pages {
        sh.s.page = p;
        let mut f = |ui: &mut Ui| sh.ui(ui);
        // pictures from the player arrive while frames go by
        for _ in 0..30 {
            h.step(1.0 / 60.0, &mut f);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if let Some(s) = &o.script {
            h.run(&std::fs::read_to_string(s).with_context(|| s.display().to_string())?, &mut f)?;
        }
        h.settle(1.0, &mut f);
        let path = if one { o.out.clone() } else { o.out.join(format!("{}.png", p.id())) };
        // somebody's picture of that name stays
        let taken = if o.overwrite { pn_base::Taken::Replace } else { pn_base::Taken::Fail };
        let r = pn_base::write_output(&path, &h.png()?, taken);
        r.map_err(|e| if path.exists() && !o.overwrite { e.context("--overwrite replaces what is there") } else { e })?;
        crate::say(format_args!("{}: cpu {:.2} ms, gpu {:.2} ms", path.display(), h.cpu_ms, h.gpu_ms))?;
    }
    Ok(())
}
