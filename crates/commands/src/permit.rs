//! What macOS has to give before something can be done: the permission for speech recognition, a language of it. Whoever began what needs it (the person in the
//! window, an agent, the assistant), the person at this Mac is asked in the window (`Gate::lacks`), and whoever began it waits for the answer. Nobody answers for
//! them, and nothing is asked for before something needs it.
use crate::*;
use pn_speech::{Access, Language, Recogniser, State};

#[derive(Clone, Debug, PartialEq)]
pub enum Lack {
    /// Nobody was asked yet: macOS does when the person says so.
    NotAsked,
    /// Switched off in System Settings.
    Refused,
    /// Forbidden by whoever manages this Mac.
    Restricted,
    /// The language is not on this Mac; those that are.
    Language { missing: Language, instead: Vec<Language> },
}
impl Lack {
    /// What is asked about once: the permission is one thing, every language another.
    pub fn key(&self) -> String {
        match self {
            Lack::Language { missing, .. } => format!("language {}", missing.id),
            _ => "speech".into(),
        }
    }
    /// What it is, for an agent.
    pub fn en(&self) -> String {
        match self {
            Lack::Language { missing, instead } => {
                let l: Vec<&str> = instead.iter().map(|l| l.id.as_str()).collect();
                let here = if l.is_empty() { "no language is on this Mac yet".into() } else { format!("language={} would do now", l.join(" or ")) };
                format!("{} ({}) for speech recognition, which is not on this Mac ({here})", missing.en, missing.id)
            }
            _ => "speech recognition".into(),
        }
    }
}
/// Somebody needs something of macOS.
#[derive(Clone, Debug)]
pub struct Want {
    /// The agent by its name; empty: the person at this Mac.
    pub who: String,
    /// The recordings that are to become text, by their names.
    pub what: Vec<String>,
    pub lack: Lack,
    /// What is said where nobody can be asked.
    pub say: String,
}
/// What stands in the way of listening in a language; Err: nothing that the person could be asked about.
fn lack(r: &dyn Recogniser, l: &Language) -> std::result::Result<Lack, String> {
    let s = r.state(l);
    match s {
        State::NotAsked => r.can_ask().map(|_| Lack::NotAsked).map_err(|e| format!("speech recognition has not been allowed yet, and it cannot be asked for here: {e}")),
        State::Refused => Ok(Lack::Refused),
        State::Restricted => Ok(Lack::Restricted),
        State::NotInstalled => {
            let instead = r.languages().into_iter().filter(|x| r.installed(x) == State::Ready).collect();
            Ok(Lack::Language { missing: l.clone(), instead })
        }
        _ => Err(s.say(&l.en)),
    }
}
/// One of the languages can be listened to, or the person is asked for what is missing (of the first of them): for the permission, then for the language, each once.
pub(crate) fn listen(app: &App, c: &Ctx, r: &dyn Recogniser, what: &[String], languages: &dyn Fn() -> Vec<Language>) -> Result<()> {
    let mut asked: Vec<String> = vec![];
    loop {
        let all = languages();
        let Some(first) = all.first().filter(|_| !all.iter().any(|l| r.state(l) == State::Ready)) else { return Ok(()) };
        let say = r.state(first).say(&first.en);
        let lack = lack(r, first).map_err(|e| anyhow!("{e}"))?;
        // (macOS has asked, and the answer was no)
        ensure!(!asked.contains(&lack.key()), "{say} (the person at this Mac was asked just now)");
        asked.push(lack.key());
        app.activity.lacks(c, what, lack, say)?
    }
}
/// The permission as `transcript op=languages` names it.
pub(crate) fn permission(r: &dyn Recogniser) -> &'static str {
    match r.access() {
        Access::NotAsked => "not_asked",
        Access::Refused => "refused",
        Access::Restricted => "restricted",
        Access::Allowed => "allowed",
    }
}
