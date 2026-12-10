//! What Pounce keeps of the assistant on this Mac, in its own folder: that the person has agreed to the notice, the program that they chose, what they agreed to be
//! billed for, and which conversations belong to which project (their number, how they began and when). What was said is kept by Claude Code. Nothing of it is in
//! a project, so nothing of it travels with one.
use super::program::{Model, is_name};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The notice that the person has agreed to. One that says something else gets the next number, and is shown again.
pub const NOTICE: u32 = 1;
/// Conversations that are remembered, of all projects together.
const MOST: usize = 300;
const TITLE: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conversation {
    pub id: String,
    /// The project's identity.
    pub project: String,
    /// How it began; empty: of a project that is locked.
    pub title: String,
    /// Seconds since 1970, of the last message.
    pub at: u64,
    /// The model that it was last asked for with; empty: as Claude Code is set, all the time.
    pub model: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub agreed: u32,
    pub program: Option<PathBuf>,
    /// Another way of paying than the plan that the person has said yes to (`State::said`): of a service of somebody else, that one.
    pub pays: String,
    /// The model and the effort that the person chose here; empty: as Claude Code is set.
    pub model: String,
    pub effort: String,
    /// What it said last: the models that there are, and the one that it is set to itself.
    pub models: Vec<Model>,
    pub own: String,
    pub conversations: Vec<Conversation>,
}
pub fn dir() -> PathBuf {
    let d = pn_base::support_dir().join("Assistant");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn file() -> PathBuf {
    dir().join("assistant.json")
}
impl Kept {
    pub fn load() -> Kept {
        let Ok(b) = std::fs::read(pn_base::support_path().join("Assistant/assistant.json")) else { return Kept::default() };
        let mut k: Kept = serde_json::from_slice(&b).unwrap_or_default();
        k.conversations.retain(|c| is_id(&c.id));
        k.models.retain(|m| is_name(&m.value));
        for x in [&mut k.model, &mut k.effort, &mut k.own].into_iter().filter(|x| !is_name(x)) {
            x.clear()
        }
        k
    }
    pub fn save(&self) -> pn_base::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let f = file();
        pn_base::write_atomic(&f, &serde_json::to_vec_pretty(self)?)?;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600))?;
        Ok(())
    }
    pub fn has_agreed(&self) -> bool {
        self.agreed >= NOTICE
    }
    /// A message went out in this conversation: it is the newest of its project.
    pub fn met(&mut self, id: &str, project: &str, text: &str, at: u64) {
        let mut c = match self.conversations.iter().position(|c| c.id == id) {
            Some(i) => self.conversations.remove(i),
            None => Conversation { id: id.into(), project: project.into(), title: pn_base::plain::name(text, TITLE), at, model: String::new() },
        };
        c.at = at;
        self.conversations.insert(0, c);
        self.conversations.truncate(MOST);
    }
    /// The project is locked with a key: how its conversations began is not kept to be read by anybody.
    pub fn unsaid(&mut self, project: &str) {
        self.conversations.iter_mut().filter(|c| c.project == project).for_each(|c| c.title.clear())
    }
    /// Those of a project, the newest first.
    pub fn of(&self, project: &str) -> Vec<Conversation> {
        self.conversations.iter().filter(|c| c.project == project).cloned().collect()
    }
}
/// It is the number of a conversation, and nothing that Claude Code could take for an option or a file.
pub fn is_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversations_are_found_by_their_project() {
        let _home = pn_base::Home::new();
        assert!(!Kept::load().has_agreed() && !pn_base::support_path().join("Assistant").exists(), "looking makes nothing");
        let mut k = Kept::load();
        let (a, b) = (super::super::program::new_id(), super::super::program::new_id());
        k.met(&a, "p1", "  cut the\npauses out of this interview, and then do a great many other things as well ", 10);
        k.met(&b, "p1", "second", 20);
        k.met(&a, "p1", "more", 30);
        k.agreed = NOTICE;
        k.save().unwrap();
        let k = Kept::load();
        assert!(k.has_agreed() && k.of("p2").is_empty());
        assert_eq!(k.of("p1").iter().map(|c| c.id.clone()).collect::<Vec<_>>(), [a.clone(), b]);
        assert_eq!(k.of("p1")[0].title, "cut the pauses out of this interview, and then do a great ma");
        // damaged, or with something that is no number of a conversation: nothing of it counts
        std::fs::write(file(), format!("{{\"conversations\": [{{\"id\": \"--dangerously-skip-permissions\"}}, {{\"id\": \"{a}\"}}]}}")).unwrap();
        assert_eq!(Kept::load().conversations.len(), 1);
        std::fs::write(file(), "{\"agreed\": ").unwrap();
        assert_eq!(Kept::load(), Kept::default());
    }
}
