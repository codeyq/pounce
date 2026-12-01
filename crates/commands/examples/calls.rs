//! Runs commands one after the other on an empty project and shows what comes back: `calls FILE [DIR]`, one `{"tool": …, "args": {…}}` a line;
//! `$n.path` in arguments is a value of an earlier result. Pictures are written to DIR.
use pn_base::*;
use pn_commands::{App, Ctx};
use serde_json::{Value, json};

fn subst(v: &Value, res: &[Value]) -> Value {
    match v {
        Value::String(s) if s.starts_with('$') => {
            let mut it = s[1..].split('.');
            let mut cur = it.next().and_then(|n| n.parse::<usize>().ok()).and_then(|i| res.get(i)).cloned().unwrap_or(Value::Null);
            for k in it {
                cur = k.parse::<usize>().ok().and_then(|i| cur.get(i).cloned()).or_else(|| cur.get(k).cloned()).unwrap_or(Value::Null);
            }
            cur
        }
        Value::Array(a) => a.iter().map(|x| subst(x, res)).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), subst(x, res))).collect()),
        x => x.clone(),
    }
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(a.get(1).context("calls FILE [DIR]")?)?;
    let dir = std::path::PathBuf::from(a.get(2).map_or("target/scratch/calls", |s| s));
    std::fs::create_dir_all(&dir)?;
    let app = App::new(pn_engine::Engine::new());
    let ctx = Ctx { actor: "agent:calls", ..Ctx::none() };
    let mut res = vec![];
    for (i, l) in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("//")).enumerate() {
        let v: Value = serde_json::from_str(l).with_context(|| format!("line {i}: {l}"))?;
        let tool = v["tool"].as_str().unwrap_or("");
        let args = subst(&v["args"], &res);
        let t = std::time::Instant::now();
        let r = pn_gpu::autorelease(|| app.call(&ctx, tool, args.clone()));
        let ms = t.elapsed().as_millis();
        match r {
            Ok(o) => {
                println!("[{i}] {tool} {} — {ms} ms, {} bytes\n{:#}", args.to_string().chars().take(200).collect::<String>(), o.json.to_string().len(), o.json);
                for (k, m) in o.images.iter().enumerate() {
                    let f = dir.join(format!("{i}-{tool}-{k}.{}", m.mime.rsplit('/').next().unwrap_or("bin").replace("jpeg", "jpg")));
                    std::fs::write(&f, &m.bytes)?;
                    println!("    picture {} ({})", f.display(), m.label);
                }
                res.push(o.json);
            }
            Err(e) => {
                println!("[{i}] {tool} {args} — FAILED after {ms} ms: {e:#}");
                res.push(json!(null));
            }
        }
    }
    app.engine.shutdown(false);
    Ok(())
}
