//! Shaders of strangers, compiled apart: in a process of its own, which is ended when it takes too long or too much. The compiler itself is a service of the system
//! that every process has one of (it ends with the process that asked it, five seconds later at most); what is bounded is what that one takes.
use pn_base::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// What a compilation may take.
#[derive(Copy, Clone, Debug)]
pub struct Limits {
    /// Of processors.
    pub time: Duration,
    /// By the clock, whatever else the Mac does.
    pub clock: Duration,
    pub memory: u64,
}
/// Nobody waits longer for what they have reviewed; the bounds of the kernels themselves lie far below.
pub const LIMITS: Limits = Limits { time: Duration::from_secs(15), clock: Duration::from_secs(120), memory: 1 << 30 };
#[derive(Copy, Clone, Debug, Default)]
pub struct Took {
    pub time: Duration,
    pub memory: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// What the compiler says.
    Compiler(String),
    Time(Duration),
    Memory(u64),
    /// It ended by itself, or there is no process to do it in.
    Failed(String),
}
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Refused::Compiler(_) => f.write_str("its kernels were refused by the compiler"),
            Refused::Time(d) => write!(f, "its kernels take the compiler longer than {} s: it was ended", d.as_secs()),
            Refused::Memory(n) => write!(f, "its kernels take the compiler more than {} MB of memory: it was ended", n >> 20),
            Refused::Failed(e) => write!(f, "its kernels could not be compiled: {e}"),
        }
    }
}
static HELPER: OnceLock<(PathBuf, Vec<String>)> = OnceLock::new();
/// The program that compiles apart (the application says so at its start).
pub fn set_helper(program: PathBuf, args: &[&str]) {
    let _ = HELPER.set((program, args.iter().map(|s| s.to_string()).collect()));
}
/// The test of that name that a test program does it in (`shader_host!`).
pub const TEST: &str = "shader_host";
const OF_TEST: &str = "POUNCE_SHADER_HOST";
/// How an answer begins, whatever else is written.
const SAYS: &str = "pounce-shader-host ";
fn helper() -> Result<Command> {
    if let Some((p, a)) = HELPER.get() {
        let mut c = Command::new(p);
        c.args(a);
        return Ok(c);
    }
    ensure!(person::is_of_cargo(), "there is no program to compile them in");
    let mut c = Command::new(std::env::current_exe()?);
    c.args([TEST, "--exact", "--nocapture", "--test-threads=1"]).env(OF_TEST, "1");
    Ok(c)
}
/// In the test of that name: whether it is the helper of another process. Then it does not come back.
pub fn test_host() {
    if std::env::var_os(OF_TEST).is_some() {
        host()
    }
}
/// A test program that compiles plug-ins does it in itself.
#[macro_export]
macro_rules! shader_host {
    () => {
        #[test]
        fn shader_host() {
            $crate::apart::test_host()
        }
    };
}
/// The helper process: names of kernels in one line and the source behind it on standard input.
pub fn host() -> ! {
    let say = |s: &str| {
        let mut o = std::io::stdout();
        let _ = o.write_all(format!("\n{SAYS}{s}\n").as_bytes()).and_then(|_| o.flush());
    };
    // nobody waits for it any more when the program that asked is gone, however it went (it may be in the middle of a compilation)
    let asked = std::os::unix::process::parent_id();
    sys::spawn("pounce.shaders.asked", sys::Qos::Utility, move || {
        while std::os::unix::process::parent_id() == asked {
            std::thread::sleep(Duration::from_millis(500))
        }
        std::process::exit(0)
    });
    let r = crate::autorelease(|| -> Result<()> {
        // the compiler of this process is there when this is done (nobody has ever compiled it: it is in no cache)
        let own = format!("kernel void own(texture2d<float, access::write> o [[texture(0)]], uint2 g [[thread_position_in_grid]]) {{ o.write({}.0f + {}.0f, g); }}", std::process::id(), sys::absolute_time() % 100_000_000);
        crate::gpu().compile("own", &format!("#include <metal_stdlib>\nusing namespace metal;\n{own}"))?;
        say("ready");
        let mut all = String::new();
        std::io::stdin().read_to_string(&mut all)?;
        let (names, src) = all.split_once('\n').context("no source")?;
        let lib = crate::gpu().compile("apart", src)?;
        for n in names.split_whitespace() {
            crate::gpu().compute_pipeline(&lib, n, &[])?;
        }
        Ok(())
    });
    match r {
        Ok(()) => say("done"),
        Err(e) => say(&format!("no {}", format!("{e:#}").replace('\n', "\u{1}"))),
    }
    std::process::exit(0)
}
/// Ended whatever happens.
struct Ends(Child);
impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
const SERVICE: &str = "MTLCompilerService";
/// Compiles a source and these kernels of it, one at a time in this process.
pub fn compile(src: &str, kernels: &[String], limits: Limits) -> std::result::Result<Took, Refused> {
    static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = ONE.lock();
    let _p = perf::scope("gpu.compile_apart");
    let failed = |e: AnyError| Refused::Failed(format!("{e:#}"));
    let begun = sys::absolute_time();
    let start = Instant::now();
    let mut c = helper().map_err(failed)?;
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = Ends(c.spawn().map_err(|e| failed(anyhow!("{e}")))?);
    let (mut input, output) = match (child.0.stdin.take(), child.0.stdout.take()) {
        (Some(i), Some(o)) => (i, o),
        _ => return Err(failed(anyhow!("no pipes"))),
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    sys::spawn("pounce.shaders.said", sys::Qos::Utility, move || {
        for l in BufReader::new(output).lines().map_while(|l| l.ok()) {
            if let Some(i) = l.find(SAYS)
                && tx.send(l[i + SAYS.len()..].to_string()).is_err()
            {
                return;
            }
        }
    });
    let text = format!("{}\n{src}", kernels.join(" "));
    sys::spawn("pounce.shaders.told", sys::Qos::Utility, move || drop(input.write_all(text.as_bytes())));
    let pid = child.0.id() as i32;
    // its own compiler: the one that came about while it compiled something of ours
    let mut services: Vec<i32> = vec![];
    let mut before = Duration::ZERO;
    let mut ready = false;
    let taken = |services: &[i32]| -> Took {
        let mut t = Took::default();
        for u in services.iter().chain([&pid]).filter_map(|p| sys::process_use(*p)) {
            t.time += u.time;
            t.memory += u.memory
        }
        t
    };
    let mut most = Took::default();
    loop {
        let said = rx.recv_timeout(Duration::from_millis(10));
        if ready || services.is_empty() && said.is_err() {
            let mut t = taken(&services);
            t.time = t.time.saturating_sub(before);
            most = Took { time: most.time.max(t.time), memory: most.memory.max(t.memory) };
        }
        match said.as_deref() {
            Ok("ready") => {
                ready = true;
                let now = sys::absolute_time();
                services = sys::processes_of(SERVICE).into_iter().filter(|p| sys::process_use(*p).is_some_and(|u| (begun..=now).contains(&u.began))).collect();
                before = taken(&services).time;
                most = Took::default();
                continue;
            }
            Ok("done") => return Ok(most),
            Ok(s) => return Err(Refused::Compiler(s.strip_prefix("no ").unwrap_or(s).replace('\u{1}', "\n"))),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                let how = child.0.wait().map(|s| s.to_string()).unwrap_or_default();
                // (a test program that does not have the test)
                let hint = if HELPER.get().is_none() && !ready { ": a test program that reviews plug-ins has pn_gpu::shader_host!() in it" } else { "" };
                return Err(failed(anyhow!("the program that compiles ended ({how}){hint}")));
            }
            Err(_) => {}
        }
        if most.time > limits.time || start.elapsed() > limits.clock {
            return Err(Refused::Time(limits.time));
        }
        if most.memory > limits.memory {
            return Err(Refused::Memory(limits.memory));
        }
    }
}
