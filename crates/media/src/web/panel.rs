//! Panels of others: a folder with a manifest (`pounce-panel.json`: name, permissions of tools and scopes, an HTML entry), drawn by the helper in a
//! page of its own, sandboxed like graphics. Its page calls commands through `pounce.call` (bridge.js); what is allowed is decided by whoever holds
//! the session (pn-commands), never here.
use super::{OWN, link};
use pn_base::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MANIFEST: &str = "pounce-panel.json";
pub const BRIDGE: &str = include_str!("bridge.js");
/// The scopes that a panel may ask for (those of mcp-permissions).
pub const SCOPES: [&str; 5] = ["read", "edit", "render", "files", "delete"];

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    /// The page, inside the folder.
    pub entry: String,
    /// Tools that it may call, by name; "*" is not a name.
    pub tools: Vec<String>,
    pub scopes: Vec<String>,
    pub version: String,
}
impl Manifest {
    pub fn parse(text: &[u8], files: &BTreeMap<String, Vec<u8>>) -> Result<Manifest> {
        let m: Value = serde_json::from_slice(text).context("pounce-panel.json is no JSON")?;
        let name = m["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).context("pounce-panel.json names no panel (name)")?.to_string();
        ensure!(name.chars().count() <= 60 && !name.contains(['/', ':', '\\']) && !name.starts_with('.'), "'{name}' cannot be the name of a panel: up to 60 characters, without / : \\");
        // (it is the name of an agent, and what the person reads: in one line, without letters that hide or turn it)
        ensure!(pn_base::plain::name(&name, 60) == name, "'{}' cannot be the name of a panel: it has letters that are not seen", pn_base::plain::line(&name));
        let entry = m["entry"].as_str().context("pounce-panel.json names no page (entry)")?.to_string();
        ensure!(!entry.split('/').any(|p| p == ".." || p.is_empty()) && files.contains_key(&entry), "the page {entry} is not in the panel's folder");
        ensure!(entry.ends_with(".html") || entry.ends_with(".htm"), "the page {entry} is no HTML");
        let list = |k: &str| -> Result<Vec<String>> {
            let v = &m["permissions"][k];
            if v.is_null() {
                return Ok(vec![]);
            }
            let a = v.as_array().with_context(|| format!("permissions.{k} is a list of names"))?;
            a.iter().map(|x| x.as_str().map(str::to_string).with_context(|| format!("permissions.{k} is a list of names"))).collect()
        };
        let tools = list("tools")?;
        ensure!(!tools.iter().any(|t| t.contains('*')), "permissions.tools names tools one by one: '*' is no name");
        let scopes = list("scopes")?;
        if let Some(s) = scopes.iter().find(|s| !SCOPES.contains(&s.as_str())) {
            bail!("permissions.scopes: '{s}' is none of {}", SCOPES.join(", "))
        }
        Ok(Manifest { name, entry, tools, scopes, version: m["version"].as_str().unwrap_or("").to_string() })
    }
}
/// A panel's folder as it was read: manifest and files.
#[derive(Clone, Debug)]
pub struct Folder {
    pub manifest: Manifest,
    pub files: BTreeMap<String, Vec<u8>>,
    pub mark: String,
}
impl Folder {
    pub fn read(dir: &Path) -> Result<Folder> {
        ensure!(dir.is_dir(), "{} is no folder of a panel", dir.display());
        let (files, _) = super::ograf::files_of(dir)?;
        let text = files.get(MANIFEST).with_context(|| format!("{} has no pounce-panel.json, so it is no folder of a panel", dir.display()))?;
        let manifest = Manifest::parse(text, &files)?;
        let mark = super::ograf::mark_of(&files);
        Ok(Folder { manifest, files, mark })
    }
}
/// Where installed panels are, each in a folder of its name.
pub fn library() -> PathBuf {
    pn_base::support_dir().join("Panels")
}
/// Pixels of a page of `size` points on a display of `scale` pixels a point (what `snap` gives).
pub fn pixels(size: [u32; 2], scale: f64) -> [u32; 2] {
    size.map(|n| ((n as f64 * scale).round() as u32).max(1))
}
/// A page of a panel in a helper of its own.
pub struct Session {
    link: link::Link,
    /// Its size in points (CSS pixels: it is laid out at it).
    pub size: [u32; 2],
    /// Pixels a point of the display that it is shown on: it is drawn at them, sharp on a display of two pixels a point.
    pub scale: f64,
    pub name: String,
}
const VIEW: u64 = 1;
/// The scales of displays that a page is drawn at.
const SCALES: std::ops::RangeInclusive<f64> = 0.5..=4.0;
impl Session {
    /// Its page at `size` points, drawn at `scale` pixels a point (that of the window's display). What the page calls while it loads is
    /// answered by `on_call`, as everything that it calls later.
    pub fn open(f: &Folder, size: [u32; 2], scale: f64, on_call: link::OnCall) -> Result<Session> {
        ensure!(scale.is_finite() && SCALES.contains(&scale), "a panel is drawn at 0.5 to 4 pixels a point, not {scale}");
        let mut link = link::Link::start()?;
        let files: Vec<(String, &[u8])> = f.files.iter().filter(|(p, _)| !p.starts_with(OWN)).map(|(p, b)| (p.clone(), &b[..])).collect();
        super::open(&mut link, VIEW, &files, &f.manifest.entry, pixels(size, scale), scale, &[BRIDGE], true, on_call)?;
        Ok(Session { link, size, scale, name: f.manifest.name.clone() })
    }
    /// Runs a script in the page (an async function's body), while its calls are answered by `on_call`.
    pub fn eval(&mut self, js: &str, args: Value, on_call: link::OnCall) -> Result<Value> {
        Ok(self.link.ask(&json!({"op": "eval", "view": VIEW, "js": js, "args": args}), None, Duration::from_secs(30), on_call)?.0["ok"].clone())
    }
    pub fn click(&mut self, x: f64, y: f64, on_call: link::OnCall) -> Result<Value> {
        self.eval("return window.__pounce.click(x, y)", json!({"x": x, "y": y}), on_call)
    }
    pub fn type_text(&mut self, text: &str, on_call: link::OnCall) -> Result<Value> {
        self.eval("return window.__pounce.type(t)", json!({"t": text}), on_call)
    }
    pub fn scroll(&mut self, dx: f64, dy: f64, on_call: link::OnCall) -> Result<Value> {
        self.eval("return window.__pounce.scroll(x, y)", json!({"x": dx, "y": dy}), on_call)
    }
    /// Another size in points, or another display.
    pub fn resize(&mut self, size: [u32; 2], scale: f64) -> Result<()> {
        ensure!(scale.is_finite() && SCALES.contains(&scale), "a panel is drawn at 0.5 to 4 pixels a point, not {scale}");
        if (size, scale) != (self.size, self.scale) {
            let [w, h] = pixels(size, scale);
            self.link.ask(&json!({"op": "size", "view": VIEW, "width": w, "height": h, "zoom": scale}), None, Duration::from_secs(10), &mut |_| json!({"error": "not now"}))?;
            (self.size, self.scale) = (size, scale)
        }
        Ok(())
    }
    /// The picture of the page now: RGBA, 8 bits, premultiplied, `pixels(size, scale)`.
    pub fn snap(&mut self, on_call: link::OnCall) -> Result<Vec<u8>> {
        super::snap(&mut self.link, VIEW, pixels(self.size, self.scale), on_call)
    }
    /// Calls of the page that came while nothing was asked.
    pub fn pump(&mut self, on_call: link::OnCall) -> Result<usize> {
        self.link.pump(on_call)
    }
    pub fn pid(&self) -> Option<u32> {
        self.link.pid()
    }
    pub fn dead(&self) -> Option<&str> {
        self.link.dead()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifests_say_what_they_may() {
        let files: BTreeMap<String, Vec<u8>> = [("index.html".to_string(), vec![])].into();
        let ok = br#"{"name": "Marks", "entry": "index.html", "permissions": {"tools": ["marker", "project_get"], "scopes": ["read", "edit"]}}"#;
        let m = Manifest::parse(ok, &files).unwrap();
        assert_eq!((m.name.as_str(), m.tools.len(), m.scopes.len()), ("Marks", 2, 2));
        for (bad, says) in [
            (&br#"{"entry": "index.html"}"#[..], "names no panel"),
            (br#"{"name": "A", "entry": "other.html"}"#, "not in the panel's folder"),
            (br#"{"name": "A", "entry": "../index.html"}"#, "not in the panel's folder"),
            (br#"{"name": "A", "entry": "index.html", "permissions": {"tools": ["*"]}}"#, "one by one"),
            (br#"{"name": "A", "entry": "index.html", "permissions": {"scopes": ["root"]}}"#, "'root' is none of"),
            (br#"{"name": "a/b", "entry": "index.html"}"#, "cannot be the name"),
            (br#"{"name": "Marks\nclaude", "entry": "index.html"}"#, "letters that are not seen"),
            ("{\"name\": \"Marks\u{202e}edualc\", \"entry\": \"index.html\"}".as_bytes(), "letters that are not seen"),
        ] {
            let e = Manifest::parse(bad, &files).unwrap_err().to_string();
            assert!(e.contains(says), "{e}");
        }
    }
}
