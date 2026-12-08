//! Native MCP server: protocol and transport layer. It knows nothing about video; `pn-commands` registers the tools.
//!
//! Speaks 2026-07-28 (stateless) and 2025-11-25 to 2024-11-05 (`initialize`) on every transport, chosen per message. The specification it follows is
//!  the numbers in comments are its sections.
//!
//! ```
//! use pn_mcp::*;
//! use serde_json::json;
//!
//! let reg = Registry::new();
//! reg.tool(
//!     Tool::new("clip_trim", "Trim one edge of a clip to a timeline position. The edit can be undone. Returns the new start and duration.")
//!         .title("Trim clip")
//!         .input(s::obj().prop("clip", s::id("Clip id like c12")).prop("edge", s::choice("Edge to move", &["in", "out"])).prop("time", s::string("Seconds (\"12.5\") or timecode")).req(&["clip", "edge", "time"]))
//!         .handler(|ctx, a| {
//!             ctx.progress(1.0, 2.0, "trimming");
//!             pn_base::ensure!(a["clip"] == "c12", "No clip {}. The clips are c12 and c13.", a["clip"]); // becomes an isError result
//!             Ok(json!({"clip": a["clip"], "start": a["time"]})) // or text, ToolOutput::image(bytes, "image/jpeg"), ctx.job(...)
//!         }),
//! );
//! let srv = Server::new(ServerInfo::new("pounce", "0.1.0"), &reg, Config::default());
//! srv.register_job_tools();
//! let client = TestClient::new(&srv); // in production: serve_stdio(&srv), UnixServer::start(&srv), HttpServer::start(&srv, ...), Shim::new(socket_path()).serve(&srv)
//! let r = client.call("clip_trim", json!({"clip": "c12", "edge": "IN", "time": 12.5})).unwrap();
//! assert_eq!(r.structured.unwrap(), json!({"clip": "c12", "start": "12.5"}));
//! assert!(client.call("clip_trim", json!({"clip": "c12", "edge": "in", "tiem": "1"})).unwrap().text().contains("Did you mean \"time\"?"));
//! ```
#![forbid(unsafe_code)]

mod call;
mod content;
mod ctx;
mod doc;
mod exec;
mod handlers;
mod http;
mod jobs;
mod line;
mod pattern;
mod peer;
mod proto;
mod registry;
mod remote;
pub mod s;
pub mod schema;
mod server;
mod shim;
pub mod testing;
mod util;
mod wire;

pub use content::{Body, Content, Data, ResourceBody, ToolOutput, file_uri};
pub use ctx::{Ask, CallCtx, Elicited};
pub use doc::registry_doc;
pub use http::{HttpConfig, HttpServer, load_token};
pub use jobs::{JobCtx, JobInfo, JobState, Jobs};
pub use line::{Known, UnixServer, serve_stdio, serve_stream, socket_path, take_stdout};
pub use proto::{Client, Config, Icon, Limits, Rev, ServerInfo, Transport};
pub use registry::{Change, CompleteFn, ListFn, Prompt, PromptArg, PromptOutput, ReadFn, Registry, Resource, Template, Tool, ToolFn, Vars};
pub use remote::{Device, Remote, RemoteConfig, Request, SCOPES, forget_kept, kept_devices};
pub use server::Server;
pub use shim::Shim;
pub use testing::TestClient;
pub use util::new_token;
pub use wire::{Id, RpcError};
