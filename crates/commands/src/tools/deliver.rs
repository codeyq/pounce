//! Films for studios and platforms: what their content credentials say, keys for cinemas, other Macs that render, the page of a platform with everything in hand.
//! Nothing here opens a connection: a key and a job are files, a page is opened by the person.
use super::*;
use pn_engine::{cinema, farm, looks};
use pn_model::edit as ed;
use rayon::prelude::*;
use std::path::{Path, PathBuf};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "deliver", title: "Cinemas, platforms, other Macs", zh: "影院、平台与其他 Mac", core: false, ro: false, destr: true, idem: false,
        ops: &["credentials", "kdm", "upload", "nodes", "node_add", "dispatch", "recall", "retry"],
        desc: "op=credentials: what an AI did to the clips of a timeline (or of the job that is named, with what an AI chose of its own settings: size, rate, colours, burn-ins, watermark), by whom, and what a movie will say of it with settings.credentials=true (C2PA; off by default; signed with a key that is made for the one movie, so checkers call the signer unknown; no name but credentials_name); with path: what a movie says, whether it is unchanged and whether the signature holds. kdm(path: an encrypted DCP that this Mac has made (settings.encrypt=true), cert: the certificate of the device that plays it, window: [from, to] such as 2027-03-01T10:00, to?: the file .xml, signer?: [certificates, private key]): a key delivery message (SMPTE ST 430-1). The person is asked. upload(job | path, service: youtube|bilibili|vimeo|tiktok|frameio|dropbox_replay, title?, text?): the movie, title, text with chapters and cover for the page of the platform; nothing is sent, the person opens the page. nodes(folder): Macs that render for a shared folder, and its jobs. node_add(folder, on?, allow?): this Mac renders for it; only the person says so. dispatch(job, folder): puts a job of the queue there; footage has to lie in the folder; the film comes there. recall(id, folder) ends one, retry(id, folder) tries one again.",
        schema: || obj(json!({"path": st("credentials, upload: a movie; kdm: the folder of the package."), "timeline": tl_s(), "cert": st("Certificate of the cinema's device (PEM or DER)."), "window": strs("From and to."), "to": st("Where the message goes (.xml)."), "overwrite": boolean("Replace an existing file."), "signer": strs("Files: certificates, private key. Default: this Mac's own."), "job": st("job:<id>"), "service": en(&looks::UPLOADS.map(|u| u.id), "Platform."), "title": st("Title."), "text": st("Description."), "folder": st("A folder that all Macs see."), "id": st("A job of that folder."), "on": boolean("node_add: false ends it."), "allow": strs("node_add: jobs (ids) of one folder (folder; else that of the settings; else the one this Mac rendered for last that has it) whose files of more than one name (hard links) this Mac reads, as op=nodes showed them (id@seen: as it showed them then); only the person says so.")})),
        run,
    }.into()]
}
/// What an AI did, by clip.
fn by_clip(s: &Sequence) -> Vec<Value> {
    s.tracks().flat_map(|t| &t.clips).filter(|c| !c.by_ai.is_empty()).map(|c| json!({"clip": cid(c.id), "name": c.name, "by": c.by_ai})).collect()
}
fn credentials(app: &App, a: &Args) -> Result<Value> {
    if let Some(p) = a.str("path") {
        let f = abs_path(p);
        let Some(x) = pn_media::credentials::read(&f)? else { return Ok(json!({"path": f, "credentials": null, "note": "the file has no content credentials (C2PA)"})) };
        let did: Vec<Value> = x.did.iter().map(|d| json!({"action": d.action, "by": d.by, "what": d.what, "source": d.source, "seconds": d.spans})).collect();
        let holds = |v: Option<bool>| v.map_or(json!("not looked at here"), |b| json!(b));
        return Ok(json!({"path": f, "credentials": {"made_with": x.made_with, "signer": x.signer, "signer_known": false, "name": x.name, "unchanged": holds(x.whole), "signature": holds(x.signed), "did": did}}));
    }
    let p = app.project();
    // (of a job: of its timeline, with what an AI chose of its own settings)
    let job = match a.get("job") {
        Some(v) => Some(super::render::job_id(v).and_then(|id| pn_engine::job::job(&p, id)).with_context(|| format!("job: {v} is no job of the queue; job(op=list) lists them"))?),
        None => None,
    };
    let s = match &job {
        Some(j) => pn_engine::job::sequence(&p, j).cloned().context("the timeline of the job is gone")?,
        None => app.seq(a)?,
    };
    let own = job.as_ref().map(|j| j.by_ai.clone()).unwrap_or_default();
    // (its burn-ins, where they draw names)
    let set = job.as_ref().and_then(|j| pn_engine::export::ExportSettings::from_params(&j.params).ok());
    let film = pn_engine::export::credentials::of_job(&p, &s, (Time::ZERO, s.duration()), &own, set.as_ref());
    let film: Vec<Value> = film.into_iter().map(|(by, what, v)| json!({"by": by, "what": what, "seconds": v.iter().map(|x| (x.0.secs(), x.1.secs())).collect::<Vec<_>>()})).collect();
    let mut o = json!({"timeline": s.name, "clips": by_clip(&s), "film": film, "note": "a movie says this with credentials=true (settings of the job). It is signed with a key that is made for it, so checkers say: unknown signer"});
    if let Some(j) = &job {
        o["job"] = json!({"job": format!("job:{}", j.id), "by": j.by_ai})
    }
    Ok(o)
}
/// "2027-03-01T10:00", "2027-03-01", with a zone or in the time of this Mac: the moment at which its clock shows that time, also on the days when summer time
/// begins or ends. Of an hour that comes twice, the first; one that the clocks jump over, and a day or an hour that the calendar does not have, are said.
fn moment(s: &str) -> Result<i64> {
    let t = s.trim().replace(' ', "T");
    let full = match t.len() {
        10 => format!("{t}T00:00:00"),
        16 => format!("{t}:00"),
        _ => t.clone(),
    };
    let zoned = full.len() > 19;
    let u = pn_media::kdm::unix(&full).with_context(|| {
        format!("window: '{s}' is no time of the calendar (days as the month has them, hours 0 to 23, minutes 0 to 59); e.g. 2027-03-01T10:00")
    })?;
    if zoned {
        return Ok(u);
    }
    // (the offset of the zone at the moment itself, not at the time read as UTC: of those that hold a day before and after, the one that gives that time)
    let at = [u - 86400, u, u + 86400].map(|t| u - sys::zone_offset(t)).into_iter().filter(|t| t + sys::zone_offset(*t) == u).min();
    at.with_context(|| format!("window: '{s}' is no time on the clocks of this Mac: they jump over that hour when summer time begins; give an hour later"))
}
/// What a message is made of, as it is asked about: the device as its certificate names it (the name of the file is whoever asks's own, and stands beside it).
pub(crate) fn kdm_for(a: &Value) -> String {
    let f = |k: &str| file_name(a[k].as_str().unwrap_or("")).to_string();
    let w: Vec<&str> = a["window"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let device = match a["cert"].as_str().map(|c| cinema::device(&abs_path(c))) {
        Some(Ok((name, print))) => format!("the device '{name}' (certificate {print}, file {})", f("cert")),
        _ => format!("a device whose certificate cannot be read (file {})", f("cert")),
    };
    format!("the encrypted film {} for {device}, from {}", f("path"), w.join(" to "))
}
fn kdm(app: &App, a: &Args) -> Result<Value> {
    let (package, cert) = (abs_path(a.need("path")?), abs_path(a.need("cert")?));
    let w = a.strings("window");
    ensure!(w.len() == 2, "window: from and to, e.g. [\"2027-03-01T10:00\", \"2027-03-08T02:00\"]");
    let signer = match &a.strings("signer")[..] {
        [] => None,
        [c, k] => Some((abs_path(c), abs_path(k))),
        _ => bail!("signer: two files, the certificates and the private key"),
    };
    let asked = cinema::Asked { package: &package, certificate: &cert, signer, window: (moment(&w[0])?, moment(&w[1])?) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    // (a window the wrong way round is said as such, further on)
    ensure!(asked.window.1 > now || asked.window.0 > asked.window.1, "window: it ended at {}, before now: a key for a time that is over opens nothing; give one that ends later", w[1]);
    let m = cinema::message(&asked)?;
    let to = match a.str("to") {
        Some(t) => crate::files::ended(abs_path(t), &["xml"]),
        None => pn_engine::job::free_path(&package.with_file_name(format!("KDM_{}_{}.xml", m.title, file_stem(&cert.to_string_lossy())))),
    };
    crate::files::put(app, a, &to, m.text.as_bytes())?;
    Ok(json!({"path": to, "title": m.title, "composition": m.cpl, "device": m.device, "keys": m.keys, "from": w[0], "to": w[1]}))
}
/// What a platform will not take of chapters of a movie that is so long, as `marker op=chapters` says it of a timeline (`pn_model::edit::chapter_faults`).
fn chapter_faults(list: &[(Time, String)], length: Time) -> Vec<String> {
    let clock = |t: Time| ed::chapter_lines(&[(t, "x".into())]).trim_end_matches(" x").to_string();
    let named: Vec<&(Time, String)> = list.iter().filter(|c| !c.1.trim().is_empty()).collect();
    let at: Vec<ed::ChapterAt> = named.iter().enumerate().map(|(i, c)| ed::ChapterAt { marker: i as Id, title: c.1.split_whitespace().collect::<Vec<_>>().join(" "), t: c.0, end: named.get(i + 1).map_or(length.max(c.0), |n| n.0), thumb: c.0 }).collect();
    let min = ed::CHAPTER_MIN.secs();
    ed::chapter_faults(&at, Time::ZERO, ed::CHAPTER_MIN)
        .into_iter()
        .filter_map(|(f, i)| {
            let c = i.and_then(|i| at.get(i as usize));
            let who = c.map(|c| format!("the chapter '{}' at {}", c.title, clock(c.t))).unwrap_or_default();
            Some(match f {
                ed::ChapterFault::Close => format!("{who} is {:.1} s long: platforms take chapters of {min:.0} s at least", c.map_or(0.0, |c| (c.end - c.t).secs())),
                ed::ChapterFault::Start => format!("the first chapter begins at {}: platforms take chapters only when one begins at 0:00", at.first().map_or(String::new(), |c| clock(c.t))),
                ed::ChapterFault::Few => "the movie has fewer than three chapters: platforms take three at least".into(),
                ed::ChapterFault::Untitled | ed::ChapterFault::Thumbnail => return None,
            })
        })
        .collect()
}
/// The longest side of a cover that a platform page asks for, as JPEG: 1280 × 720, under 2 MB (YouTube Help, "Add video thumbnails"); the others take a picture
/// of the movie's own shape.
const COVER: (u32, u32) = (1280, 720);
const COVER_BYTES: usize = 2 << 20;
/// Pictures of a movie that are looked at for its cover.
const LOOKS: i32 = 8;
/// A cover of the movie, where the job named none: the picture that stands for its first chapter, else the best of a few (`pn_story::cover`); as JPEG beside the movie. One that lies
/// there already and was made after the movie is the cover in hand (the person may have made it another one); one of an earlier movie of that name is left as it
/// is, and the cover of this one is made beside it.
fn cover_of(app: &App, a: &Args, movie: &Path, at: Option<Time>) -> Result<PathBuf> {
    let stem = file_stem(&movie.to_string_lossy()).to_string();
    let to = movie.with_file_name(format!("{stem} cover.jpg"));
    let made = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    let film = made(movie).context("the movie is not there")?;
    let all = [to.clone()].into_iter().chain((2..100).map(|n| movie.with_file_name(format!("{stem} cover {n}.jpg"))));
    if let Some(c) = all.filter(|c| made(c).is_some_and(|t| t >= film)).max_by_key(|c| made(c)) {
        return Ok(c);
    }
    let info = pn_media::probe(movie)?;
    ensure!(info.has_video(), "{} has no pictures for a cover", movie.display());
    let (w, h) = (info.video.first().map_or(16, |v| v.width), info.video.first().map_or(9, |v| v.height));
    let (mw, mh) = if h > w { (COVER.1, COVER.0) } else { COVER };
    let (w, h, px) = match at.filter(|t| *t < info.duration) {
        Some(t) => pn_media::thumbnail(movie, 0, t, mw, mh, true)?,
        None => {
            // (somebody waits for it: pictures that are quick to have, small, side by side)
            let of = |i: i32| info.duration.mul_f64((i as f64 + 0.5) / LOOKS as f64);
            let score = |i: i32| {
                let (w, h, bgra) = pn_media::thumbnail(movie, 0, of(i), 640, 640, false).ok()?;
                pn_story::cover::see(&pn_vision::frames::Picture { w, h, bgra }).ok().map(|s| (s.score, i))
            };
            let seen: Vec<(f32, i32)> = (0..LOOKS).into_par_iter().filter_map(score).collect();
            // (of equal ones the first; of none that could be looked at one a third into it)
            let best = seen.into_iter().reduce(|a, b| if b.0 > a.0 { b } else { a }).map_or(Time(info.duration.0 / 3), |x| of(x.1));
            pn_media::thumbnail(movie, 0, best, mw, mh, false)?
        }
    };
    let img = pn_media::Image { w, h, px: px.chunks_exact(4).map(|b| [b[2] as f32 / 255.0, b[1] as f32 / 255.0, b[0] as f32 / 255.0, 1.0]).collect(), color_space: "srgb".into() };
    let mut q = 0.92;
    let bytes = loop {
        let b = pn_media::encode_image(&img, pn_media::ImageFormat::Jpeg, q)?;
        if b.len() < COVER_BYTES || q < 0.4 {
            break b;
        }
        q -= 0.1
    };
    let to = pn_engine::job::free_path(&to);
    crate::files::put(app, a, &to, &bytes)?;
    Ok(to)
}
/// Everything that the page of a platform asks for.
pub struct Hand {
    pub movie: PathBuf,
    pub title: String,
    pub text: String,
    pub cover: String,
    /// The cover was made of the movie here: the job named none.
    pub proposed: bool,
    /// What the platform will not take of its chapters.
    pub chapter_faults: Vec<String>,
    pub service: looks::Upload,
}
/// Of a job that is done, or of a movie.
pub fn in_hand(app: &App, a: &Args, job: Option<Id>, path: Option<&str>, service: &str, title: Option<&str>, text: Option<&str>) -> Result<Hand> {
    let service = *looks::UPLOADS.iter().find(|u| u.id == service).with_context(|| format!("service: {}", looks::UPLOADS.map(|u| u.id).join(", ")))?;
    let p = app.project();
    let (mut own, mut said, mut cover, mut chapters, mut thumb) = (String::new(), String::new(), String::new(), vec![], None);
    let movie = match (job, path) {
        (Some(id), _) => {
            let st = app.engine.exporter.status(id).filter(|s| s.state == JobState::Done).with_context(|| format!("job:{id} is not rendered yet: the page takes a movie that is there"))?;
            // the chapters of what was rendered, whatever the timeline has become since
            chapters = st.chapters.clone();
            if let Some(j) = pn_engine::job::job(&p, id) {
                let set = pn_engine::export::ExportSettings::from_params(&j.params)?;
                own = j.params.text("title").into();
                said = set.metadata.iter().find(|m| m.0 == "description").map(|m| m.1.clone()).unwrap_or_default();
                // (whoever wrote the film: what it calls a cover is a picture)
                cover = Some(set.cover.clone()).filter(|c| !c.is_empty() && pn_engine::carry::looked::at(pn_engine::carry::looked::Is::Picture, &abs_path(c)).is_ok()).unwrap_or_default();
                if let Some((s, r)) = pn_engine::job::sequence(&p, &j).and_then(|s| Some((s, pn_engine::job::range(&j, s).ok()?))) {
                    let from = s.rate.from_frame(r.0);
                    // (the picture of the first chapter as the timeline has it, where its chapters are still those of the movie)
                    let now = ed::chapters(s, from, s.rate.from_frame(r.1));
                    let same = now.iter().map(|c| (c.t - from, c.title.clone())).eq(chapters.iter().cloned());
                    thumb = now.first().filter(|_| same).map(|c| c.thumb - from);
                    own = if own.is_empty() { s.name.clone() } else { own }
                }
            }
            PathBuf::from(st.path)
        }
        (None, Some(f)) => abs_path(f),
        _ => bail!("job, or path: which movie"),
    };
    ensure!(movie.is_file(), "{} is not there any more", movie.display());
    // (a movie says itself what it is: what it holds stands before what the job remembers)
    let held = pn_media::words(&movie).map(|w| w.chapters).unwrap_or_default();
    if !held.is_empty() {
        chapters = held
    }
    let own = if own.is_empty() { file_stem(&movie.to_string_lossy()).to_string() } else { own };
    let lines = ed::chapter_lines(&chapters);
    let length = pn_media::probe(&movie).map(|m| m.duration).unwrap_or_default();
    let faults = if chapters.is_empty() { vec![] } else { chapter_faults(&chapters, length) };
    let text = [text.unwrap_or(&said).trim(), &lines].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let proposed = cover.is_empty();
    if proposed {
        cover = cover_of(app, a, &movie, thumb).map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|e| {
            logw!("deliver", "{e:#}");
            String::new()
        });
    }
    Ok(Hand { movie, title: title.unwrap_or(&own).into(), text, cover, proposed, chapter_faults: faults, service })
}
fn upload(app: &App, a: &Args) -> Result<Value> {
    let job = a.get("job").map(|v| super::render::job_id(v).with_context(|| format!("cannot read {v} as a job; use job:<id>"))).transpose()?;
    let h = in_hand(app, a, job, a.str("path"), a.need("service")?, a.str("title"), a.str("text"))?;
    let presets: Vec<&str> = pn_engine::export::PRESETS.iter().filter(|p| p.id.starts_with(h.service.preset)).map(|p| p.id).collect();
    h.chapter_faults.iter().for_each(|f| crate::value::warn(format!("{f}; marker op=chapters says where")));
    if h.proposed && !h.cover.is_empty() {
        crate::value::warn(format!("the job names no cover: {} is a picture of the movie that is proposed; settings.cover names another one", file_name(&h.cover)))
    }
    Ok(json!({"movie": h.movie, "title": h.title, "text": h.text, "cover": h.cover, "cover_proposed": h.proposed && !h.cover.is_empty(), "page": h.service.page.url(), "presets": presets, "sent": false,
        "note": format!("nothing was sent. The person opens the page of {} (Deliver page, the job, Upload), signed in with their own account, and chooses the movie there", h.service.name)}))
}
impl App {
    /// Renders for the folder that the settings of this Mac name, as long as they say so (Settings › Connections). Called by the window, again and again.
    pub fn follow_nodes(self: &Arc<Self>, folder: &str) {
        let on = self.doors.open(crate::doors::Door::Nodes);
        let mut g = self.node.lock();
        if !on && g.is_none() {
            return;
        }
        let want = (on && !folder.is_empty()).then(|| abs_path(folder));
        // (storage that is not there is asked for again after a while)
        if g.as_ref().map(|n| &n.0) == want.as_ref() && g.as_ref().is_none_or(|n| n.1.as_ref().err().is_none_or(|t: &std::time::Instant| t.elapsed().as_secs() < 30)) {
            return;
        }
        *g = None;
        self.doors.tell(crate::doors::Door::Nodes, "");
        let Some(dir) = want else { return };
        let me = Arc::downgrade(self);
        let told = move |what: &str| {
            if let Some(a) = me.upgrade() {
                a.doors.tell(crate::doors::Door::Nodes, what)
            }
        };
        match farm::Worker::start(self.engine.exporter.clone(), &dir, told) {
            Ok(w) => *g = Some((dir, Ok(w))),
            Err(e) => {
                logw!("farm", "{e:#}");
                self.doors.tell(crate::doors::Door::Nodes, &format!("{e:#}"));
                *g = Some((dir, Err(std::time::Instant::now())))
            }
        }
    }
}
fn node_add(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    // jobs whose files of more than one name this Mac reads (`farm::MANY`): the person at this Mac says so, for each job
    let allow = a.strings("allow");
    if !allow.is_empty() {
        ensure!(
            crate::doors::person(app, c) || crate::doors::typed(app, c, &app.may_open, &crate::doors::consent(crate::doors::Door::Nodes)),
            "only the person at this Mac lets it read a file of more than one name for a job of others: pounce call at a terminal (without one: --allow connections). Nothing was changed"
        );
        // (each job as it is now, of one folder: the one named here, else the one of the settings where it has the job, else the one that this Mac
        // rendered for last that has it: `farm::allow`; never a job of that name in another folder)
        let set = app.prefs.read().clone().and_then(|h| h.list().ok()).and_then(|l| l.iter().find(|x| x["id"] == "render_folder").and_then(|x| x["value"].as_str().map(str::to_string)));
        let set = set.filter(|f| !f.is_empty()).map(|f| abs_path(&f));
        let named = a.str("folder").filter(|f| !f.is_empty()).map(abs_path);
        let mut jobs = vec![];
        for id in &allow {
            // (exactly what was shown: deliver op=nodes marks it)
            let (id, mark) = farm::job_and_mark(id);
            let one = named.clone().or_else(|| set.clone().filter(|f| farm::jobs(f).iter().any(|j| j.id == id)));
            let o = farm::allow(id, mark, one.as_deref())?;
            jobs.push(json!({"id": id, "folder": o.folder, "files": o.files}));
        }
        if a.get("folder").is_none() {
            return Ok(json!({"allowed": jobs.iter().map(|j| j["id"].clone()).collect::<Vec<_>>(), "jobs": jobs}));
        }
    }
    let (on, dir) = (a.bool("on") != Some(false), abs_path(a.need("folder")?));
    // (who asks is looked at first, wherever Pounce runs)
    ensure!(
        !on || crate::doors::person(app, c) || crate::doors::typed(app, c, &app.may_open, &crate::doors::consent(crate::doors::Door::Nodes)),
        "only the person at this Mac says that it renders for others: Settings > Connections, or pounce call at a terminal (without one: --allow connections). Nothing was changed"
    );
    let host = app.prefs.read().clone().context("Pounce has to be open on this Mac to render for others: settings are not available here")?;
    ensure!(!on || dir.is_dir(), "there is no folder {}: it lies on storage that every Mac sees", dir.display());
    let mut v = serde_json::Map::new();
    if on {
        v.insert("render_folder".into(), json!(dir));
    }
    v.insert("render_nodes".into(), json!(on));
    host.set(&v)?;
    Ok(json!({"folder": dir, "renders": on}))
}
/// `seen`: the person is shown it: what a job asks them to allow is kept as they see it (`farm::show`).
fn nodes(dir: &Path, seen: bool) -> Value {
    let job = |j: &farm::Job| {
        let mut o = farm::told(j);
        if let Some(m) = seen.then(|| farm::show(dir, j)).flatten() {
            o["seen"] = json!(m)
        }
        o
    };
    let macs: Vec<Value> = farm::nodes(dir).iter().map(|n| json!({"name": n.name, "there": n.there, "doing": n.doing, "version": n.version, "this_mac": n.mine})).collect();
    json!({"folder": dir, "macs": macs, "jobs": farm::jobs(dir).iter().map(job).collect::<Vec<_>>()})
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let folder = || a.need("folder").map(abs_path);
    let nodes = |dir: &Path| nodes(dir, crate::doors::person(app, c) || c.actor == "cli");
    Ok(match a.op() {
        "credentials" => credentials(app, a)?,
        "kdm" => kdm(app, a)?,
        "upload" => upload(app, a)?,
        "nodes" => nodes(&folder()?),
        "node_add" => node_add(app, c, a)?,
        "dispatch" => {
            let v = a.get("job").context("missing 'job' (job:<id>)")?;
            let id = super::render::job_id(v).with_context(|| format!("cannot read {v} as a job; use job:<id>"))?;
            let (p, dir) = (app.project(), folder()?);
            let j = pn_engine::job::job(&p, id).with_context(|| format!("no job:{id} in the queue"))?;
            let n = farm::send(&dir, &p, &j)?;
            let there = farm::nodes(&dir).iter().filter(|n| n.there).count();
            json!({"id": n, "folder": dir, "macs": there, "note": if there == 0 { "no Mac renders for this folder at the moment: it waits there" } else { "deliver(op=nodes) tells how far it is" }})
        }
        "recall" => {
            farm::cancel(&folder()?, a.need("id")?)?;
            nodes(&folder()?)
        }
        _ => {
            farm::again(&folder()?, a.need("id")?)?;
            nodes(&folder()?)
        }
    }
    .into())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What a platform will not take is said: the lines themselves are those of `marker op=chapters` (`pn_model::edit::chapter_lines`).
    #[test]
    fn chapters_that_platforms_do_not_take_are_said() {
        let t = |s: i64| Time::SECOND * s;
        let f = |v: &[(i64, &str)], len: i64| chapter_faults(&v.iter().map(|(s, n)| (t(*s), n.to_string())).collect::<Vec<_>>(), t(len));
        assert!(f(&[(0, "Intro"), (75, "冰川"), (3725, "End")], 4000).is_empty());
        let late = f(&[(20, "Late"), (40, "b"), (60, "c")], 80);
        assert!(late.len() == 1 && late[0].contains("begins at 0:20"), "{late:?}");
        let short = f(&[(0, "Start"), (1, "冰川"), (2, "\n")], 30);
        assert_eq!(short.len(), 2, "{short:?}");
        assert!(short[0].contains("'Start' at 0:00 is 1.0 s long") && short[1].contains("fewer than three"), "{short:?}");
    }
    #[test]
    fn times_of_windows() {
        let a = moment("2027-03-01T10:00:00+00:00").unwrap();
        assert_eq!((moment("2027-03-01T10:00:00Z").unwrap(), moment("2027-03-01T11:00:00+01:00").unwrap()), (a, a));
        // (of this Mac, wherever it is)
        let here = moment("2027-03-01 10:00").unwrap();
        assert!((here - a).abs() <= 14 * 3600 && here == moment("2027-03-01T10:00:00").unwrap());
        assert_eq!(moment("2027-03-01").unwrap(), here - 10 * 3600);
        assert!(moment("soon").is_err());
    }
}
