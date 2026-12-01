//! Impulse responses of the convolution, as commands take them: the path of a sound file, or a media item, whose file it then is.
use crate::*;
use pn_audio::ir;

/// "media:7" is its file.
pub(crate) fn of_item(p: &Project, v: &Value) -> Result<Value> {
    let Some(id) = v.as_str().and_then(|s| s.strip_prefix("media:")) else { return Ok(v.clone()) };
    let m = id.parse::<Id>().ok().and_then(|i| p.media.get(&i)).with_context(|| format!("ir: no media:{id}"))?;
    ensure!(m.info.has_audio(), "ir: '{}' has no sound", m.name);
    ensure!(!m.offline, "ir: '{}' is offline; relink it", m.name);
    Ok(json!(m.path))
}
/// A file that can be one; "" is none.
pub(crate) fn path(v: &Value) -> Result<String> {
    let t = match v {
        Value::Null => "",
        v => v.as_str().with_context(|| format!("ir: expected the path of a sound file, or media:<id>, not {v}"))?.trim(),
    };
    if t.is_empty() || t == "none" {
        return Ok(String::new());
    }
    let f = abs_path(t);
    ir::open(&f.to_string_lossy(), 48000).map_err(|e| anyhow!("ir: {} cannot be used: {e:#}", f.display()))?;
    Ok(f.to_string_lossy().into_owned())
}
