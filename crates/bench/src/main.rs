//! pn-bench: measures every performance promise of Pounce, compares runs, checks budgets and writes docs/perf.
#![deny(unsafe_code)]
// a build without some product crates leaves the helpers of their suites unused
#![cfg_attr(not(feature = "full"), allow(dead_code))]
mod alloc;
mod budget;
mod compare;
mod encoder;
mod fixtures;
mod harness;
mod report;
mod result;
#[cfg(feature = "model")]
mod scene;
mod stats;
mod suites;
mod sys;
mod telemetry;

use harness::*;
use pn_base::*;
use result::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use telemetry::{Telemetry, workspace_root};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

const HELP: &str = "bench — performance measurement for Pounce

  bench run [FILTER] [--full] [--speed quick|normal|thorough] [--rounds N] [--soak SECS] [--long] [--out FILE] [--json]
            [--patient SECS] [--sites] [--for SECS] [--expect COMMIT|TREE]
        measure. Without a filter and without --full: the key promises, in less than 90 s.
        FILTER: comma separated ids, prefixes (gpu.) or patterns (format.*.seek). --patient waits up to so long in
        total for calm moments (blocks nobody) and repeats disturbed benchmarks. --sites shows where the code allocates, --for keeps each
        benchmark running that long (tools/perf/prof). --expect refuses a binary that does not contain that commit or tree.
  bench ab BIN_A BIN_B [BIN_C ...] FILTER [--rounds N] [--speed S] [--save DIR]
        alternate two builds (or more) in the same minutes and judge the last against each before it: the way to judge an optimization.
        --save keeps the pooled rounds of each as DIR/1.json, DIR/2.json, ... in the order given
  bench compare A.json B.json [--all] [--force]
  bench check [FILE] [--verbose] [--require-all]
        compare with docs/perf/budgets.json; exit code 1 = violated, 2 = over but disturbed, 3 = results missing
  bench report [FILE]
        write docs/perf/README.md and add the results to docs/perf/history
  bench list [FILTER]
  bench fixtures [list|make|remove] [FILTER]
  bench env
        machine, temperature, load

Results are merged into target/perf/latest.json, which check and report read by default.
";
struct Args {
    pos: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}
impl Args {
    fn parse(a: impl Iterator<Item = String>) -> Args {
        const VALUED: &[&str] = &["speed", "rounds", "soak", "out", "budgets", "for", "patient", "save"];
        let mut r = Args { pos: vec![], flags: vec![] };
        let mut a = a.peekable();
        while let Some(x) = a.next() {
            match x.strip_prefix("--") {
                Some(k) if VALUED.contains(&k) => r.flags.push((k.into(), a.next())),
                Some(k) => r.flags.push((k.into(), None)),
                None => r.pos.push(x),
            }
        }
        r
    }
    fn has(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f.0 == k)
    }
    fn val(&self, k: &str) -> Option<&str> {
        self.flags.iter().find(|f| f.0 == k).and_then(|f| f.1.as_deref())
    }
    fn num(&self, k: &str, default: f64) -> Result<f64> {
        self.val(k).map_or(Ok(default), |v| v.parse().with_context(|| format!("--{k} needs a number, not '{v}'")))
    }
    fn pos(&self, i: usize) -> Option<&str> {
        self.pos.get(i).map(String::as_str)
    }
}
/// Renders have left the hardware encoder before this process ends (docs/WORKING.md).
fn settle() {
    #[cfg(feature = "engine")]
    pn_engine::shutdown_all(false);
}
fn main() {
    pn_base::sys::on_terminate(|sig| {
        settle();
        std::process::exit(128 + sig)
    });
    log_stderr_level(3);
    let a = Args::parse(std::env::args().skip(1));
    let r = match a.pos(0) {
        Some("run") => encoder::prepare().and_then(|()| run(&a)),
        Some("ab") => encoder::prepare().and_then(|()| ab(&a)),
        Some("compare") => cmp(&a),
        Some("check") => check(&a),
        Some("report") => report::write(a.pos(1).map(Path::new)).map(|_| 0),
        Some("list") => list(&a),
        Some("fixtures") => {
            encoder::prepare().and_then(|()| fixtures::command(a.pos(1).unwrap_or("list"), a.pos(2).unwrap_or("")).map(|_| 0))
        }
        Some("env") => env(),
        _ => {
            print!("{HELP}");
            Ok(2)
        }
    };
    match r {
        Ok(code) => {
            settle();
            std::process::exit(code)
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            settle();
            std::process::exit(4)
        }
    }
}
fn selected(filter: &str, id: &str) -> bool {
    filter.is_empty()
        || filter
            .split(',')
            .any(|f| if f.contains('*') { budget::matches(f, id) } else { id.starts_with(f) || id.contains(&format!(".{f}")) })
}
fn opts(a: &Args) -> Result<Opts> {
    let speed = match a.val("speed").unwrap_or(if a.has("full") { "normal" } else { "quick" }) {
        "quick" => Speed::Quick,
        "normal" => Speed::Normal,
        "thorough" => Speed::Thorough,
        s => bail!("--speed is quick, normal or thorough, not '{s}'"),
    };
    let soak = Duration::from_secs_f64(a.num("soak", if a.has("full") { 60.0 } else { 20.0 })?);
    let hold = a.val("for").map(|_| a.num("for", 5.0).map(Duration::from_secs_f64)).transpose()?;
    Ok(Opts { speed, soak: if a.has("long") { soak } else { soak.min(MAX_SOAK) }, sites: a.has("sites"), hold })
}
fn run(a: &Args) -> Result<i32> {
    ensure!(a.pos.len() <= 2, "one filter, separated by commas");
    let filter = a.pos(1).unwrap_or("");
    let rounds = a.num("rounds", 1.0)? as usize;
    let cases: Vec<Case> = suites::all()
        .cases
        .into_iter()
        .filter(|c| selected(filter, &c.id) && (a.has("full") || !filter.is_empty() || c.tier == Tier::Key))
        .collect();
    ensure!(!cases.is_empty(), "no benchmark matches '{filter}' (bench list)");
    // long runs stop when the chip gets too hot, and the hardware encoder is used by one process at a time; with --unguarded the benchmarks
    // that encode are left out
    let encodes = cases.iter().any(|c| c.encodes) && !encoder::forbidden();
    if (a.has("full") || encodes) && std::env::var_os("POUNCE_GUARD").is_none() && !a.has("unguarded") {
        return guarded();
    }
    if rounds > 1 {
        return run_rounds(a, rounds);
    }
    if cfg!(debug_assertions) {
        eprintln!("warning: this is a debug build; its numbers say nothing about the product")
    }
    let telemetry = match Telemetry::start(250) {
        Ok(t) => Some(Arc::new(t)),
        Err(e) => {
            eprintln!("warning: no temperature and load readings: {e:#}");
            None
        }
    };
    let mut res = Results::new();
    let runner = Runner {
        opts: opts(a)?,
        telemetry: telemetry.clone(),
        source: res.build.source.clone(),
        last_heavy: Default::default(),
        patience: Duration::from_secs_f64(a.num("patient", 0.0)?).into(),
        // the key tier stays below 90 s on a warm machine too
        rest_left: Duration::from_secs(if a.has("full") { 600 } else { 20 }).into(),
    };
    if let Some(want) = a.val("expect").map(String::from).or_else(|| std::env::var("POUNCE_BENCH_EXPECT").ok()) {
        let (commit, source) = (&res.build.commit, &res.build.source);
        // a commit with uncommitted changes is not that commit
        let is = commit == &want || (!commit.ends_with("+changes") && commit.starts_with(&want)) || env!("PN_TREE").starts_with(&want);
        ensure!(is, "this binary contains commit {commit}, tree {source} (built from {}), not {want}", env!("PN_ROOT"));
    }
    eprintln!("{}\ncontains commit {}, tree {} {}, {} benchmarks", res.machine.line(), res.build.commit, res.build.source, res.build.profile, cases.len());
    let t0 = Instant::now();
    for c in &cases {
        let mut r = runner.run(c);
        // with patience left a disturbed measurement gets another chance
        if !r.flags.is_empty() && !runner.patience.get().is_zero() {
            let again = runner.run(c);
            if again.disturbance() < r.disturbance() {
                r = again
            }
        }
        eprintln!("{}", line(&r));
        for (n, bytes, site) in alloc::sites().into_iter().take(16) {
            eprintln!("    {n:>5} allocations {:>9}  {site}", human(Kind::Bytes, bytes as f64))
        }
        res.records.push(r);
    }
    let flagged = res.records.iter().filter(|r| !r.flags.is_empty()).count();
    eprintln!("{} benchmarks in {:.0} s, {flagged} disturbed", res.records.len(), t0.elapsed().as_secs_f64());
    finish(a, res)
}
fn finish(a: &Args, res: Results) -> Result<i32> {
    if let Some(p) = a.val("out") {
        res.save(Path::new(p))?;
    }
    if a.has("json") {
        println!("{}", serde_json::to_string(&res)?);
    }
    let failed = res.records.iter().filter(|r| matches!(r.status, Status::Failed(_))).count();
    if !a.has("no-store") {
        let p = store_path();
        let mut all =
            Results::load(&p).ok().filter(|o| o.machine.key == res.machine.key && o.build.profile == res.build.profile).unwrap_or_default();
        all.merge(res);
        all.save(&p)?;
    }
    Ok(if failed > 0 { 5 } else { 0 })
}
/// Fresh processes: address layout, caches and clocks differ between them as they do between launches of the product.
fn run_rounds(a: &Args, rounds: usize) -> Result<i32> {
    let exe = std::env::current_exe()?;
    let mut runs = vec![];
    for k in 0..rounds {
        eprintln!("round {} of {rounds}", k + 1);
        runs.push(child(&exe, &pass_through(a))?);
    }
    finish(a, pool(runs)?)
}
fn pass_through(a: &Args) -> Vec<String> {
    let mut v = vec!["run".to_string()];
    v.extend(a.pos(1).map(String::from));
    for (k, x) in &a.flags {
        if !matches!(k.as_str(), "rounds" | "out" | "json") {
            v.push(format!("--{k}"));
            v.extend(x.clone());
        }
    }
    v
}
fn child(exe: &Path, args: &[String]) -> Result<Results> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = workspace_root().join("target/perf");
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("round-{}-{}.json", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let st = Command::new(exe).args(args).arg("--out").arg(&out).args(["--no-store", "--unguarded"]).status()?;
    let r = Results::load(&out);
    let _ = std::fs::remove_file(&out);
    r.with_context(|| format!("round failed ({st})"))
}
/// Pools the rounds of one build: samples together, medians of rounds kept apart.
fn pool(runs: Vec<Results>) -> Result<Results> {
    let mut out = runs.last().cloned().context("no rounds")?;
    for rec in &mut out.records {
        let same: Vec<&Record> = runs.iter().filter_map(|r| r.get(&rec.id)).filter(|r| r.ok()).collect();
        for (name, m) in &mut rec.metrics {
            let ms: Vec<Metric> = same.iter().filter_map(|r| r.metrics.get(name).cloned()).collect();
            if ms.len() > 1 {
                *m = Metric::pool(&ms)
            }
        }
        // disturbed only when every round was
        if same.iter().any(|r| r.flags.is_empty()) {
            rec.flags.clear()
        }
    }
    Ok(out)
}
fn ab(a: &Args) -> Result<i32> {
    ensure!(a.pos.len() >= 4, "bench ab BIN_A BIN_B [BIN_C ...] FILTER");
    let (bins, filter) = (&a.pos[1..a.pos.len() - 1], &a.pos[a.pos.len() - 1]);
    let rounds = a.num("rounds", 5.0)? as usize;
    let mut args = vec!["run".to_string(), filter.to_string(), "--speed".into(), a.val("speed").unwrap_or("quick").into()];
    if let Some(s) = a.val("soak") {
        args.extend(["--soak".into(), s.into()])
    }
    let mut runs: Vec<Vec<Results>> = bins.iter().map(|_| vec![]).collect();
    for k in 0..rounds {
        // ABBA order cancels drift of temperature and load; with more builds each begins in turn
        let mut order: Vec<usize> = (0..bins.len()).collect();
        order.rotate_left((k / 2) % bins.len());
        if k % 2 == 1 {
            order.reverse()
        }
        for i in order {
            runs[i].push(child(Path::new(&bins[i]), &args)?);
        }
        eprintln!("round {} of {rounds} done", k + 1);
    }
    let pooled = runs.into_iter().map(pool).collect::<Result<Vec<_>>>()?;
    if let Some(dir) = a.val("save") {
        std::fs::create_dir_all(dir)?;
        for (i, r) in pooled.iter().enumerate() {
            r.save(&Path::new(dir).join(format!("{}.json", i + 1)))?;
        }
    }
    // the last is judged against each before it
    let (last, before) = pooled.split_last().context("no builds")?;
    let mut worse = 0;
    for (i, b) in before.iter().enumerate() {
        if bins.len() > 2 {
            println!("\n{} against {}", bins[bins.len() - 1], bins[i]);
        }
        worse += compare::print(b, last, false, a.has("all"))?;
    }
    Ok((worse > 0) as i32)
}
fn cmp(a: &Args) -> Result<i32> {
    let (Some(x), Some(y)) = (a.pos(1), a.pos(2)) else { bail!("bench compare A.json B.json") };
    let worse = compare::print(&Results::load(Path::new(x))?, &Results::load(Path::new(y))?, a.has("force"), a.has("all"))?;
    Ok((worse > 0) as i32)
}
fn check(a: &Args) -> Result<i32> {
    let res = Results::load(&a.pos(1).map(PathBuf::from).unwrap_or_else(store_path))?;
    let b = budget::Budgets::load(&a.val("budgets").map(PathBuf::from).unwrap_or_else(budget::path))?;
    if res.machine.chip != b.reference {
        eprintln!("warning: the budgets are meant for {}, these results are from {}", b.reference, res.machine.line())
    }
    Ok(budget::print(&budget::check(&b, &res), a.has("verbose"), a.has("require-all")))
}
fn list(a: &Args) -> Result<i32> {
    let f = a.pos(1).unwrap_or("");
    for c in suites::all().cases.iter().filter(|c| selected(f, &c.id)) {
        println!("{} {:<46} {}", if c.tier == Tier::Key { "*" } else { " " }, c.id, c.about)
    }
    println!("* key tier (bench run); features built in: {}", features().join(" "));
    Ok(0)
}
fn env() -> Result<i32> {
    let m = Machine::this();
    let b = result::Build::this();
    println!("contains commit {}, tree {}, built from {}", b.commit, env!("PN_TREE"), env!("PN_ROOT"));
    println!("{}\nmachine key {}  CPU counters {}", m.line(), m.key, if sys::counters_available() { "available" } else { "NOT available" });
    let t = Telemetry::start(250)?;
    std::thread::sleep(Duration::from_millis(600));
    println!("{}", serde_json::to_string_pretty(&t.last())?);
    Ok(0)
}
/// Runs the same command under the temperature guard.
fn guarded() -> Result<i32> {
    use std::os::unix::process::CommandExt;
    let g = workspace_root().join("tools/perf/guard");
    let e = Command::new(&g).args(["bench", "--"]).arg(std::env::current_exe()?).args(std::env::args().skip(1)).exec();
    Err(e).with_context(|| format!("cannot run {} (--unguarded skips it)", g.display()))
}
/// One line of progress.
fn line(r: &Record) -> String {
    let mut s = format!("{:<46} ", r.id);
    if !r.ok() {
        return s + r.status.name() + "  " + r.status.reason();
    }
    for (n, m) in report::headline(r).into_iter().take(4) {
        s += &format!("{n} {}", human(m.kind, m.s.median));
        if m.s.n > 1 && matches!(m.kind, Kind::Wall | Kind::Gpu) {
            s += &format!(" (min {}, p95 {})", human(m.kind, m.s.min), human(m.kind, m.s.p95))
        }
        s += "  ";
    }
    if r.env.die_max_c > 0.0 {
        s += &format!("[{:.0} °C]", r.env.die_max_c)
    }
    if !r.flags.is_empty() {
        s += &format!(" ! {}", r.flags.join(", "))
    }
    s
}
