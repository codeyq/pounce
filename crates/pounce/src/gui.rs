//! The application: window, interface, and the MCP server behind it.
use crate::mcp;
use pn_base::*;
use pn_commands::App;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_mcp::{HttpConfig, HttpServer, Remote, RemoteConfig, Server, UnixServer, load_token};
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
    /// Where the assistant of the window comes in, with its key.
    assistant: Mutex<Option<(String, UnixServer)>>,
    app: std::sync::Weak<App>,
}
#[derive(Default)]
struct State {
    unix: Option<UnixServer>,
    http: Option<HttpServer>,
    remote: Option<(u16, Remote)>,
}
fn remote_dir() -> PathBuf {
    support_dir().join("Remote")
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
    fn set_remote(&self, port: Option<u16>) -> std::result::Result<(), String> {
        self.remote(port).map_err(|e| format!("{e:#}"))
    }
}
/// The assistant of the window works by `pounce mcp`, which Claude Code starts: that one alone comes in, on a socket of its own, whether other programs may connect or not.
impl pn_commands::chat::Host for Mcp {
    fn open(&self, key: &str, of: Arc<std::sync::atomic::AtomicI32>) -> Result<pn_commands::chat::program::Server> {
        use mcp::assistant::{KEY, SOCKET};
        let mut a = self.assistant.lock().unwrap_or_else(|e| e.into_inner());
        *a = None;
        let at = pn_mcp::socket_path().with_file_name("own.sock");
        let who = pn_mcp::Known { key: key.into(), name: pn_commands::chat::NAME.into(), of };
        // (a program that is being started at this moment holds what this one has open for an instant: so does it the lock of the one that was closed just now)
        let mut tries = 0;
        let door = loop {
            match UnixServer::for_one(&self.srv, &at, who.clone()) {
                Err(_) if tries < 50 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
                r => break r?,
            }
        };
        *a = Some((key.into(), door));
        let mut env = vec![(SOCKET.to_string(), at.to_string_lossy().into_owned()), (KEY.to_string(), key.to_string())];
        // (it finds the same folders)
        env.extend(sandbox().map(|h| ("POUNCE_HOME".to_string(), h.to_string_lossy().into_owned())));
        env.push(("POUNCE_AUDIO".into(), "null".into()));
        Ok(pn_commands::chat::program::Server { command: program(), args: vec!["mcp".into()], env })
    }
    fn close(&self, key: &str) {
        let mut a = self.assistant.lock().unwrap_or_else(|e| e.into_inner());
        if a.as_ref().is_some_and(|x| x.0 == key) {
            *a = None
        }
    }
    fn call_off(&self) {
        for j in self.srv.jobs().list().into_iter().filter(|j| !j.state.done() && j.by == pn_commands::chat::NAME) {
            self.srv.jobs().cancel(&j.id);
        }
    }
}
/// This program, as another one starts it.
pub(crate) fn program() -> PathBuf {
    let me = std::env::current_exe().unwrap_or_else(|_| "pounce".into());
    // (a test is a program of its own, in a folder below it)
    #[cfg(test)]
    let me = me.ancestors().map(|d| d.join("pounce")).find(|p| p.is_file()).unwrap_or(me.clone());
    me
}
/// What the commands and the window see of the endpoint for agents of other machines.
impl RemoteHost for Mcp {
    fn place(&self) -> Option<(String, String, String)> {
        self.state().remote.as_ref().map(|r| (r.1.url().to_string(), r.1.fingerprint().to_string(), remote_dir().join("certificate.pem").display().to_string()))
    }
    fn devices(&self) -> Vec<Paired> {
        let s = self.state();
        s.remote.as_ref().map(|r| r.1.devices()).unwrap_or_default().into_iter().map(|d| Paired { id: d.id, name: d.name, from: d.from, scopes: d.scopes, paired: d.paired, used: d.used }).collect()
    }
    fn kept(&self) -> Vec<Paired> {
        if self.state().remote.is_some() {
            return self.devices();
        }
        pn_mcp::kept_devices(&remote_dir()).into_iter().map(|d| Paired { id: d.id, name: d.name, from: d.from, scopes: d.scopes, paired: d.paired, used: d.used }).collect()
    }
    fn waiting(&self) -> Vec<Waiting> {
        let s = self.state();
        s.remote.as_ref().map(|r| r.1.requests()).unwrap_or_default().into_iter().map(|d| Waiting { id: d.id, name: d.name, from: d.from, scopes: d.scopes, seconds_left: d.seconds_left, to: d.to }).collect()
    }
    fn approve(&self, code: &str, scopes: &[String]) -> Result<String> {
        self.state().remote.as_ref().context("it does not listen")?.1.approve(code, scopes)
    }
    fn refuse(&self, id: &str) -> bool {
        self.state().remote.as_ref().is_some_and(|r| r.1.refuse(id))
    }
    fn forget(&self, id: &str) -> bool {
        match &self.state().remote {
            Some(r) => r.1.forget(id),
            None => pn_mcp::forget_kept(&remote_dir(), id).unwrap_or_else(|e| {
                logw!("mcp", "{id}: {e:#}");
                false
            }),
        }
    }
}
impl Mcp {
    /// Listens on the network, or does not.
    fn remote(&self, port: Option<u16>) -> Result<()> {
        use pn_commands::doors::Door;
        let mut s = self.state();
        let app = self.app.upgrade();
        match port {
            None => s.remote = None,
            Some(p) if s.remote.as_ref().is_some_and(|r| r.0 == p) => {}
            Some(p) => {
                s.remote = None;
                // (the Mac's own name, and not what the network calls it: the person gives this address to a device)
                let name = match sys::local_name() {
                    n if n.is_empty() => "localhost".to_string(),
                    n => format!("{n}.local"),
                };
                let r = Remote::start(&self.srv, RemoteConfig { host: "0.0.0.0".into(), port: p, names: vec![name], dir: remote_dir(), http: HttpConfig::default() })?;
                let (url, w) = (r.url().to_string(), self.app.clone());
                r.listen(move || {
                    // (whoever waits is seen: the light says so)
                    if let Some(app) = w.upgrade() {
                        app.doors.tell(Door::Remote, &url);
                        app.doors.told()
                    }
                });
                if let Some(a) = &app {
                    a.doors.tell(Door::Remote, r.url())
                }
                s.remote = Some((p, r))
            }
        }
        Ok(())
    }
    fn listen(&self, on: bool, port: Option<u16>) -> Result<()> {
        let mut s = self.state();
        if !on {
            (s.unix, s.http) = (None, None);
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
pub(crate) fn shell(app: &Arc<App>) -> Shell {
    let sh = pn_views::app::launch(app.clone());
    let m = Arc::new(Mcp { srv: mcp::server(app), state: Mutex::default(), assistant: Mutex::default(), app: Arc::downgrade(app) });
    app.set_remote(Some(m.clone()));
    app.chat.set_host(Some(m.clone()));
    sh.s.agent.set_service(Some(m));
    sh
}
/// `pounce [files]`: the window. Returns when the application quits.
pub fn run(opts: RunOpts) -> Result<()> {
    // (macOS reads which language it speaks before anything of it is used)
    let system = pn_views::prefs::system_language();
    pn_ui::shell::speak(pn_views::prefs::Prefs::load().lang().unwrap_or(system));
    pn_ui::shell::run(opts, |_| {
        let app = App::new(pn_engine::Engine::new());
        let a = app.clone();
        pn_ui::shell::answer_apple_events(move |program, what, name, args| a.apple_event_of(program, what, name, args).map_err(|e| format!("{e:#}")));
        Box::new(shell(&app))
    })
}
/// What the window does until its first picture, without a window: the engine, the interface of a new session, its renderer for both formats of drawables,
/// one pass over it and the picture. Says on standard output how far it was after how many milliseconds since the process began, and stays until its input
/// ends: whoever measures reads meanwhile what the process has used. (No window, no display, no drawable: what the window server adds is not in it.)
/// With a film: until its picture stands in the viewer, graded.
pub fn first_picture(film: Option<&PathBuf>) -> Result<()> {
    let mut at = vec![];
    let mut mark = |what: &'static str| at.push((what, pn_views::app::since_start().as_secs_f64() * 1e3));
    mark("main");
    pn_ui::render::ahead();
    let app = App::new(pn_engine::Engine::new());
    mark("engine");
    let mut sh = shell(&app);
    mark("interface");
    if let Some(f) = film {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        app.call(&c, "project", serde_json::json!({"op": "open", "path": f}))?;
        mark("film");
    }
    let mut h = Headless::new(1728.0, 1117.0, 2.0);
    h.warm(&[pn_gpu::fmt::BGR10A2, pn_gpu::fmt::RGBA16F])?;
    mark("renderer");
    h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
    mark("pass");
    if film.is_some() {
        let (t, p) = (std::time::Instant::now(), app.engine.project());
        let first = |c: &pn_engine::playback::ViewerFrame| c.complete && c.faults.is_empty() && c.seq == p.active_sequence && c.frame == 0 && c.tex.width() > 100;
        ensure!(p.sequences.len() > 1, "the film is not the one that is open");
        while !app.engine.playback.current().is_some_and(|c| first(&c)) {
            ensure!(t.elapsed().as_secs() < 60, "no picture of the film in a minute");
            std::thread::sleep(std::time::Duration::from_millis(1));
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        mark("graded")
    }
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
    /// "light": dark on light.
    pub theme: Option<String>,
    pub page: Option<String>,
    pub script: Option<PathBuf>,
}
/// `pounce shot`: pictures of the interface without a window.
pub fn shot(app: Arc<App>, o: Shot) -> Result<()> {
    if let Some(l) = o.lang {
        pn_ui::i18n::set_lang(l);
    }
    let mut sh = Shell::new(app);
    if let Some(t) = &o.theme {
        let mut p = sh.s.prefs.clone();
        p.set("theme", &serde_json::json!(t)).map_err(pn_base::AnyError::msg)?;
        sh.s.set_prefs(p);
    }
    let mut h = Headless::new(o.size.0, o.size.1, o.scale);
    h.platform().inset = 84.0;
    let pages: Vec<Page> = match &o.page {
        Some(p) => vec![Page::parse(p).with_context(|| format!("no page '{p}'. Pages: media, cut, edit, compose, color, audio, deliver, photo"))?],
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
