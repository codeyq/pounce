//! What somebody is asked about, as one thing: who asks, for what call, what is done to which file, what runs by it, which things of the project it names. All of it is
//! looked up once, shown, and has a mark (SHA-256 of all of it). The answer is for what has this mark: before anything is done it is looked up again, and what is
//! another one by then is another question. Nothing is kept by the arguments of a call alone: they say the same while what they mean changes.
use crate::*;
use crate::rights::Need;

#[derive(Clone, Debug, Default)]
pub struct Question {
    /// What needs a right, and on what.
    pub needs: Vec<Need>,
    /// What runs by it or is taken in by it: what it is and under which name, and the mark of its text.
    pub texts: Vec<(String, String)>,
    /// Things of the project that it names, with what they are at the moment.
    pub items: Vec<(String, String)>,
    mark: String,
}
/// What of the project an address means now.
fn now(p: &Project, at: &str) -> String {
    let id = |k: &str| at.strip_prefix(k).and_then(|n| n.split(['.', '/']).next()?.parse::<Id>().ok());
    let media = |i: Id| p.media.get(&i).map(|m| format!("{} ({})", m.name, m.path)).unwrap_or_default();
    if let Some(i) = id("media:") {
        return media(i);
    }
    if let Some(i) = id("timeline:") {
        return p.sequences.get(&i).map(|s| s.name.to_string()).unwrap_or_default();
    }
    if let Some(c) = id("clip:").and_then(|i| p.sequences.having_id(i).find_map(|s| s.clip(i))) {
        return format!("{} {}", c.name, media(c.media));
    }
    String::new()
}
/// Addresses beyond these are known by the arguments alone (what is done to files is in `needs`, all of it).
const ITEMS: usize = 200;
impl Question {
    pub fn of(app: &App, client: &str, tool: &str, args: &Value) -> Question {
        let p = app.project();
        let needs = rights::needed(app, tool, args);
        let texts = rights::texts(app, tool, args);
        // (where nothing is done to a file and nothing runs, the arguments say it all)
        let some = !needs.is_empty() || !texts.is_empty();
        let items: Vec<(String, String)> = activity::addresses(if some { args } else { &Value::Null }).into_iter().take(ITEMS).map(|a| (a.clone(), now(&p, &a))).collect();
        // (a name is no device: another one may come under it)
        let who = remote::identity(app, client).unwrap_or_default();
        let all = json!([client, who, tool, args, p.uuid, needs.iter().map(|(r, on)| json!([r.id(), on.mark()])).collect::<Vec<_>>(), texts, items]);
        Question { mark: plain::mark(all.to_string().as_bytes()), needs, texts, items }
    }
    /// Nothing else has it.
    pub fn mark(&self) -> &str {
        &self.mark
    }
    /// What is another one by now, in words; None: it is all as it was shown.
    pub(crate) fn changed(&self, now: &Question) -> Option<String> {
        if self.mark == now.mark {
            return None;
        }
        let name = |n: &Need| n.1.to_string();
        let file = self.needs.iter().zip(now.needs.iter().map(Some).chain(std::iter::repeat(None))).find(|(a, b)| Some(*a) != *b).map(|(a, b)| match b {
            Some(b) if name(a) != name(b) => format!("it would be {} instead of {}", name(b), name(a)),
            _ => format!("{} was changed", name(a)),
        });
        let more = || (now.needs.len() > self.needs.len()).then(|| now.needs.last().map(name).unwrap_or_default());
        let text = || self.texts.iter().find(|t| !now.texts.contains(t)).map(|t| format!("the {} was changed", t.0));
        let item = || self.items.iter().find(|t| !now.items.contains(t)).map(|t| format!("{} is another thing", t.0));
        Some(file.or_else(more).or_else(text).or_else(item).unwrap_or_else(|| "it is another call".into()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Two questions are one only when everything in them is.
    #[test]
    fn a_question_is_all_of_it() {
        let _home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-question-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (f, g) = (dir.join("a.srt"), dir.join("b.srt"));
        for x in [&f, &g] {
            std::fs::write(x, "theirs").unwrap();
        }
        let app = App::new(Engine::new());
        let call = |a: Value| app.call(&Ctx::none(), "macro", a).unwrap();
        let ask = |who: &str, f: &Path| pn_model::acting_as("agent:t", || Question::of(&app, who, "subtitle", &json!({"op": "export_srt", "path": f, "overwrite": true})));
        use std::path::Path;
        let q = ask("t", &f);
        assert!(q.needs.len() == 1 && q.mark().len() == 64 && q.changed(&ask("t", &f)).is_none());
        assert!(q.changed(&ask("u", &f)).is_some(), "another one asks");
        assert!(q.changed(&ask("t", &g)).unwrap().contains("instead of"));
        std::fs::write(&f, "theirs, longer").unwrap();
        assert!(q.changed(&ask("t", &f)).unwrap().contains("was changed"));
        // a macro by its name
        let set = |n: &str| drop(call(json!({"op": "set", "name": "M", "steps": [{"tool": "marker", "args": {"op": "add", "at": 0, "name": n}}]})));
        let run = || Question::of(&app, "t", "command_run", &json!({"id": "macro", "args": {"op": "run", "name": "M"}}));
        set("one");
        let q = run();
        set("two");
        assert!(q.changed(&run()).unwrap().contains("macro 'M'"), "{q:?}");
        set("one");
        assert!(q.changed(&run()).is_none(), "what was shown is there again");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
