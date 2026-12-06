//! The picker of the photo library (PhotosUI, `PHPickerViewController`): it runs outside of this process and shows the person their library; Pounce has no access to
//! that and gets copies of what they choose, as they are there. The framework is loaded when it is asked for the first time.
#![allow(unsafe_code)]
use super::window;
use crate::core::{Picked, Ticket, Waker};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSViewController, NSWindow, NSWindowStyleMask};
use objc2_foundation::*;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::sync::Arc;

const FRAMEWORK: &str = "/System/Library/Frameworks/PhotosUI.framework";
/// `PHPickerConfigurationAssetRepresentationModeCurrent`: the file as it is in the library, nothing converted.
const CURRENT: isize = 1;

struct Asked {
    sheet: RefCell<Option<Retained<NSWindow>>>,
    out: Ticket<Picked>,
    waker: Waker,
}
define_class!(
    // SAFETY: NSObject has no subclassing requirements and PhotoDelegate does not implement Drop.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "PouncePhotoDelegate"]
    #[ivars = Asked]
    struct PhotoDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for PhotoDelegate {}

    impl PhotoDelegate {
        // SAFETY: `-picker:didFinishPicking:` of PHPickerViewControllerDelegate: a picker and an array of PHPickerResult, on the main thread.
        #[unsafe(method(picker:didFinishPicking:))]
        fn finished(&self, _picker: &AnyObject, results: &NSArray<AnyObject>) {
            let me = self.ivars();
            if let Some(w) = me.sheet.take() {
                match w.sheetParent() {
                    Some(p) => p.endSheet(&w),
                    None => w.close(),
                }
            }
            take(results, &me.out, &me.waker);
            ASKED.with_borrow_mut(|a| a.take());
        }
    }
);
thread_local! {
    /// The picker holds its delegate weakly.
    static ASKED: RefCell<Option<Retained<PhotoDelegate>>> = const { RefCell::new(None) };
}
fn class(name: &str) -> Option<&'static AnyClass> {
    static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // SAFETY: a framework of the system, which is made to be loaded at any time and stays.
    LOADED.get_or_init(|| NSBundle::bundleWithPath(&NSString::from_str(FRAMEWORK)).is_some_and(|b| unsafe { b.load() }));
    AnyClass::get(&std::ffi::CString::new(name).ok()?)
}
fn nothing(out: &Ticket<Picked>, waker: &Waker, why: &str) {
    let mut p = Picked::default();
    p.failed.push(why.into());
    out.set(p);
    waker.wake();
}
/// Shows the picker over the main window.
pub(super) fn pick(mtm: MainThreadMarker, waker: Waker) -> Ticket<Picked> {
    let out = Ticket::new();
    let (Some(config), Some(picker)) = (class("PHPickerConfiguration"), class("PHPickerViewController")) else {
        nothing(&out, &waker, "this system has no picker for photos");
        return out;
    };
    // SAFETY: `init` of PHPickerConfiguration (no library: no permission is needed and no identifiers are given), plain integer properties as PhotosUI declares them,
    // and the designated initializer of PHPickerViewController; the delegate lives in `ASKED` until it has answered. All on the main thread.
    unsafe {
        let c: Retained<AnyObject> = msg_send![msg_send![config, alloc], init];
        let _: () = msg_send![&c, setSelectionLimit: 0isize];
        let _: () = msg_send![&c, setPreferredAssetRepresentationMode: CURRENT];
        let v: Retained<NSViewController> = msg_send![msg_send![picker, alloc], initWithConfiguration: &*c];
        let d = PhotoDelegate::alloc(mtm).set_ivars(Asked { sheet: RefCell::new(None), out: out.clone(), waker });
        let d: Retained<PhotoDelegate> = msg_send![super(d), init];
        let _: () = msg_send![&v, setDelegate: &*d];
        let w = NSWindow::windowWithContentViewController(&v);
        w.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable);
        w.setContentSize(NSSize::new(900.0, 620.0));
        d.ivars().sheet.replace(Some(w.clone()));
        ASKED.set(Some(d));
        match window::ns_window() {
            Some(p) => p.beginSheet_completionHandler(&w, None),
            None => w.makeKeyAndOrderFront(None),
        }
    }
    out
}
/// The type of a provider that is a picture or a film by itself (a live photo has its still and its film, and a bundle of both).
fn kind(p: &AnyObject) -> Option<Retained<NSString>> {
    // SAFETY: `registeredTypeIdentifiers` of NSItemProvider, an array of strings.
    let all: Retained<NSArray<NSString>> = unsafe { msg_send![p, registeredTypeIdentifiers] };
    let is = |t: &NSString, of: &str| {
        let t = objc2_uniform_type_identifiers::UTType::typeWithIdentifier(t)?;
        let of = objc2_uniform_type_identifiers::UTType::typeWithIdentifier(&NSString::from_str(of))?;
        t.conformsToType(&of).then_some(())
    };
    all.iter().find(|t| is(t, "public.movie").or_else(|| is(t, "public.image")).is_some() && !t.to_string().contains("live-photo"))
}
/// Copies what was chosen, each as soon as the system has it; the ticket answers when all are there.
fn take(results: &NSArray<AnyObject>, out: &Ticket<Picked>, waker: &Waker) {
    let n = results.count();
    if n == 0 {
        out.set(Picked::default());
        return waker.wake();
    }
    let all = match Picked::new() {
        Ok(p) => p,
        Err(e) => return nothing(out, waker, &format!("{e:#}")),
    };
    let left = Arc::new(Mutex::new((n, all)));
    let one = |left: &Arc<Mutex<(usize, Picked)>>, out: &Ticket<Picked>, waker: &Waker, f: &mut dyn FnMut(&mut Picked)| {
        let mut g = left.lock();
        f(&mut g.1);
        g.0 -= 1;
        if g.0 == 0 {
            // (in the order of their names, as they lie on a card)
            g.1.files.sort();
            out.set(std::mem::take(&mut g.1));
            waker.wake();
        }
    };
    for r in results.iter() {
        // SAFETY: `itemProvider` of PHPickerResult.
        let p: Retained<AnyObject> = unsafe { msg_send![&r, itemProvider] };
        // SAFETY: `suggestedName` of NSItemProvider, a string or none.
        let name: Option<Retained<NSString>> = unsafe { msg_send![&p, suggestedName] };
        let name = name.map(|n| n.to_string()).unwrap_or_default();
        let Some(t) = kind(&p) else {
            one(&left, out, waker, &mut |p| p.failed.push(format!("{name}: it is neither a picture nor a film")));
            continue;
        };
        let (left, out, waker) = (left.clone(), out.clone(), waker.clone());
        let done = RcBlock::new(move |url: *mut NSURL, e: *mut NSError| {
            // SAFETY: the system gives a file URL, or none and an error; both live as long as this call.
            let (url, e) = unsafe { (url.as_ref(), e.as_ref()) };
            let file = url.and_then(|u| u.path()).map(|p| std::path::PathBuf::from(p.to_string()));
            one(&left, &out, &waker, &mut |p| {
                let r = match &file {
                    // (the file lies there for the length of this call)
                    Some(f) => p.take(f, &f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone())).map_err(|e| format!("{e:#}")),
                    None => Err(e.map_or("it is not on this Mac".to_string(), |e| e.localizedDescription().to_string())),
                };
                if let Err(why) = r {
                    p.failed.push(format!("{name}: {why}"))
                }
            });
        });
        // SAFETY: `loadFileRepresentationForTypeIdentifier:completionHandler:` of NSItemProvider with one of its own types; the block is copied by it and is called once,
        // on a queue of its own: what it holds is a lock, a ticket and a string.
        let _: Option<Retained<AnyObject>> = unsafe { msg_send![&p, loadFileRepresentationForTypeIdentifier: &*t, completionHandler: &*done] };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::sel;
    /// Everything that is called is there, with the arguments that it is called with. (Nothing is opened: classes are asked what they can do.)
    #[test]
    fn the_system_has_what_is_called() {
        let has = |c: &str, s: objc2::runtime::Sel, args: usize| {
            let m = class(c).unwrap_or_else(|| panic!("no {c}")).instance_method(s).unwrap_or_else(|| panic!("{c}: no {s:?}"));
            assert_eq!(m.arguments_count(), args + 2, "{c} {s:?}");
        };
        has("PHPickerConfiguration", sel!(setSelectionLimit:), 1);
        has("PHPickerConfiguration", sel!(setPreferredAssetRepresentationMode:), 1);
        has("PHPickerViewController", sel!(initWithConfiguration:), 1);
        has("PHPickerViewController", sel!(setDelegate:), 1);
        has("PHPickerResult", sel!(itemProvider), 0);
        has("NSItemProvider", sel!(registeredTypeIdentifiers), 0);
        has("NSItemProvider", sel!(suggestedName), 0);
        has("NSItemProvider", sel!(loadFileRepresentationForTypeIdentifier:completionHandler:), 2);
    }
}
