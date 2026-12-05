//! The language of what macOS draws for the application: its panels for opening and saving, alerts, the items that it adds to menus. macOS takes the
//! first of `AppleLanguages` that the application has words for (Info.plist), and reads it once, before AppKit is first used.
#![allow(unsafe_code)]
use crate::i18n::Lang;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArgumentDomain, NSArray, NSMutableDictionary, NSString, NSUserDefaults};

const KEY: &str = "AppleLanguages";
/// Languages in the order of the person: of the system, or what System Settings has for this application alone.
pub fn languages() -> Vec<String> {
    let l = NSUserDefaults::standardUserDefaults().stringArrayForKey(&NSString::from_str(KEY));
    l.map_or(vec![], |l| l.iter().map(|s| s.to_string()).collect())
}
/// macOS speaks `l` to the person in this process. Nothing is written: it is an argument of the process, as `-AppleLanguages` on its command line
/// would be. Called before `run`; later it changes nothing that is drawn already.
pub fn speak(l: Lang) {
    let mut all = languages();
    // (the person's own kind of it, "es-MX"; of Chinese there is one)
    let first = match all.iter().position(|x| l != Lang::Zh && Lang::parse(x) == Some(l)) {
        Some(i) => all.remove(i),
        None if l == Lang::Zh => "zh-Hans".into(),
        None => l.code().into(),
    };
    // the others stay behind it: spelling, and how characters are drawn that Chinese and Japanese share, go by them
    all.insert(0, first);
    set(&all);
}
fn set(all: &[String]) {
    let d = NSUserDefaults::standardUserDefaults();
    let all = NSArray::from_retained_slice(&all.iter().map(|s| NSString::from_str(s)).collect::<Vec<_>>());
    // SAFETY: the name of a domain of the system, and a dictionary of property lists (an array of strings) under a string, as the domain has to be.
    unsafe {
        let args = NSMutableDictionary::<NSString, AnyObject>::dictionaryWithDictionary(&d.volatileDomainForName(NSArgumentDomain));
        args.insert(&*NSString::from_str(KEY), &*all as &AnyObject);
        // (one that is there cannot be set)
        d.removeVolatileDomainForName(NSArgumentDomain);
        d.setVolatileDomain_forName(&args, NSArgumentDomain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The language comes first, the others stay behind it, and nothing is kept for another process.
    #[test]
    fn the_system_speaks_the_language_that_was_chosen() {
        let was = languages();
        speak(Lang::Fr);
        let now = languages();
        speak(Lang::Zh);
        let zh = languages();
        set(&["de-DE".into(), "es-MX".into(), "it".into()]);
        speak(Lang::Es);
        let own = languages();
        set(&was);
        assert_eq!((Lang::parse(&now[0]), zh[0].as_str()), (Some(Lang::Fr), "zh-Hans"), "{now:?} {zh:?}");
        assert!(was.iter().all(|l| now.contains(l)), "{was:?} {now:?}");
        assert_eq!(own, ["es-MX", "de-DE", "it"]);
        assert_eq!(languages(), was);
        // what is written is in the domain of the application, and that has none
        let d = NSUserDefaults::standardUserDefaults();
        let name = objc2_foundation::NSProcessInfo::processInfo().processName();
        assert!(d.persistentDomainForName(&name).is_none_or(|p| p.objectForKey(&NSString::from_str(KEY)).is_none()));
    }
}
