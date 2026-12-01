//! MCP protocol layer: what a call costs between an agent and the command behind it.
use crate::harness::*;
use pn_base::*;
use pn_mcp::testing::Setup;
use pn_mcp::*;
use serde_json::{Value, json};

/// A server with a handful of tools and 60 fillers of realistic size.
fn server() -> Server {
    let reg = Registry::new();
    reg.tool(Tool::new("ping", "Answers at once.").input(s::obj()).read_only().handler(|_, _| Ok(json!({"ok": true}))));
    reg.tool(
        Tool::new("echo", "Returns its argument.")
            .input(s::obj().prop("text", s::string("Text")))
            .read_only()
            .handler(|_, a| Ok(json!({"text": a["text"]}))),
    );
    reg.tool(Tool::new("image", "Returns a picture of 400 kB.").input(s::obj()).read_only().handler(|_, _| {
        let px: Vec<u8> = (0..400_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        Ok(ToolOutput::image(px, "image/jpeg"))
    }));
    for i in 0..60 {
        let d = "Render images so that you can look at the result. One of several operations with their arguments; times are seconds, frames or timecode. Returns the picture and what it shows.";
        reg.tool(
            Tool::new(format!("filler_{i}"), d)
                .input(
                    s::obj()
                        .prop("at", s::string("Time"))
                        .prop("clip", s::string("Clip"))
                        .prop("width", s::int("Width").range(16, 4096))
                        .prop("stats", s::boolean("Add levels")),
                )
                .read_only()
                .handler(|_, _| Ok(json!({}))),
        );
    }
    Server::new(ServerInfo::new("bench", "1"), &reg, Config::default())
}
fn call(c: &TestClient, tool: &str, args: Value) -> Result<CallBytes> {
    let r = c.call(tool, args).map_err(|e| anyhow!("{tool}: {}", e.message))?;
    ensure!(!r.is_error, "{tool}: {}", r.text());
    Ok(r.content.len())
}
type CallBytes = usize;
pub fn add(s: &mut Suite) {
    for (id, about, setup) in
        [("mcp.call", "smallest call, socket, 2026-07-28", true), ("mcp.call.legacy", "smallest call, socket, 2025-11-25", false)]
    {
        s.add(Weight::Cpu, id, about, move |c| {
            let srv = server();
            let cl = TestClient::with(&srv, if setup { Setup::modern() } else { Setup::legacy() });
            for _ in 0..50 {
                call(&cl, "ping", json!({}))?;
            }
            c.events("", c.scaled(400), |_| call(&cl, "ping", json!({})).map(|_| ()))?;
            srv.shutdown();
            Ok(())
        });
        if setup {
            s.key()
        }
    }
    s.add(Weight::Cpu, "mcp.call.40kb", "40 kB of arguments and reply", |c| {
        let srv = server();
        let cl = TestClient::new(&srv);
        let text = "timeline ".repeat(4_400);
        c.events("", c.scaled(120), |_| call(&cl, "echo", json!({"text": text})).map(|_| ()))?;
        srv.shutdown();
        Ok(())
    });
    s.add(Weight::Cpu, "mcp.call.image", "reply with a 400 kB picture (base64)", |c| {
        let srv = server();
        let cl = TestClient::new(&srv);
        c.events("", c.scaled(80), |_| call(&cl, "image", json!({})).map(|_| ()))?;
        srv.shutdown();
        Ok(())
    });
    s.add(Weight::Cpu, "mcp.list", "tools/list with 63 tools", |c| {
        let srv = server();
        let cl = TestClient::new(&srv);
        c.events("", c.scaled(120), |_| cl.request("tools/list", json!({})).map(|_| ()).map_err(|e| anyhow!("{}", e.message)))?;
        srv.shutdown();
        Ok(())
    });
    s.add(Weight::Cpu, "mcp.connect", "connect and discover", |c| {
        let srv = server();
        c.events("", c.scaled(40), |_| {
            let cl = TestClient::new(&srv);
            ensure!(!cl.greeting.is_null(), "no greeting");
            Ok(())
        })?;
        srv.shutdown();
        Ok(())
    });
    s.add(Weight::Cpu, "mcp.http", "smallest call over HTTP, one connection per request", |c| {
        let srv = server();
        let h =
            HttpServer::start(&srv, HttpConfig { addr: ([127, 0, 0, 1], 0).into(), token: Some("bench".into()), ..HttpConfig::default() })?;
        let cl = TestClient::http(h.addr(), Some("bench"), Setup::modern())?;
        for _ in 0..10 {
            call(&cl, "ping", json!({}))?;
        }
        c.events("", c.scaled(150), |_| call(&cl, "ping", json!({})).map(|_| ()))?;
        srv.shutdown();
        Ok(())
    });
    s.add(Weight::Cpu, "mcp.concurrent", "200 calls in flight at once on one connection, per call", |c| {
        let srv = server();
        let cl = TestClient::new(&srv);
        let n = 200;
        let mut v = vec![];
        for _ in 0..c.scaled(12) {
            let t = std::time::Instant::now();
            let p: Vec<_> = (0..n).map(|_| cl.call_start("ping", json!({}))).collect();
            for x in p {
                ensure!(x.wait(std::time::Duration::from_secs(10)).is_some(), "a call got no answer");
            }
            v.push(t.elapsed().as_nanos() as f64 / n as f64);
        }
        c.metric("wall", crate::result::Kind::Wall, &v);
        srv.shutdown();
        Ok(())
    });
    s.pending(
        "mcp.pounce.frame_get",
        "frame_get through `pounce mcp` on stdio, cold and warm",
        "`pounce mcp` is not implemented yet; then spawn it with TestClient::spawn and time frame_get, timeline_get and param_set",
    );
}
