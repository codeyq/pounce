//! Recordings whose file was replaced under its name: each item carries a mark, and it is said once.
use crate::session::Session;
use pn_model::{Change, MediaItem};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Toast, ToastKind, Ui, tr};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("replaced.mark", "Not the recording that was imported", "不是导入时的那段素材"),
    (
        "replaced.grew",
        "It grew after it came: its writer paused longer than the watched folder waited",
        "导入后它还在变长：写入程序的停顿比监视文件夹的等待更久",
    ),
    ("replaced.other", "The file of {name} was replaced: it is another recording now", "{name} 的文件已被替换，现在是另一段素材"),
    ("replaced.members", "Pictures of {name} are missing, replaced, or cannot be read", "{name} 有画面缺失、被替换或无法读取"),
    ("replaced.written", "{name} was written to while it was open", "{name} 在打开期间被改写"),
    ("replaced.broken", "The file of {name} was replaced, and it cannot be read any more", "{name} 的文件已被替换，无法读取"),
    (
        "replaced.many",
        "The files of {n} media items were replaced: they are other recordings now",
        "{n} 个素材的文件已被替换，现在是另外的素材",
    ),
    ("proxy.lost", "The proxy of {name} is missing: the recording itself is used", "{name} 的代理文件已丢失，改用原素材"),
    ("proxy.lost_many", "The proxies of {n} media items are missing: the recordings themselves are used", "{n} 个素材的代理文件已丢失，改用原素材"),
];
/// Once per pass: what was found since the last one.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let now = s.app.engine.doc.changes();
    if std::mem::replace(&mut s.win.replaced, now) == now {
        return;
    }
    let news = s.app.engine.doc.replaced_news(false);
    if let Some(text) = said(&news) {
        s.toast(ui, Toast::new(ToastKind::Warn, text));
    }
    if let Some(text) = lost(&s.app.engine.doc.proxy_news()) {
        s.toast(ui, Toast::new(ToastKind::Warn, text));
    }
}
fn lost(news: &[Arc<MediaItem>]) -> Option<String> {
    let first = news.first()?;
    Some(if news.len() > 1 { trf("proxy.lost_many", &[("n", &news.len().to_string())]) } else { trf("proxy.lost", &[("name", &first.name)]) })
}
fn said(news: &[Arc<MediaItem>]) -> Option<String> {
    let first = news.first()?;
    if news.len() > 1 {
        return Some(trf("replaced.many", &[("n", &news.len().to_string())]));
    }
    let key = match first.replaced.as_ref()?.change {
        Change::Broken => "replaced.broken",
        Change::Other => "replaced.other",
        Change::Members => "replaced.members",
        Change::Written | Change::Touched | Change::Grown => "replaced.written",
    };
    Some(trf(key, &[("name", &first.name)]))
}
/// The item has a mark.
pub fn marked(m: &MediaItem) -> bool {
    !m.offline && m.replaced.as_ref().is_some_and(|r| r.change.told())
}
/// It came out of a watched folder before it was whole and was taken up again (`MediaItem::grew`): its own mark, in the pool and the inspector.
pub fn grew(m: &MediaItem) -> bool {
    m.grew.is_some()
}
/// What the mark says.
pub fn text() -> &'static str {
    tr("replaced.mark").text
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::{MediaInfo, Replaced};
    #[test]
    fn it_is_said_once_and_for_all_together() {
        crate::strings::register();
        let item = |name: &str, change| {
            let r = Replaced { change, now: MediaInfo::default(), imported: MediaInfo::default(), why: String::new(), grown: None };
            Arc::new(MediaItem { name: name.into(), replaced: Some(Arc::new(r)), ..Default::default() })
        };
        let (a, b) = (item("a.mov", Change::Other), item("b.mov", Change::Broken));
        assert!(lost(&[]).is_none() && lost(&[a.clone()]).unwrap().contains("a.mov") && lost(&[a.clone(), b.clone()]).unwrap().contains('2'));
        assert!(said(&[]).is_none());
        assert!(said(&[a.clone()]).unwrap().contains("a.mov"));
        assert!(said(&[b.clone()]).unwrap().contains("b.mov"));
        assert!(said(&[a.clone(), b.clone()]).unwrap().contains('2'));
        assert!(marked(&a) && marked(&b) && !marked(&item("c.mov", Change::Touched)));
        assert!(!marked(&MediaItem { offline: true, ..MediaItem::clone(&a) }), "a file that is not there has another mark");
    }
}
