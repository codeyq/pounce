//! The hardware video encoder is one per machine, and several processes on it have panicked the kernel (docs/WORKING.md): benchmarks that
//! encode run one at a time, under tools/perf/guard, with the machine-wide encoder lock, and are never abandoned half way.
use crate::telemetry::workspace_root;
use pn_base::*;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Instant;

/// Names the lock file; the product takes turns on it while it encodes.
const LOCK: &str = "POUNCE_ENCODER_LOCK";
/// Set by profilers, which end the process they watch.
const FORBIDDEN: &str = "POUNCE_BENCH_NO_ENCODE";
static STUCK: AtomicBool = AtomicBool::new(false);

fn judge(guard: &str, lock: &str, forbidden: bool, stuck: bool) -> Option<&'static str> {
    if stuck {
        Some("an encode of this run got stuck; no further encodes")
    } else if forbidden {
        Some("encodes, and a profiler would end it half way")
    } else if lock.is_empty() {
        Some("encodes, and POUNCE_ENCODER_LOCK is not set")
    } else if !matches!(guard, "run" | "bench") {
        Some("encodes: only under tools/perf/guard run or bench")
    } else {
        None
    }
}
/// Why this process must not encode now.
pub fn refusal() -> Option<&'static str> {
    let var = |k| std::env::var(k).unwrap_or_default();
    judge(&var("POUNCE_GUARD"), &var(LOCK), forbidden(), STUCK.load(Relaxed))
}
pub fn forbidden() -> bool {
    std::env::var_os(FORBIDDEN).is_some_and(|v| !v.is_empty())
}
/// No more encodes in this run.
pub fn mark_stuck() {
    STUCK.store(true, Relaxed)
}
/// What every measuring process runs with: turns on the encoder and a library of its own (cargo sets both), and the silent audio device,
/// because picture follows sound and a hanging audio server would stop it. A process without starts itself again with it.
pub fn prepare() -> Result<()> {
    use std::os::unix::process::CommandExt;
    let root = workspace_root();
    let want = [
        (LOCK, root.join("target/tools/encoder.lock")),
        ("POUNCE_HOME", root.join("target/scratch/perf/home")),
        ("POUNCE_AUDIO", "null".into()),
    ];
    let missing: Vec<_> = want.iter().filter(|(k, _)| std::env::var_os(k).is_none_or(|v| v.is_empty())).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.args(std::env::args_os().skip(1)).envs(missing.into_iter().map(|(k, v)| (*k, v)));
    Err(c.exec()).context("cannot restart with the environment of a measurement")
}
/// The turn on the encoder, for encoders that do not take it themselves (ffmpeg); held until it is dropped.
pub fn turn() -> Result<std::fs::File> {
    let path = std::env::var(LOCK).context("POUNCE_ENCODER_LOCK is not set")?;
    let f = std::fs::File::options().create(true).append(true).open(&path).with_context(|| format!("cannot open {path}"))?;
    f.lock()?;
    Ok(f)
}
/// Waits until no other process encodes, so that the wait is not measured; seconds. The product takes the turn itself right after.
pub fn wait_turn() -> Result<f64> {
    let t0 = Instant::now();
    turn()?;
    Ok(t0.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encodes_only_guarded_locked_and_unwatched() {
        for g in ["run", "bench"] {
            assert_eq!(judge(g, "/lock", false, false), None);
            assert!(judge(g, "", false, false).is_some());
            assert!(judge(g, "/lock", true, false).is_some());
            assert!(judge(g, "/lock", false, true).is_some());
        }
        for g in ["", "cpu"] {
            assert!(judge(g, "/lock", false, false).is_some());
        }
    }
}
