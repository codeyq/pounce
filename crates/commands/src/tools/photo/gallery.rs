//! A gallery for the web: a folder with one page that shows photos small side by side and large one by one, which a disk or any web server shows as it is. Nothing is
//! fetched from elsewhere, and the pictures say nothing of where they were taken or with what.
use super::*;

/// How many photos at once.
const PHOTOS: usize = 2000;
/// The longer side of the small pictures.
const SMALL: u32 = 480;
pub(super) const CAPTIONS: &[&str] = &["title", "name", "none"];

fn html(t: &str) -> String {
    t.chars().fold(String::new(), |mut s, c| {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&#39;"),
            c => s.push(c),
        }
        s
    })
}
/// What is written below a photo: its title (else nothing), or its name; and how it was taken.
fn says(m: &MediaItem, captions: &str, info: bool) -> (String, String) {
    let text = match captions {
        "title" => m.field("title").trim().to_string(),
        "name" => border::word(m, "name"),
        _ => String::new(),
    };
    let how = if info {
        ["camera", "lens", "focal", "aperture", "shutter", "iso"].iter().map(|w| border::word(m, w)).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ")
    } else {
        String::new()
    };
    (text, how)
}
const STYLE: &str = "*{box-sizing:border-box}body{margin:0;font:15px/1.45 -apple-system,BlinkMacSystemFont,\"Helvetica Neue\",\"PingFang SC\",sans-serif;background:var(--bg);color:var(--fg)}
header{padding:40px 24px 8px;max-width:1600px;margin:auto}h1{font-weight:600;font-size:28px;margin:0}.count{opacity:.6;margin-top:4px}
main{display:grid;grid-template-columns:repeat(auto-fill,minmax(var(--cell),1fr));gap:10px;padding:16px 24px 48px;max-width:1600px;margin:auto}
figure{margin:0}figure a{display:block;aspect-ratio:var(--r);background:var(--card);overflow:hidden;border-radius:4px}
figure img{width:100%;height:100%;object-fit:cover;display:block}figcaption{font-size:13px;opacity:.75;margin-top:6px}
#big{position:fixed;inset:0;background:rgba(0,0,0,.94);display:none;align-items:center;justify-content:center;flex-direction:column;z-index:9}
#big.on{display:flex}#big img{max-width:96vw;max-height:86vh;object-fit:contain}#big p{color:#ddd;font-size:14px;margin:12px 0 0;text-align:center;padding:0 16px}
#big button{position:absolute;background:none;border:0;color:#fff;font-size:34px;cursor:pointer;padding:16px;opacity:.7}#big button:hover{opacity:1}
#prev{left:4px;top:50%;transform:translateY(-50%)}#next{right:4px;top:50%;transform:translateY(-50%)}#close{right:4px;top:0}";
const SCRIPT: &str = "const f=[...document.querySelectorAll('figure a')],b=document.getElementById('big'),im=b.querySelector('img'),p=b.querySelector('p');let i=-1;
function show(n){i=(n+f.length)%f.length;const a=f[i];im.src=a.href;im.alt=a.dataset.says||'';p.textContent=a.dataset.says||'';b.classList.add('on');history.replaceState(null,'','#'+(i+1))}
function hide(){b.classList.remove('on');i=-1;history.replaceState(null,'',location.pathname)}
f.forEach((a,n)=>a.addEventListener('click',e=>{e.preventDefault();show(n)}));
document.getElementById('prev').onclick=()=>show(i-1);document.getElementById('next').onclick=()=>show(i+1);document.getElementById('close').onclick=hide;
b.addEventListener('click',e=>{if(e.target===b)hide()});
document.addEventListener('keydown',e=>{if(i<0)return;if(e.key==='ArrowLeft')show(i-1);else if(e.key==='ArrowRight')show(i+1);else if(e.key==='Escape')hide()});
let x0=null;b.addEventListener('touchstart',e=>{x0=e.touches[0].clientX},{passive:true});
b.addEventListener('touchend',e=>{if(x0===null)return;const d=e.changedTouches[0].clientX-x0;if(Math.abs(d)>50)show(i+(d<0?1:-1));x0=null});
const h=parseInt(location.hash.slice(1));if(h>0&&h<=f.length)show(h-1);";

pub(super) fn gallery(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    ensure!(list.len() <= PHOTOS, "a gallery has {PHOTOS} photos at the most; these are {}", list.len());
    let folder = abs_path(a.need("folder")?);
    let long = match a.get("within") {
        Some(v) => v["long"].as_f64().filter(|n| (640.0..=6144.0).contains(n)).context("within: {long: 2048}, the longer side of the large photos, 640 to 6144")?,
        None => 2048.0,
    };
    let captions = a.str("captions").unwrap_or("title");
    ensure!(CAPTIONS.contains(&captions), "captions: '{captions}' is none of {}", CAPTIONS.join(", "));
    let (info, dark) = (a.bool("info").unwrap_or(false), a.bool("dark").unwrap_or(true));
    let title = a.str("title").map(str::to_string).unwrap_or_else(|| list[0].0.name.clone());
    let quality = a.f64("quality").unwrap_or(0.9);
    ensure!((0.3..=1.0).contains(&quality), "quality: {quality} is out of range 0.3 to 1");
    // every name, before anything is written
    let digits = list.len().to_string().len().max(3);
    let name = |i: usize| format!("{:0digits$}.jpg", i + 1);
    let page = folder.join("index.html");
    let mut files = vec![page.clone()];
    for i in 0..list.len() {
        files.push(folder.join("large").join(name(i)));
        files.push(folder.join("small").join(name(i)));
    }
    files.iter().try_for_each(|f| crate::files::may_put(app, a, f))?;
    let made = all_of(c, list.len(), "making the gallery", &|i| {
        let x = &list[i];
        let m = p.media.get(&x.1.media).context("media")?;
        let big = proof::small(app, &p, &x.0, &x.1, m, (long, long), "srgb")?;
        let little = proof::small(app, &p, &x.0, &x.1, m, (SMALL as f64, SMALL as f64), "srgb")?;
        let q = quality as f32;
        Ok(((big.w, big.h), pn_media::encode_image(&big, ImageFormat::Jpeg, q)?, pn_media::encode_image(&little, ImageFormat::Jpeg, q.min(0.85))?, (little.w, little.h)))
    })?;
    let mut figures = String::new();
    for (i, (x, (size, ..))) in list.iter().zip(&made).enumerate() {
        let m = p.media.get(&x.1.media).context("media")?;
        let (text, how) = says(m, captions, info);
        let all = [text.as_str(), how.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" — ");
        let below = if all.is_empty() { String::new() } else { format!("<figcaption>{}</figcaption>", html(&all)) };
        figures += &format!(
            "<figure><a href=\"large/{n}\" data-says=\"{says}\" style=\"--r:{w}/{h}\"><img src=\"small/{n}\" width=\"{w}\" height=\"{h}\" loading=\"lazy\" alt=\"{alt}\"></a>{below}</figure>\n",
            n = name(i), says = html(&all), w = size.0, h = size.1, alt = html(&text)
        );
    }
    let colours = if dark { "--bg:#111;--fg:#eee;--card:#222" } else { "--bg:#fafafa;--fg:#222;--card:#e8e8e8" };
    let lang = if title.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) { "zh" } else { "en" };
    let doc = format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"generator\" content=\"Pounce\">\
<title>{t}</title><style>:root{{{colours};--cell:260px}}{STYLE}</style></head><body>\n<header><h1>{t}</h1><div class=\"count\">{n}</div></header>\n<main>\n{figures}</main>\n\
<div id=\"big\"><button id=\"close\" aria-label=\"Close\">×</button><button id=\"prev\" aria-label=\"Previous\">‹</button><img alt=\"\"><p></p><button id=\"next\" aria-label=\"Next\">›</button></div>\n\
<script>{SCRIPT}</script></body></html>\n",
        t = html(&title), n = list.len()
    );
    // (a folder that somebody named, as they would make it)
    pn_base::ground::folder(&folder.join("large"))?;
    pn_base::ground::folder(&folder.join("small"))?;
    crate::makers::photos_of(&p, list.iter().map(|x| (&*x.0, &*x.1)), || {
        for (i, (_, big, little, _)) in made.iter().enumerate() {
            crate::files::put(app, a, &folder.join("large").join(name(i)), big)?;
            crate::files::put(app, a, &folder.join("small").join(name(i)), little)?;
        }
        crate::files::put(app, a, &page, doc.as_bytes())
    })?;
    crate::files::remember(app, &page);
    let sizes: Vec<Value> = list.iter().zip(&made).map(|(x, (s, ..))| json!({"clip": cid(x.1.id), "size": [s.0, s.1]})).collect();
    Ok(json!({"page": page, "folder": folder, "photos": sizes}).into())
}
