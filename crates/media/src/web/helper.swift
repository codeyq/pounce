// The helper `pounce-web`: HTML graphics (OGraf) and panels, drawn by WebKit in a process of their own, which is sandboxed without the network
// (tools/PounceWeb.entitlements). It talks to Pounce over its standard input, a socket of a pair (crates/media/src/web/link.rs): a length (u32, little
// endian), that many bytes of JSON, and, when the JSON says "bytes": n, n raw bytes after it. It reads no file: what a page may load is sent by Pounce
// (`file`) and served from memory under ograf://t/. What else a page tries is held by layers, each measured alone (crates/media/tests/web_layers.rs):
// - the sandbox (no network.client) holds every connection of TCP that a page, a frame or a worker opens; not the datagrams of WebTransport (QUIC over
//   UDP), which WebKit's networking process sends outside of this process's container;
// - the policy of the page's content (`policy`: connect-src and worker-src) holds everything that was tried, TCP and UDP, also given the network;
// - WebKit's switches (`switchedOff`): WebTransport is not there at all, in pages, frames and workers (no UDP, and none of its TCP); no load of a page
//   goes to the network (`_loadsFromNetwork`: fetch, pictures, WebSocket, beacons; not WebTransport); WebRTC is off, as no rule list reaches it;
// - the content rule list (`rules`) holds loads, WebSocket and beacons that are not of ograf:, data:, blob: or about:; not WebTransport.
// So UDP is held twice (the policy, WebTransport switched off) and TCP four times.
import AppKit
import WebKit

// ------------------------------------------------------------------ the socket
let socketFd: Int32 = 0
let writeLock = NSLock()

func readFully(_ n: Int) -> Data? {
    var d = Data(count: n)
    var got = 0
    while got < n {
        let r = d.withUnsafeMutableBytes { p in read(socketFd, p.baseAddress! + got, n - got) }
        if r <= 0 { return nil }
        got += r
    }
    return d
}
func receive() -> ([String: Any], Data?)? {
    guard let head = readFully(4) else { return nil }
    let n = Int(UInt32(head[0]) | UInt32(head[1]) << 8 | UInt32(head[2]) << 16 | UInt32(head[3]) << 24)
    guard n <= 64 << 20, let body = readFully(n), let v = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else { return nil }
    var bytes: Data? = nil
    if let b = v["bytes"] as? Int {
        guard b >= 0, b <= 512 << 20, let d = readFully(b) else { return nil }
        bytes = d
    }
    return (v, bytes)
}
func writeAll(_ d: Data) -> Bool {
    var sent = 0
    while sent < d.count {
        let r = d.withUnsafeBytes { p in write(socketFd, p.baseAddress! + sent, d.count - sent) }
        if r <= 0 { return false }
        sent += r
    }
    return true
}
func send(_ v: [String: Any], _ bytes: Data? = nil) {
    var v = v
    if let b = bytes { v["bytes"] = b.count }
    guard let body = try? JSONSerialization.data(withJSONObject: v) else { return }
    var n = UInt32(body.count).littleEndian
    var all = Data(bytes: &n, count: 4)
    all.append(body)
    writeLock.lock()
    defer { writeLock.unlock() }
    if !writeAll(all) || !(bytes.map(writeAll) ?? true) { exit(0) }
}
func answer(_ id: Any?, _ v: [String: Any], _ bytes: Data? = nil) {
    var v = v
    v["id"] = id ?? NSNull()
    send(v, bytes)
}

// ------------------------------------------------------------------ what a page may load
let scheme = "ograf"
let rules = """
[{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
 {"trigger":{"url-filter":"^ograf:"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^blob:"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^about:"},"action":{"type":"ignore-previous-rules"}}]
"""
let policy = "default-src ograf: data: blob:; script-src ograf: data: blob: 'unsafe-inline' 'unsafe-eval'; style-src ograf: data: blob: 'unsafe-inline'; connect-src ograf: data: blob:; form-action 'none'; frame-src ograf: data: blob:; media-src ograf: data: blob:; worker-src 'none'"

/// What WebKit itself is told, whatever the policy and the rules: no load of a page goes to the network (`_loadsFromNetwork`; it does not hold WebTransport),
/// WebTransport (whose datagrams of UDP neither the sandbox, the rule list nor that switch holds) and WebRTC (which no rule list reaches) are not there at
/// all. A switch that the WebKit of a Mac lacks is said in "hello", and Pounce then draws no page (link.rs).
var missing: [String] = []
func switchedOff(_ c: WKWebViewConfiguration) {
    #if !PN_PLANT_NO_LOADS
    if c.responds(to: Selector(("_setLoadsFromNetwork:"))) { c.setValue(false, forKey: "loadsFromNetwork") } else { note("loadsFromNetwork") }
    #endif
    if c.preferences.responds(to: Selector(("_setPeerConnectionEnabled:"))) { c.preferences.setValue(false, forKey: "peerConnectionEnabled") } else { note("peerConnectionEnabled") }
    #if !PN_PLANT_NO_FEATURE
    feature(c.preferences, "WebTransportEnabled", false)
    #endif
}
func note(_ what: String) {
    if !missing.contains(what) { missing.append(what) }
}
/// A feature of WebKit by its key (`WKPreferences._features`), on or off. `must`: one that is not there is said.
func feature(_ p: WKPreferences, _ key: String, _ on: Bool, must: Bool = true) {
    typealias Set = @convention(c) (AnyObject, Selector, Bool, AnyObject) -> Void
    let sel = Selector(("_setEnabled:forFeature:"))
    let all = (WKPreferences.self as AnyObject).perform(Selector(("_features")))?.takeUnretainedValue() as? [NSObject] ?? []
    guard let f = all.first(where: { $0.value(forKey: "key") as? String == key }), let m = class_getInstanceMethod(WKPreferences.self, sel) else { return must ? note(key) : () }
    unsafeBitCast(method_getImplementation(m), to: Set.self)(p, sel, on, f)
}
/// The page of a graphic, which draws the same frame on every Mac: in UTC (the language is said when the helper starts, link.rs), as in the light, without the
/// chance that styles can take (`random()` in CSS, which each page draws anew).
func graphic(_ c: WKWebViewConfiguration) {
    for k in ["CSSRandomFunctionEnabled", "CSSRandomItemFunctionEnabled"] { feature(c.preferences, k, false, must: false) }
    c.processPool = utc
}
let utc: WKProcessPool = {
    guard let k = NSClassFromString("_WKProcessPoolConfiguration") as? NSObject.Type, k.instancesRespond(to: Selector(("setTimeZoneOverride:"))) else { return WKProcessPool() }
    let o = k.init()
    o.setValue("UTC", forKey: "timeZoneOverride")
    let sel = Selector(("_initWithConfiguration:"))
    guard WKProcessPool.instancesRespond(to: sel), let raw = (WKProcessPool.self as AnyObject).perform(Selector(("alloc")))?.takeUnretainedValue() else { return WKProcessPool() }
    return raw.perform(sel, with: o)?.takeUnretainedValue() as? WKProcessPool ?? WKProcessPool()
}()

func mime(_ path: String) -> String {
    switch (path as NSString).pathExtension.lowercased() {
    case "html", "htm": return "text/html"
    case "js", "mjs": return "text/javascript"
    case "css": return "text/css"
    case "json": return "application/json"
    case "svg": return "image/svg+xml"
    case "png": return "image/png"
    case "jpg", "jpeg": return "image/jpeg"
    case "gif": return "image/gif"
    case "webp": return "image/webp"
    case "woff": return "font/woff"
    case "woff2": return "font/woff2"
    case "ttf": return "font/ttf"
    case "otf": return "font/otf"
    case "txt": return "text/plain"
    default: return "application/octet-stream"
    }
}

final class Files: NSObject, WKURLSchemeHandler {
    var files: [String: Data] = [:]
    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url, url.host == "t" else {
            task.didFailWithError(NSError(domain: NSURLErrorDomain, code: NSURLErrorFileDoesNotExist)); return
        }
        // the path as the page names it, without what goes up: only what was sent is there
        let parts = url.path.split(separator: "/").map(String.init).filter { $0 != "." && !$0.isEmpty }
        let path = parts.joined(separator: "/").removingPercentEncoding ?? ""
        guard !parts.contains(".."), let d = files[path] else {
            task.didFailWithError(NSError(domain: NSURLErrorDomain, code: NSURLErrorFileDoesNotExist)); return
        }
        var head = ["Content-Type": mime(path), "Content-Length": "\(d.count)", "Content-Security-Policy": policy, "Access-Control-Allow-Origin": "ograf://t"]
        #if PN_PLANT_NO_POLICY
        head["Content-Security-Policy"] = nil
        #endif
        task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: head)!)
        task.didReceive(d)
        task.didFinish()
    }
    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}
}

// ------------------------------------------------------------------ views
final class View: NSObject, WKNavigationDelegate, WKScriptMessageHandlerWithReply {
    let id: Int
    let web: WKWebView
    let files: Files
    var entry = URL(string: "about:blank")!
    var loaded: ((String?) -> Void)?
    var calls: [Int: (Any?, String?) -> Void] = [:]
    var next = 0
    /// The page is being loaded again (`renew`): what is asked of it waits.
    var renewing = false
    var waiting: [() -> Void] = []
    var failed: String?
    init(id: Int, files: Files, config: WKWebViewConfiguration, width: CGFloat, height: CGFloat) {
        self.id = id
        self.files = files
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: height), configuration: config)
        super.init()
        web.navigationDelegate = self
        // transparent: what the page does not paint has no alpha
        web.setValue(false, forKey: "drawsBackground")
        // one pixel a point, whatever the displays are: the same frame on every Mac
        if web.responds(to: Selector(("_setOverrideDeviceScaleFactor:"))) { web.setValue(1.0, forKey: "overrideDeviceScaleFactor") }
    }
    /// Loads its page; what comes of it (nil: it is there).
    func load(_ done: @escaping (String?) -> Void) {
        loaded = { e in
            if let e = e { return done("the page does not load: \(e)") }
            // (its modules may still be on their way when WebKit says that it has finished)
            self.web.callAsyncJavaScript("if (document.readyState !== 'complete') await new Promise((r) => addEventListener('load', r, { once: true })); return true", arguments: [:], in: nil, in: .page) { _ in done(nil) }
        }
        web.load(URLRequest(url: entry))
    }
    func webView(_ w: WKWebView, decidePolicyFor a: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(["ograf", "about", "data", "blob"].contains(a.request.url?.scheme ?? "") && a.navigationType != .formSubmitted ? .allow : .cancel)
    }
    func webView(_ w: WKWebView, decidePolicyFor r: WKNavigationResponse, decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
        decisionHandler(r.canShowMIMEType ? .allow : .cancel)
    }
    func webView(_ w: WKWebView, didFinish n: WKNavigation!) { loaded?(nil); loaded = nil }
    func webView(_ w: WKWebView, didFail n: WKNavigation!, withError e: Error) { loaded?(e.localizedDescription); loaded = nil }
    func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) { loaded?(e.localizedDescription); loaded = nil }
    func webViewWebContentProcessDidTerminate(_ w: WKWebView) {
        loaded?("the page's process ended"); loaded = nil
        send(["ended": id, "error": "the page's process ended"])
    }
    // a call of the panel's page: Pounce decides and answers
    func userContentController(_ c: WKUserContentController, didReceive m: WKScriptMessage, replyHandler: @escaping (Any?, String?) -> Void) {
        guard let b = m.body as? [String: Any], let tool = b["tool"] as? String else { replyHandler(nil, "pounce.call(tool, args): tool is a name"); return }
        next += 1
        calls[next] = replyHandler
        send(["call": ["view": id, "seq": next, "tool": tool, "args": b["args"] ?? [String: Any]()]])
    }
}

final class Host: NSObject, NSApplicationDelegate {
    var views: [Int: View] = [:]
    var pending: [String: Data] = [:]
    var list: WKContentRuleList?
    /// What waits for the rules: no page opens without them.
    var waiting: [() -> Void] = []

    func applicationDidFinishLaunching(_ n: Notification) {
        Thread.detachNewThread { self.listen() }
        // (kept in the temporary folder of this process: in the sandbox that is its container's)
        let store = WKContentRuleListStore(url: URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("pounce-web-rules"))!
        store.compileContentRuleList(forIdentifier: "pounce-web", encodedContentRuleList: rules) { l, e in
            guard let l = l else { send(["fatal": "the rules of what a page may load: \(e?.localizedDescription ?? "")"]); exit(2) }
            self.list = l
            let w = self.waiting
            self.waiting = []
            for f in w { f() }
        }
    }
    func listen() {
        while let (v, bytes) = receive() {
            DispatchQueue.main.async { self.handle(v, bytes) }
        }
        exit(0)
    }
    func handle(_ v: [String: Any], _ bytes: Data?) {
        let id = v["id"]
        let op = v["op"] as? String ?? ""
        let view = (v["view"] as? Int).flatMap { views[$0] }
        switch op {
        case "hello":
            let sandboxed = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] != nil
            switchedOff(WKWebViewConfiguration())
            answer(id, ["ok": true, "sandboxed": sandboxed, "protocol": 1, "missing": missing])
        case "file":
            guard let p = v["path"] as? String, let d = bytes else { return answer(id, ["error": "file: path and bytes"]) }
            pending[p] = d
            answer(id, ["ok": true])
        case "open" where list == nil:
            waiting.append { self.handle(v, bytes) }
        case "open":
            guard let n = v["view"] as? Int, views[n] == nil, let entry = v["entry"] as? String else { return answer(id, ["error": "open: a new view and its entry"]) }
            let files = Files()
            files.files = pending
            pending = [:]
            let c = WKWebViewConfiguration()
            c.setURLSchemeHandler(files, forURLScheme: scheme)
            c.websiteDataStore = .nonPersistent()
            c.preferences.javaScriptCanOpenWindowsAutomatically = false
            switchedOff(c)
            if v["graphic"] as? Bool == true { graphic(c) }
            #if !PN_PLANT_NO_RULES
            c.userContentController.add(list!)
            #endif
            for s in v["scripts"] as? [String] ?? [] {
                c.userContentController.addUserScript(WKUserScript(source: s, injectionTime: .atDocumentStart, forMainFrameOnly: false))
            }
            let w = CGFloat(v["width"] as? Double ?? 320), h = CGFloat(v["height"] as? Double ?? 180)
            let view = View(id: n, files: files, config: c, width: w, height: h)
            if v["graphic"] as? Bool == true { view.web.appearance = NSAppearance(named: .aqua) }
            // the page is laid out at the timeline's size, drawn at the picture's
            if let z = v["zoom"] as? Double, z > 0 { view.web.pageZoom = CGFloat(z) }
            if v["bridge"] as? Bool == true {
                c.userContentController.addScriptMessageHandler(view, contentWorld: .page, name: "pounce")
            }
            views[n] = view
            view.entry = URL(string: "ograf://t/\(entry)")!
            view.load { e in
                if let e = e { return answer(id, ["error": e]) }
                answer(id, ["ok": true])
            }
        case "renew":
            // the same page anew: nothing that it kept is there, and what is asked of it next waits until it is loaded (nobody waits for it now)
            guard let view = view else { return answer(id, ["error": "no such view"]) }
            view.renewing = true
            view.load { e in
                view.renewing = false
                view.failed = e
                let w = view.waiting
                view.waiting = []
                for f in w { f() }
            }
            answer(id, ["ok": true])
        case "size":
            guard let view = view else { return answer(id, ["error": "no such view"]) }
            view.web.setFrameSize(NSSize(width: v["width"] as? Double ?? 320, height: v["height"] as? Double ?? 180))
            // (a panel on a display of another scale: the page keeps its size in points, its pixels are those of the display)
            if let z = v["zoom"] as? Double, z > 0 { view.web.pageZoom = CGFloat(z) }
            answer(id, ["ok": true])
        case "eval" where view?.renewing == true:
            view?.waiting.append { self.handle(v, bytes) }
        case "eval" where view?.failed != nil:
            answer(id, ["error": view?.failed ?? ""])
        case "eval":
            guard let view = view, let js = v["js"] as? String else { return answer(id, ["error": "eval: a view and its script"]) }
            view.web.callAsyncJavaScript(js, arguments: v["args"] as? [String: Any] ?? [:], in: nil, in: .page) { r in
                switch r {
                case .success(let x):
                    answer(id, ["ok": JSONSerialization.isValidJSONObject([x]) ? x : NSNull()])
                case .failure(let e):
                    let m = (e as NSError).userInfo["WKJavaScriptExceptionMessage"] as? String ?? e.localizedDescription
                    answer(id, ["error": m])
                }
            }
        case "snap":
            guard let view = view else { return answer(id, ["error": "no such view"]) }
            let cfg = WKSnapshotConfiguration()
            cfg.afterScreenUpdates = true
            let w = Int(view.web.frame.width), h = Int(view.web.frame.height)
            cfg.snapshotWidth = NSNumber(value: w)
            view.web.takeSnapshot(with: cfg) { img, e in
                guard let img = img, let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
                    return answer(id, ["error": "no picture: \(e?.localizedDescription ?? "")"])
                }
                var px = Data(count: w * h * 4)
                let ok: Bool = px.withUnsafeMutableBytes { p in
                    guard let ctx = CGContext(data: p.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
                    ctx.interpolationQuality = .high
                    ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
                    return true
                }
                if !ok { return answer(id, ["error": "no picture"]) }
                answer(id, ["ok": true, "width": w, "height": h, "scale": cg.width / max(w, 1)], px)
            }
        case "answer":
            guard let view = view, let seq = v["seq"] as? Int, let reply = view.calls.removeValue(forKey: seq) else { return }
            if let e = v["error"] as? String { reply(nil, e) } else { reply(v["ok"], nil) }
        case "close":
            if let view = view {
                view.web.navigationDelegate = nil
                view.web.configuration.userContentController.removeAllScriptMessageHandlers()
                views[view.id] = nil
            }
            answer(id, ["ok": true])
        default:
            answer(id, ["error": "unknown op '\(op)'"])
        }
    }
}

@_cdecl("pn_web_main")
public func pnWebMain() -> Int32 {
    signal(SIGPIPE, SIG_IGN)
    let app = NSApplication.shared
    app.setActivationPolicy(.prohibited)
    let host = Host()
    app.delegate = host
    app.run()
    return 0
}
