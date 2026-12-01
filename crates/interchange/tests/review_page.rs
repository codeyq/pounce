//! The review page in a real browser (a profile of its own, no network): a comment is written and drawn, another answered and resolved with the
//! page's own controls; the file it gives back goes into the timeline.
use pn_base::*;
use pn_interchange::review::{self, Movie, Page, Version};
use pn_model::*;
use std::sync::Arc;

const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const DRIVE: &str = r##"<script>
window.addEventListener("load", function () {
  var out = [], q = function (s) { return document.querySelector(s); };
  try {
    URL.createObjectURL = function (b) { b.text().then(function (t) { document.body.setAttribute("data-out", t); }); return "#"; };
    window.prompt = function () { return "I agree 同意"; };
    var rows = document.querySelectorAll("article");
    out.push("rows " + rows.length, "first " + q("article p").textContent, "marks " + document.querySelectorAll("#track b").length);
    // answered and resolved
    document.querySelectorAll("article")[0].querySelectorAll(".acts button")[0].click();
    document.querySelectorAll("article")[0].querySelectorAll(".acts button")[1].click();
    // a drawing
    q("#pens button:nth-child(2)").click();
    var c = q("#c"), r;
    c.style.left = c.style.top = "0"; c.style.width = "200px"; c.style.height = "100px";
    c.setPointerCapture = function () {};
    r = c.getBoundingClientRect();
    var at = function (t, x, y) { c.dispatchEvent(new PointerEvent(t, { clientX: r.left + x * r.width, clientY: r.top + y * r.height, pointerId: 1, bubbles: true })); };
    at("pointerdown", 0.25, 0.5);
    at("pointermove", 0.75, 0.5);
    at("pointerup", 0.75, 0.5);
    q("#who").value = "Reviewer"; q("#text").value = "from the browser <b>片段</b>";
    q("#add").click();
    out.push("rows " + document.querySelectorAll("article").length, "tags " + document.querySelectorAll("article b").length);
    document.querySelector("[data-f=open]").click();
    out.push("open " + document.querySelectorAll("article").length);
    // the other version
    var sel = q("#version");
    out.push("versions " + Array.from(sel.options).map(function (o) { return o.textContent; }) + (sel.hidden ? " hidden" : "") + " " + q("video").src.split("/").pop());
    sel.value = "1"; sel.onchange();
    out.push(q("video").src.split("/").pop());
    q("#save").click();
  } catch (e) { out.push("error " + e); }
  document.body.setAttribute("data-said", out.join("; "));
});
</script>"##;

/// The document that a browser makes of a page when its scripts have run: without a window, with a profile of its own.
fn opened(name: &str, page: &str, budget: u64) -> String {
    assert!(std::path::Path::new(CHROME).exists(), "no browser");
    let dir = std::env::temp_dir().join(format!("pn-page-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("profile")).unwrap();
    let f = dir.join("page.html");
    std::fs::write(&f, page).unwrap();
    let o = std::process::Command::new(CHROME)
        .args(["--headless", "--disable-gpu", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-background-networking", "--disable-sync", "--mute-audio"])
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg(format!("--virtual-time-budget={budget}"))
        .arg("--dump-dom")
        .arg(format!("file://{}", f.display()))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn attr(dom: &str, k: &str) -> String {
    let a = dom.split_once(&format!(" {k}=\"")).unwrap_or_else(|| panic!("no {k}: {}", dom.chars().rev().take(2000).collect::<String>().chars().rev().collect::<String>())).1;
    a.split_once('"').unwrap().0.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", "\u{a0}").replace("&amp;", "&")
}
const UNLOCK: &str = r##"<script>
window.addEventListener("load", function () {
  var out = [], q = function (s) { return document.querySelector(s); }, tries = ["opem", "ope\u0301n 片"];
  URL.createObjectURL = function (b) { b.text().then(function (t) { document.body.setAttribute("data-out", t); }); return "#"; };
  function state() { return (q("#lock").hidden ? "open" : "locked") + " " + document.querySelectorAll("article").length + " " + document.title + " " + q("#wrong").textContent; }
  function say() { document.body.setAttribute("data-said", out.join("; ")); }
  out.push(state());
  function next() {
    if (!tries.length) {
      q("#who").value = "Reviewer"; q("#text").value = "behind the password"; q("#add").click(); q("#save").click();
      out.push("stored " + localStorage.length);
      return say();
    }
    q("#key").value = tries.shift();
    q("#unlock").click();
    (function wait() { if (q("#unlock").disabled && !q("#lock").hidden) return setTimeout(wait, 1); out.push(state()); say(); next(); })();
  }
  next();
});
</script>"##;

/// A page with a password: the browser opens it with that and with no other, shows what it holds, takes a comment, and keeps nothing.
#[test]
#[ignore = "drives a browser"]
fn a_browser_opens_a_sealed_page() {
    let r = FrameRate::new(25, 1);
    let c = Arc::new(Clip { id: 5, dur: r.from_frame(100), ..Default::default() });
    let mut s = Sequence {
        name: "Cut".into(),
        rate: r,
        video: vec![Arc::new(Track { id: 4, clips: vec![c], ..Default::default() })],
        comments: vec![Comment { uid: "a".into(), t: r.from_frame(10), author: "Li".into(), at: 100, text: "too dark 片段".into(), ..Default::default() }],
        ..Default::default()
    };
    let versions = vec![Version { name: "v1".into(), movie: Movie::Inside("video/mp4", vec![0; 1000]) }];
    let p = Page { title: "Secret cut", about: "", zh: false, versions, poster: None, password: "op\u{e9}n 片" };
    let page = String::from_utf8(review::page(&s, &p).unwrap()).unwrap().replace("</body>", &format!("{UNLOCK}</body>"));
    // the key is made on another thread: time of the page goes by while its timers wait for it
    let dom = opened("sealed", &page, 100_000_000);
    assert_eq!(attr(&dom, "data-said"), "locked 0 Review ; locked 0 Review Wrong password; open 1 Secret cut ; stored 0");
    let m = review::read(attr(&dom, "data-out").as_bytes(), &mut s).unwrap();
    assert_eq!((m.added.len(), m.changed.len(), m.unchanged), (1, 0, 1), "{m:?}");
    assert!(s.comments.iter().any(|c| c.text == "behind the password" && c.author == "Reviewer"));
}

#[test]
#[ignore = "drives a browser"]
fn a_browser_gives_comments_back() {
    let r = FrameRate::new(25, 1);
    let c = Arc::new(Clip { id: 5, dur: r.from_frame(100), ..Default::default() });
    let mut s = Sequence {
        name: "Cut".into(),
        rate: r,
        video: vec![Arc::new(Track { id: 4, clips: vec![c], ..Default::default() })],
        comments: vec![Comment { uid: "a".into(), t: r.from_frame(10), author: "Li".into(), at: 100, text: "too dark </script>".into(), ..Default::default() }],
        ..Default::default()
    };
    let p = Page { title: "Cut", about: "", zh: false, versions: vec![Version { name: "v2".into(), movie: Movie::Beside("none.mp4".into()) }, Version { name: "v1".into(), movie: Movie::Beside("older.mp4".into()) }], poster: None, password: "" };
    let page = String::from_utf8(review::page(&s, &p).unwrap()).unwrap().replace("</body>", &format!("{DRIVE}</body>"));
    let dom = opened("plain", &page, 5000);
    let attr = |k: &str| attr(&dom, k);
    assert_eq!(attr("data-said"), "rows 1; first too dark </script>; marks 1; rows 2; tags 0; open 1; versions v2,v1 none.mp4; older.mp4");
    let m = review::read(attr("data-out").as_bytes(), &mut s).unwrap();
    assert_eq!((m.added.len(), m.changed.len()), (1, 1), "{m:?}");
    let a = s.comments.iter().find(|c| c.uid == "a").unwrap();
    assert!(a.resolved && a.replies[0].text == "I agree 同意", "{a:?}");
    let n = s.comments.iter().find(|c| c.uid != "a").unwrap();
    assert_eq!((n.author.as_str(), n.text.as_str(), n.t), ("Reviewer", "from the browser <b>片段</b>", Time::ZERO));
    assert_eq!((n.shapes.len(), n.shapes[0].kind), (1, DrawingKind::Arrow));
    let p = &n.shapes[0].points;
    assert!((p[0][0] - 0.25).abs() < 0.01 && (p[1][0] - 0.75).abs() < 0.01, "{p:?}");
}
