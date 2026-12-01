//! What runs on the worker pool: tool calls, reads, prompts, completion.

use crate::call::{Call, Obj};
use crate::content::{ToolOutput, tool_result};
use crate::ctx::{CallCtx, NeedInput};
use crate::peer::not_found;
use crate::registry::{DEFAULT_WAIT_MS, Tables, Vars};
use crate::schema;
use crate::server::Core;
use crate::wire::RpcError;
use pn_base::{Result, loge, logw};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Instant;

pub(crate) fn perform(core: &Arc<Core>, t: &Tables, call: &Arc<Call>, params: Obj) -> Result<Obj, RpcError> {
    let none = Value::Null;
    let args = params.get("arguments").unwrap_or(&none);
    let subject = json!([params.get("name"), params.get("uri"), args]);
    let ctx = CallCtx::new(core, call, &subject, &params)?;
    let rev = call.client.rev;
    let r = match call.method.as_str() {
        "tools/call" => return call_tool(ctx, t, &params),
        "prompts/get" => get_prompt(&ctx, t, &params),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            let (read, vars) = t.resource(uri).ok_or_else(|| not_found(uri, rev))?;
            match read(&ctx, uri, &vars) {
                Ok(c) if c.is_empty() => return Err(not_found(uri, rev)),
                Ok(c) => Ok(Map::from_iter([("contents".to_string(), c.iter().map(|c| c.to_json()).collect())])),
                Err(e) => Err(e),
            }
        }
        "resources/list" => {
            let mut all: Vec<Value> = t.resources.values().map(|r| r.to_json(rev)).collect();
            for l in t.templates.values().filter_map(|t| t.list.as_ref()) {
                all.extend(l(&ctx).map_err(internal)?.iter().map(|r| r.to_json(rev)));
            }
            return match call.peer.page("resources", all, &params)? {
                Value::Object(m) => Ok(m),
                _ => Ok(Map::new()),
            };
        }
        _ => return complete(&ctx, t, &params),
    };
    r.or_else(|e| if e.is::<NeedInput>() { Ok(ctx.input_required()) } else { Err(e.downcast::<RpcError>().unwrap_or_else(internal)) })
}
fn internal(e: impl std::fmt::Display) -> RpcError {
    loge!("mcp", "{e:#}");
    RpcError::internal(format!("{e}"))
}
fn call_tool(mut ctx: CallCtx, t: &Tables, params: &Obj) -> Result<Obj, RpcError> {
    let (core, client) = (ctx.core.clone(), ctx.call.client.clone());
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let Some(tool) = t.tool(name).cloned() else {
        // a command that is not listed is a mistake of the model, which reads results, not protocol errors
        return match (core.cfg.elsewhere)(name) {
            Some((true, how)) => Ok(tool_result(ToolOutput::error(how), &crate::registry::Tool::new(name, ""), &client, &core.cfg)),
            how => Err(RpcError::params(format!("Unknown tool: {name}{}", how.map(|h| format!(". {}", h.1)).unwrap_or_default()))),
        };
    };
    ctx.tool = Some(tool.clone());
    let mut args = params.get("arguments").filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
    (core.cfg.prepare)(name, &mut args);
    let problems = schema::coerce(&tool.input, &mut args);
    if !problems.is_empty() {
        return Ok(tool_result(ToolOutput::error(schema::explain(name, &problems)), &tool, &client, &core.cfg));
    }
    ctx.wait_ms = DEFAULT_WAIT_MS;
    if tool.long_running {
        ctx.wait_ms = args.as_object_mut().and_then(|m| m.shift_remove("wait_ms")).and_then(|v| v.as_u64()).unwrap_or(0);
    }
    let start = Instant::now();
    let out = (tool.handler)(&ctx, args);
    if tool.timeout_hint.is_some_and(|h| start.elapsed() > h) {
        logw!("mcp", "{name} took {:.1} s, longer than its hint", start.elapsed().as_secs_f32());
    }
    let out = match out {
        Ok(o) => o,
        Err(e) if e.is::<NeedInput>() => return Ok(ctx.input_required()),
        Err(e) => match e.downcast::<RpcError>() {
            Ok(e) => return Err(e),
            Err(e) => ToolOutput::error(format!("{e:#}")),
        },
    };
    if let Some(id) = &out.task {
        let mut m = core.jobs.task(id, false, |_, _| Value::Null).ok_or_else(|| RpcError::internal("The job disappeared"))?;
        m.insert("resultType".into(), json!("task"));
        return Ok(m);
    }
    Ok(tool_result(out, &tool, &client, &core.cfg))
}
fn get_prompt(ctx: &CallCtx, t: &Tables, params: &Obj) -> Result<Obj> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let p = t.prompts.get(name).ok_or_else(|| RpcError::params(format!("Unknown prompt: {name}")))?;
    let given = params.get("arguments").and_then(Value::as_object).cloned().unwrap_or_default();
    let text = |v: Value| if let Value::String(s) = v { s } else { v.to_string() };
    let args: Vars = given.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, text(v))).collect();
    if let Some(a) = p.args.iter().find(|a| a.required && !args.contains_key(&a.name)) {
        return Err(RpcError::params(format!("Missing required argument {}: {}", a.name, a.description)).into());
    }
    let out = (p.get)(ctx, &args)?;
    let messages: Vec<Value> = out.messages.iter().map(|(role, c)| json!({"role": role, "content": c.to_json(ctx.rev())})).collect();
    let mut m = Map::new();
    let d = if out.description.is_empty() { &p.description } else { &out.description };
    if !d.is_empty() {
        m.insert("description".into(), json!(d));
    }
    m.insert("messages".into(), messages.into());
    Ok(m)
}
fn complete(ctx: &CallCtx, t: &Tables, params: &Obj) -> Result<Obj, RpcError> {
    let null = Value::Null;
    let (r, arg) = (params.get("ref").unwrap_or(&null), params.get("argument").unwrap_or(&null));
    let (Some(name), Some(value)) = (arg["name"].as_str(), arg["value"].as_str()) else {
        return Err(RpcError::params("Invalid params: argument needs name and value"));
    };
    let f = match (r["type"].as_str(), r["name"].as_str(), r["uri"].as_str()) {
        (Some("ref/prompt"), Some(n), _) => {
            let p = t.prompts.get(n).ok_or_else(|| RpcError::params(format!("Unknown prompt: {n}")))?;
            p.args.iter().find(|a| a.name == name).ok_or_else(|| RpcError::params(format!("Unknown argument: {name}")))?.complete.clone()
        }
        (Some("ref/resource"), _, Some(u)) => {
            let x = t.templates.get(u).ok_or_else(|| RpcError::params(format!("Unknown resource template: {u}")))?;
            if !x.vars().iter().any(|v| v == name) {
                return Err(RpcError::params(format!("Unknown argument: {name}")));
            }
            x.complete.get(name).cloned()
        }
        _ => return Err(RpcError::params("Invalid params: ref must be ref/prompt with name or ref/resource with uri")),
    };
    let known: Vars = params
        .get("context")
        .and_then(|c| c["arguments"].as_object())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect();
    let mut values = f.map_or(Ok(vec![]), |f| f(ctx, value, &known)).map_err(internal)?;
    let total = values.len();
    values.truncate(100);
    let body = json!({"values": values, "total": total, "hasMore": total > 100});
    Ok(Map::from_iter([("completion".to_string(), body)]))
}
