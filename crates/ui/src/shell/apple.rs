//! Apple events of other programs (AppleScript, Shortcuts): what they ask is answered by the application, on a thread of its own, since a person may have to be
//! asked meanwhile; the answer goes back when it is there.
#![allow(unsafe_code)]
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::sync::OnceLock;

/// Which program asks; what ("intent", "command"), its name, its arguments as JSON; the answer, or why not.
type Answer = Box<dyn Fn(&str, &str, &str, &str) -> Result<String, String> + Send + Sync>;
static ANSWER: OnceLock<Answer> = OnceLock::new();
pub fn answer_apple_events(f: impl Fn(&str, &str, &str, &str) -> Result<String, String> + Send + Sync + 'static) {
    let _ = ANSWER.set(Box::new(f));
}
const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
/// The suite of tools/Pounce.sdef, its two commands, and the keywords of their parameters and answers (AppleEvents.h: keyDirectObject, keyErrorNumber, keyErrorString).
pub const SUITE: u32 = code(b"PNCE");
const COMMANDS: [(u32, &str); 2] = [(code(b"Intn"), "intent"), (code(b"Exec"), "command")];
const DIRECT: u32 = code(b"----");
const ARGS: u32 = code(b"Args");
const ERROR: u32 = code(b"errn");
const WORDS: u32 = code(b"errs");
/// The target gets `pounceEvent:reply:` for each of them.
pub(super) fn install(target: &AnyObject) {
    // SAFETY: documented AppKit/Foundation API; the delegate lives as long as the process and implements the selector.
    unsafe {
        let m: *mut AnyObject = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let s: Sel = sel!(pounceEvent:reply:);
        for (id, _) in COMMANDS {
            let _: () = msg_send![m, setEventHandler: target, andSelector: s, forEventClass: SUITE, andEventID: id];
        }
    }
}
/// What an event asks for.
///
/// # Safety
/// `event` is an NSAppleEventDescriptor.
unsafe fn read(event: &AnyObject) -> Option<(&'static str, String, String)> {
    // SAFETY: as the caller says.
    unsafe {
        let id: u32 = msg_send![event, eventID];
        let what = COMMANDS.iter().find(|c| c.0 == id)?.1;
        let text = |k: u32| -> String {
            let d: *mut AnyObject = msg_send![event, paramDescriptorForKeyword: k];
            if d.is_null() {
                return String::new();
            }
            let s: Option<Retained<NSString>> = msg_send![d, stringValue];
            s.map(|s| s.to_string()).unwrap_or_default()
        };
        Some((what, text(DIRECT), text(ARGS)))
    }
}
/// The program that has sent an event (keySenderPIDAttr, AEDataModel.h), as it is called on this disk: the application, or the file of a program without one. The
/// system writes it, not the sender.
///
/// # Safety
/// `event` is an NSAppleEventDescriptor.
unsafe fn sender(event: &AnyObject) -> String {
    // SAFETY: as the caller says.
    let pid: i32 = unsafe {
        let d: *mut AnyObject = msg_send![event, attributeDescriptorForKeyword: code(b"spid")];
        if d.is_null() { 0 } else { msg_send![d, int32Value] }
    };
    pn_base::sys::program_of(pid).map(|f| application(&f.to_string_lossy())).unwrap_or_default()
}
/// The application that a program is of.
fn application(f: &str) -> String {
    f.find(".app/").map_or(f, |n| &f[..n + 4]).to_string()
}
/// Writes the answer into the reply.
///
/// # Safety
/// `reply` is an NSAppleEventDescriptor.
unsafe fn write(reply: &AnyObject, r: &Result<String, String>) {
    // SAFETY: as the caller says; descriptors are autoreleased and kept by the reply.
    unsafe {
        let text = |s: &str| -> *mut AnyObject { msg_send![class!(NSAppleEventDescriptor), descriptorWithString: &*NSString::from_str(s)] };
        match r {
            Ok(s) => {
                let _: () = msg_send![reply, setParamDescriptor: text(s), forKeyword: DIRECT];
            }
            Err(e) => {
                // errAEEventFailed
                let n: *mut AnyObject = msg_send![class!(NSAppleEventDescriptor), descriptorWithInt32: -10000i32];
                let _: () = msg_send![reply, setParamDescriptor: n, forKeyword: ERROR];
                let _: () = msg_send![reply, setParamDescriptor: text(e), forKeyword: WORDS];
            }
        }
    }
}
struct Wait(*mut AnyObject);
// SAFETY: the manager's suspension may be ended on any thread (NSAppleEventManager.h).
unsafe impl Send for Wait {}
/// One came: it waits, and is answered elsewhere.
///
/// # Safety
/// Called by the system on the main thread, with an event and its reply.
pub(super) unsafe fn event(event: &AnyObject, reply: &AnyObject) {
    // SAFETY: as the caller says.
    unsafe {
        let Some((what, name, args)) = read(event) else { return };
        let program = sender(event);
        let Some(f) = ANSWER.get() else { return write(reply, &Err("Pounce is not ready".into())) };
        let m: *mut AnyObject = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let id: *mut AnyObject = msg_send![m, suspendCurrentAppleEvent];
        let w = Wait(id);
        std::thread::spawn(move || {
            let w = w;
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&program, what, &name, &args))).unwrap_or_else(|_| Err("internal error".into()));
            objc2::rc::autoreleasepool(|_| {
                let m: *mut AnyObject = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
                let reply: *mut AnyObject = msg_send![m, replyAppleEventForSuspensionID: w.0];
                if !reply.is_null() {
                    write(&*reply, &r)
                }
                let _: () = msg_send![m, resumeWithSuspensionID: w.0];
            })
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// An event as AppleScript makes it is read, and its answer is where AppleScript looks for it. (No event is sent to anybody.)
    #[test]
    fn events_are_read_and_answered() {
        // SAFETY: documented API with descriptors that are made here.
        unsafe {
            objc2::rc::autoreleasepool(|_| {
                let make = |id: &[u8; 4]| -> *mut AnyObject {
                    let nobody: *mut AnyObject = std::ptr::null_mut();
                    msg_send![class!(NSAppleEventDescriptor), appleEventWithEventClass: SUITE, eventID: code(id), targetDescriptor: nobody, returnID: -1i16, transactionID: 0i32]
                };
                let text = |s: &str| -> *mut AnyObject { msg_send![class!(NSAppleEventDescriptor), descriptorWithString: &*NSString::from_str(s)] };
                let e = make(b"Intn");
                let _: () = msg_send![e, setParamDescriptor: text("go_to"), forKeyword: DIRECT];
                let _: () = msg_send![e, setParamDescriptor: text("{\"time\": \"好\"}"), forKeyword: ARGS];
                assert_eq!(read(&*e), Some(("intent", "go_to".into(), "{\"time\": \"好\"}".into())));
                let e = make(b"Exec");
                let _: () = msg_send![e, setParamDescriptor: text("project_get"), forKeyword: DIRECT];
                assert_eq!(read(&*e), Some(("command", "project_get".into(), String::new())));
                assert_eq!(read(&*make(b"Quit")), None);
                // who sent it says the system, when it was sent (this one was not)
                assert_eq!(sender(&*e), "");
                assert_eq!(application("/Applications/A b.app/Contents/MacOS/a"), "/Applications/A b.app");
                assert_eq!(application("/usr/bin/osascript"), "/usr/bin/osascript");
                let me = std::env::current_exe().unwrap().canonicalize().unwrap();
                assert_eq!(pn_base::sys::program_of(std::process::id() as i32).unwrap().canonicalize().unwrap(), me);
                let get = |r: *mut AnyObject, k: u32| -> String {
                    let d: *mut AnyObject = msg_send![r, paramDescriptorForKeyword: k];
                    let s: Option<Retained<NSString>> = if d.is_null() { None } else { msg_send![d, stringValue] };
                    s.map(|s| s.to_string()).unwrap_or_default()
                };
                let r = make(b"ansr");
                write(&*r, &Ok("{\"a\":1}".into()));
                assert_eq!((get(r, DIRECT), get(r, WORDS)), ("{\"a\":1}".into(), String::new()));
                let r = make(b"ansr");
                write(&*r, &Err("off on this Mac".into()));
                assert_eq!((get(r, DIRECT), get(r, WORDS), get(r, ERROR)), (String::new(), "off on this Mac".into(), "-10000".into()));
            })
        }
    }
    /// What the dictionary of the application says is what is answered.
    #[test]
    fn the_dictionary_says_the_same() {
        let sdef = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/Pounce.sdef")).unwrap();
        for (id, _) in COMMANDS {
            let c = String::from_utf8(id.to_be_bytes().to_vec()).unwrap();
            assert!(sdef.contains(&format!("code=\"PNCE{c}\"")), "{c}");
        }
        assert_eq!(sdef.matches("<command ").count(), COMMANDS.len());
        assert!(sdef.contains("code=\"Args\""));
        let plist = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/Info.plist")).unwrap();
        assert!(plist.contains("<key>OSAScriptingDefinition</key><string>Pounce.sdef</string>") && plist.contains("<key>NSAppleScriptEnabled</key><true/>") && plist.contains("<string>pounce</string></array>"));
        let bundle = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/bundle.sh")).unwrap();
        assert!(bundle.contains("tools/Pounce.sdef"));
    }
}
