//! JavaScript of the system (JavaScriptCore): a script has the language and one function, nothing else. No files, no network, no timers. Runs on the thread that
//! asks, to its end: whoever must be able to stop it runs it in a process of its own.
use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};

type Ref = *const c_void;
type Callback = unsafe extern "C" fn(Ref, Ref, Ref, usize, *const Ref, *mut Ref) -> Ref;
crate::system! { "/System/Library/Frameworks/JavaScriptCore.framework/JavaScriptCore";
    fn JSGlobalContextCreate(class: Ref) -> Ref;
    fn JSGlobalContextRelease(c: Ref);
    fn JSContextGetGlobalObject(c: Ref) -> Ref;
    fn JSStringCreateWithUTF8CString(s: *const c_char) -> Ref;
    fn JSStringRelease(s: Ref);
    fn JSStringGetMaximumUTF8CStringSize(s: Ref) -> usize;
    fn JSStringGetUTF8CString(s: Ref, b: *mut c_char, n: usize) -> usize;
    fn JSEvaluateScript(c: Ref, script: Ref, this: Ref, url: Ref, line: i32, e: *mut Ref) -> Ref;
    fn JSObjectMakeFunctionWithCallback(c: Ref, name: Ref, f: Callback) -> Ref;
    fn JSObjectSetProperty(c: Ref, o: Ref, name: Ref, v: Ref, attributes: u32, e: *mut Ref);
    fn JSObjectGetProperty(c: Ref, o: Ref, name: Ref, e: *mut Ref) -> Ref;
    fn JSValueToStringCopy(c: Ref, v: Ref, e: *mut Ref) -> Ref;
    fn JSValueCreateJSONString(c: Ref, v: Ref, indent: u32, e: *mut Ref) -> Ref;
    fn JSValueMakeString(c: Ref, s: Ref) -> Ref;
    fn JSValueMakeUndefined(c: Ref) -> Ref;
    fn JSValueIsObject(c: Ref, v: Ref) -> bool;
    fn JSValueIsUndefined(c: Ref, v: Ref) -> bool;
}
type Host<'a> = &'a mut dyn FnMut(&str) -> Result<String, String>;
thread_local! {
    /// The function of the script that runs on this thread.
    static HOST: RefCell<Option<*mut c_void>> = const { RefCell::new(None) };
}
struct Text(Ref);
impl Text {
    fn new(s: &str) -> Text {
        let c = CString::new(s.replace('\0', "\u{fffd}")).unwrap_or_default();
        // SAFETY: a valid C string.
        Text(api().map_or(std::ptr::null(), |a| unsafe { (a.JSStringCreateWithUTF8CString)(c.as_ptr()) }))
    }
    fn read(&self) -> String {
        let Some(a) = api().filter(|_| !self.0.is_null()) else { return String::new() };
        // SAFETY: the buffer has room for what the text may become.
        unsafe {
            let mut b = vec![0u8; (a.JSStringGetMaximumUTF8CStringSize)(self.0)];
            let n = (a.JSStringGetUTF8CString)(self.0, b.as_mut_ptr().cast(), b.len());
            b.truncate(n.saturating_sub(1));
            String::from_utf8_lossy(&b).into_owned()
        }
    }
}
impl Drop for Text {
    fn drop(&mut self) {
        if let Some(a) = api().filter(|_| !self.0.is_null()) {
            // SAFETY: ours, once.
            unsafe { (a.JSStringRelease)(self.0) }
        }
    }
}
fn said(c: Ref, v: Ref) -> String {
    let Some(a) = api() else { return String::new() };
    // SAFETY: a value of this context.
    unsafe {
        let mut line = String::new();
        if (a.JSValueIsObject)(c, v) {
            let read = |k: &str| {
                let n = (a.JSObjectGetProperty)(c, v, Text::new(k).0, std::ptr::null_mut());
                (!n.is_null() && !(a.JSValueIsUndefined)(c, n)).then(|| Text((a.JSValueToStringCopy)(c, n, std::ptr::null_mut())).read())
            };
            // the line of the script that led there, also from within what it called
            let of_script = read("stack").and_then(|s| s.lines().find_map(|l| l.split(SCRIPT).nth(1)?.strip_prefix(':')?.split(':').next()?.parse::<u32>().ok()));
            if let Some(n) = of_script.map(|n| n.to_string()).or_else(|| read("line")) {
                line = format!(" (line {n})")
            }
        }
        format!("{}{line}", Text((a.JSValueToStringCopy)(c, v, std::ptr::null_mut())).read())
    }
}
unsafe extern "C" fn called(c: Ref, _: Ref, _: Ref, n: usize, args: *const Ref, e: *mut Ref) -> Ref {
    let Some(a) = api() else { return std::ptr::null() };
    // SAFETY: the arguments are the engine's for this call; the function is that of `run`, further down this stack.
    unsafe {
        let given = if n > 0 { Text((a.JSValueToStringCopy)(c, *args, std::ptr::null_mut())).read() } else { String::new() };
        let host = HOST.with(|h| *h.borrow());
        let r = match host {
            Some(p) => {
                let f = &mut *(p as *mut Host);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&given))).unwrap_or_else(|_| Err("internal error".into()))
            }
            None => Err("the script is over".into()),
        };
        match r {
            Ok(s) => (a.JSValueMakeString)(c, Text::new(&s).0),
            Err(w) => {
                *e = (a.JSValueMakeString)(c, Text::new(&w).0);
                (a.JSValueMakeUndefined)(c)
            }
        }
    }
}
/// Where the text of a script is, for the engine.
const SCRIPT: &str = "pounce-script";
/// Runs a script; `host` is called by its function `__host(text)`. What the last expression came to, as JSON; or what went wrong, with the line.
pub fn run(before: &str, code: &str, host: Host) -> Result<String, String> {
    let a = api().ok_or("this macOS has no JavaScriptCore")?;
    let mut host = host;
    struct Back(Option<*mut c_void>);
    impl Drop for Back {
        fn drop(&mut self) {
            HOST.with(|h| *h.borrow_mut() = self.0.take())
        }
    }
    let _back = Back(HOST.with(|h| h.borrow_mut().replace((&raw mut host).cast())));
    // SAFETY: the context is made, used and released here; values are its own.
    unsafe {
        let c = (a.JSGlobalContextCreate)(std::ptr::null());
        struct End(Ref);
        impl Drop for End {
            fn drop(&mut self) {
                if let Some(a) = api() {
                    // SAFETY: ours, once.
                    unsafe { (a.JSGlobalContextRelease)(self.0) }
                }
            }
        }
        let _end = End(c);
        let n = Text::new("__host");
        let f = (a.JSObjectMakeFunctionWithCallback)(c, n.0, called);
        (a.JSObjectSetProperty)(c, (a.JSContextGetGlobalObject)(c), n.0, f, 0, std::ptr::null_mut());
        let mut last = (a.JSValueMakeUndefined)(c);
        for (text, url) in [(before, "pounce"), (code, SCRIPT)] {
            let mut e: Ref = std::ptr::null();
            let v = (a.JSEvaluateScript)(c, Text::new(text).0, std::ptr::null(), Text::new(url).0, 1, &mut e);
            if v.is_null() || !e.is_null() {
                return Err(said(c, e));
            }
            last = v
        }
        if (a.JSValueIsUndefined)(c, last) {
            return Ok("null".into());
        }
        let j = Text((a.JSValueCreateJSONString)(c, last, 0, std::ptr::null_mut()));
        Ok(if j.0.is_null() { "null".into() } else { j.read() })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_script_has_the_language_and_one_function() {
        let mut seen = vec![];
        let r = run("const twice = x => __host(x) + __host(x);", "var o = {n: 1 + 2, t: twice('a')}; o", &mut |s| {
            seen.push(s.to_string());
            Ok(format!("<{s}>"))
        });
        assert_eq!(r.unwrap(), r#"{"n":3,"t":"<a><a>"}"#);
        assert_eq!(seen, ["a", "a"]);
        for gone in ["require", "process", "fetch", "XMLHttpRequest", "setTimeout", "Deno", "std", "os"] {
            assert_eq!(run("", &format!("typeof {gone}"), &mut |_| Ok(String::new())).unwrap(), "\"undefined\"", "{gone}");
        }
        let e = run("", "1;\n2;\nnope.x", &mut |_| Ok(String::new())).unwrap_err();
        assert!(e.contains("nope") && e.contains("line 3"), "{e}");
        // thrown further down: where the script called it
        let e = run("\n\n\n\n\nfunction deep() { throw new Error('low') }", "1;\nfunction mine() {\ndeep()\n}\nmine()", &mut |_| Ok(String::new())).unwrap_err();
        assert!(e.contains("low") && e.contains("line 3"), "{e}");
        let e = run("", "try { __host('x') } catch (e) { 'caught ' + e }", &mut |_| Err("no".into())).unwrap();
        assert_eq!(e, "\"caught no\"");
    }
}
