//! Line transports: stdio and Unix domain sockets (mcp-spec.md 3.1, 5.1, 5.2).

use crate::exec::spawn;
use crate::peer::Peer;
use crate::proto::Transport;
use crate::server::Server;
use crate::wire::{Line, LineReader, Outbox, RpcError, Take};
use crossbeam_channel::bounded;
use parking_lot::Mutex;
use pn_base::{Context, Result, loge, logi, logw};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Feeds a connection's lines to its peer until the client closes its side.
pub(crate) fn read_lines(peer: &Arc<Peer>, r: impl Read) {
    let max = peer.core.cfg.max_message;
    let mut lines = LineReader::new(r, max);
    while !peer.out.is_closed() {
        match lines.next() {
            Ok(Line::Msg(m)) => {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| peer.line(m))).is_err() {
                    loge!("mcp", "panic while handling a message");
                    peer.reject(None, RpcError::internal("Internal error"));
                }
            }
            Ok(Line::TooLong) => peer.reject(None, RpcError::invalid(format!("Message exceeds {max} bytes"))),
            Ok(Line::Eof) | Err(_) => return,
        }
        peer.throttle();
    }
}
/// Writes queued messages, one per line, until the queue is closed. Fails when the client does not take them.
pub(crate) fn write_lines(out: &Outbox, mut w: impl Write) -> io::Result<()> {
    let mut buf = Vec::new();
    while let Take::Items(items) = out.take(None) {
        let n = items.iter().map(|i| i.bytes.len()).sum();
        let r = items.into_iter().try_for_each(|mut i| {
            i.bytes.push(b'\n');
            buf.append(&mut i.bytes);
            if buf.len() > 256 << 10 { w.write_all(&std::mem::take(&mut buf)) } else { Ok(()) }
        });
        if let Err(e) = r.and_then(|_| w.write_all(&buf)).and_then(|_| w.flush()) {
            out.abandon();
            return Err(e);
        }
        buf.clear();
        out.wrote(n);
    }
    Ok(())
}

// ------------------------------------------------------------------ stdio
/// Serves one client on stdin and stdout until it closes stdin or stops reading. stdout is protected first: whatever else the process prints goes to stderr.
pub fn serve_stdio(srv: &Server) -> Result<()> {
    let w = take_stdout().context("cannot take over stdout")?;
    let r = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let there = w.try_clone()?;
    let peer = Peer::new(&srv.0, Transport::Stdio, Arc::default());
    peer.st.lock().cwd =
        std::env::var("CLAUDE_PROJECT_DIR").ok().or_else(|| Some(std::env::current_dir().ok()?.to_string_lossy().into_owned()));
    let (tx, done) = bounded(2);
    let (p, tx2) = (peer.clone(), tx.clone());
    let reads = spawn("mcp-read", move || {
        read_lines(&p, r);
        let _ = tx2.send(true);
    });
    let out = peer.out.clone();
    let writes = spawn("mcp-write", move || {
        let _ = write_lines(&out, w);
        let _ = tx.send(false);
    });
    pn_base::ensure!(reads && writes, "cannot start threads");
    if done.recv() == Ok(true) {
        peer.eof(&|| pn_base::sys::nobody_reads(&there));
    } else {
        peer.close();
    }
    Ok(())
}
/// Moves stdout to a private descriptor and points descriptor 1 at stderr, so that a stray `printf` anywhere in the process cannot corrupt the protocol stream.
pub fn take_stdout() -> io::Result<File> {
    let identity = |fd: &dyn AsFd| File::from(fd.as_fd().try_clone_to_owned()?).metadata().map(|m| (m.dev(), m.ino(), m.rdev()));
    let private = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let stderr = io::stderr().as_fd().try_clone_to_owned()?;
    // std has no stable `dup2`. `exec` installs the redirections in this very process before it changes the directory, and then fails.
    let e = Command::new("/").stdout(Stdio::from(stderr)).current_dir("/dev/null/unreachable").exec();
    if identity(&io::stdout())? != identity(&io::stderr())? {
        logw!("mcp", "stdout is not protected ({e})");
    }
    Ok(private)
}
/// Serves one client on any pair of byte streams until `r` ends.
pub fn serve_stream(srv: &Server, r: impl Read, w: impl Write + Send + 'static) {
    let peer = Peer::new(&srv.0, Transport::InProcess, Arc::default());
    serve_peer(&peer, r, w, || {}, &|| false);
}
/// `hang_up` ends the reading when the client does not take what is written.
fn serve_peer(peer: &Arc<Peer>, r: impl Read, w: impl Write + Send + 'static, hang_up: impl FnOnce() + Send + 'static, gone: &dyn Fn() -> bool) {
    let out = peer.out.clone();
    let p = peer.clone();
    let writing = spawn("mcp-write", move || {
        if write_lines(&out, w).is_err() {
            p.close();
            hang_up();
        }
    });
    if writing {
        read_lines(peer, r);
    }
    peer.eof(gone);
}

// ------------------------------------------------------------------ Unix domain socket
/// The socket on which the app or the headless engine listens: `run/mcp.sock` in the support directory, or a private directory in /tmp when that path is too long.
pub fn socket_path() -> PathBuf {
    let dir = pn_base::support_dir();
    let p = dir.join("run/mcp.sock");
    // sun_path has 104 bytes on macOS.
    if p.as_os_str().len() < 100 {
        p
    } else {
        PathBuf::from(format!("/tmp/pounce-{:016x}/mcp.sock", pn_base::hash64(dir.as_os_str().as_encoded_bytes(), 0)))
    }
}
/// Creates the directory of a socket, accessible by this user only.
fn private_dir(dir: &Path) -> Result<()> {
    if let Some(p) = dir.parent() {
        fs::create_dir_all(p)?;
    }
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        r => r?,
    }
    let m = fs::symlink_metadata(dir)?;
    pn_base::ensure!(m.is_dir(), "{} is not a directory", dir.display());
    if m.mode() & 0o077 != 0 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("{} belongs to somebody else", dir.display()))?;
    }
    Ok(())
}
/// The directory of a socket belongs to this user and is closed to others, so whoever listens there is us.
pub(crate) fn is_private(dir: &Path) -> bool {
    let (Ok(m), Ok(own)) = (fs::symlink_metadata(dir), fs::metadata(pn_base::support_dir())) else { return false };
    m.is_dir() && m.uid() == own.uid() && m.mode() & 0o077 == 0
}
/// A running socket server. Stops and removes its socket when dropped.
pub struct UnixServer {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    conns: Arc<Mutex<HashMap<u64, (Arc<Peer>, UnixStream)>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Held while the server runs; the system releases it when the process dies.
    lock: Option<File>,
}
const MAX_CONNECTIONS: usize = 64;
/// The one program that a socket lets in, and the name that it has here, whatever it calls itself: it says the key in its first line, and it is the process whose
/// number is in `of`, or was started by that.
#[derive(Clone)]
pub struct Known {
    pub key: String,
    pub name: String,
    pub of: Arc<std::sync::atomic::AtomicI32>,
}
/// Removes a socket, and nothing else that has its name.
fn unlink(p: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileTypeExt as _;
    match fs::symlink_metadata(p)?.file_type().is_socket() {
        true => fs::remove_file(p),
        false => Err(io::Error::new(io::ErrorKind::AlreadyExists, "it is a file, not a socket")),
    }
}
impl UnixServer {
    /// Listens on `socket_path()`.
    pub fn start(srv: &Server) -> Result<UnixServer> {
        UnixServer::at(srv, &socket_path())
    }
    /// Listens on `path`. A socket left behind by a dead process is taken over; a live one is an error.
    pub fn at(srv: &Server, path: &Path) -> Result<UnixServer> {
        UnixServer::listen(srv, path, None)
    }
    /// The same for one program alone: every other one is turned away.
    pub fn for_one(srv: &Server, path: &Path, who: Known) -> Result<UnixServer> {
        pn_base::ensure!(!who.key.is_empty() && !who.name.is_empty(), "a key and a name are needed");
        UnixServer::listen(srv, path, Some(who))
    }
    fn listen(srv: &Server, path: &Path, who: Option<Known>) -> Result<UnixServer> {
        private_dir(path.parent().context("socket path without directory")?)?;
        let lock = fs::OpenOptions::new().create(true).write(true).truncate(false).open(path.with_extension("lock"))?;
        if lock.try_lock().is_err() {
            pn_base::bail!("another process is already serving {}", path.display());
        }
        match unlink(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e).with_context(|| format!("cannot replace {}", path.display())),
            _ => {}
        }
        let l = UnixListener::bind(path).with_context(|| format!("cannot listen on {}", path.display()))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        logi!("mcp", "listening on {}", path.display());
        let (stop, conns) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(HashMap::new())));
        let (srv, stop2, conns2) = (srv.clone(), stop.clone(), conns.clone());
        let thread = std::thread::Builder::new().name("mcp-unix".into()).spawn(move || accept(&l, &srv, &stop2, &conns2, who.as_ref()))?;
        Ok(UnixServer { path: path.into(), stop, conns, thread: Some(thread), lock: Some(lock) })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Ends subscriptions gracefully, closes all connections and removes the socket. Jobs go on.
    pub fn stop(&mut self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        // Wakes the accepting thread. If somebody deleted the socket that is impossible, but then nobody can reach it either.
        let woken = UnixStream::connect(&self.path).is_ok();
        if let Some(t) = self.thread.take().filter(|_| woken) {
            let _ = t.join();
        }
        let _ = unlink(&self.path);
        for (peer, s) in std::mem::take(&mut *self.conns.lock()).into_values() {
            peer.end_subs("server shutdown");
            peer.out.flush(Duration::from_millis(50));
            peer.close();
            let _ = s.shutdown(Shutdown::Both);
        }
        self.lock = None;
    }
}
impl Drop for UnixServer {
    fn drop(&mut self) {
        self.stop()
    }
}
fn accept(l: &UnixListener, srv: &Server, stop: &AtomicBool, conns: &Arc<Mutex<HashMap<u64, (Arc<Peer>, UnixStream)>>>, who: Option<&Known>) {
    let mut n = 0;
    loop {
        let conn = l.accept();
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok((s, _)) = conn else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if let Some(k) = who
            && !pn_base::sys::peer_of(&s).is_some_and(|p| pn_base::sys::process_is_of(p, k.of.load(Ordering::Acquire)))
        {
            logw!("mcp", "connection refused: it is another program");
            continue;
        }
        let _ = s.set_write_timeout(Some(srv.0.cfg.write_timeout));
        let (Ok(w), Ok(copy), Ok(copy2), true) = (s.try_clone(), s.try_clone(), s.try_clone(), conns.lock().len() < MAX_CONNECTIONS) else {
            logw!("mcp", "connection refused: too many");
            continue;
        };
        n += 1;
        let peer = Peer::new(&srv.0, Transport::Unix, Arc::default());
        if let Some(k) = who {
            peer.only_with(&k.key, &k.name)
        }
        conns.lock().insert(n, (peer.clone(), copy));
        let conns2 = conns.clone();
        let ok = spawn("mcp-read", move || {
            serve_peer(&peer, &s, w, move || _ = copy2.shutdown(Shutdown::Both), &|| pn_base::sys::nobody_reads(&s));
            let _ = s.shutdown(Shutdown::Both);
            conns2.lock().remove(&n);
        });
        if !ok {
            conns.lock().remove(&n);
        }
    }
}
