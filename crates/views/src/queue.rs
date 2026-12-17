//! Render queue (4.9, C-47): the draft as a card, the jobs, and the sections of the Inspector for a job. The queue is part of the project,
//! what happens to a job is the exporter's; everything goes through the `render` and `job` commands.
use crate::audio::db_text;
use crate::objects::*;
use crate::params::{Params, group_name};
use crate::session::Session;
use crate::tasks::Task;
use pn_base::{Id, Time};
use pn_engine::render_presets as own_presets;
use pn_engine::export::{Cause, ExportSettings, JobKey, JobStatus, Kind as Output, PRESETS, Stage};
use pn_engine::job::{self as jobs, Finding, Level as Grade};
use pn_engine::job_log::{Line, What};
use pn_model::{JobState, RenderJob, schemas};
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Id as WidgetId, *};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("queue.draft", "New job", "新任务"),
    ("queue.n_timelines", "{n} timelines", "{n} 条时间线"),
    ("queue.preset", "Preset", "预设"),
    ("queue.no_preset", "None", "无"),
    ("queue.changed", "changed", "已修改"),
    ("queue.empty", "No jobs yet", "还没有任务"),
    ("queue.empty_hint", "Set up the new job and add it to the queue", "设置新任务并加入队列"),
    ("queue.choose", "Choose folder", "选择文件夹"),
    ("queue.waiting", "Queued", "等待"),
    ("queue.held", "Disabled", "停用"),
    ("queue.renamed", "Renamed · {name} exists", "已改名 · {name} 已存在"),
    ("queue.select_job", "Select a job first", "先选中一个任务"),
    ("queue.rendering", "Rendering", "渲染中"),
    ("queue.paused", "Paused", "已暂停"),
    ("queue.measuring", "Measuring loudness", "测量响度"),
    ("queue.done", "Done", "完成"),
    ("queue.failed", "Failed", "失败"),
    ("queue.cancelled", "Cancelled", "已取消"),
    ("queue.left", "{t} left", "剩余 {t}"),
    ("queue.frame_of", "Frame {n} of {t}", "第 {n} / {t} 帧"),
    ("queue.kept", "{n} of {t} frames written", "已写入 {n} / {t} 帧"),
    ("queue.picture", "Frame being rendered", "正在渲染的画面"),
    ("queue.retry", "Try again", "重试"),
    ("queue.again", "Render again", "再次渲染"),
    ("queue.first", "Render first", "最先渲染"),
    ("queue.to_draft", "Use as new job", "用作新任务"),
    ("queue.size", "Estimated size", "预计大小"),
    ("queue.file", "File", "文件"),
    ("queue.checks", "Checks", "检查"),
    ("queue.all_good", "Nothing to look at", "没有需要注意的"),
    ("queue.deep", "Look at pictures and listen", "检查画面与声音"),
    ("queue.verify", "Verify the file", "校验成片"),
    ("queue.exists", "{f} exists already", "{f} 已存在"),
    ("queue.exist", "Each of these exists already: {f}", "以下文件已存在：{f}"),
    ("queue.exist_n", "{n} files exist already", "{n} 个文件已存在"),
    ("queue.exist_body", "Replacing them deletes these files on disk:", "替换会删除磁盘上的这些文件："),
    ("queue.exists_body", "Replacing it deletes the file on disk.", "替换会删除磁盘上的文件。"),
    ("queue.keep", "Keep both", "保留两者"),
    ("queue.replace", "Replace", "替换"),
    ("queue.progress", "{p} %  ·  {f} fps", "{p} %  ·  {f} 帧/秒"),
    ("queue.finished", "Render finished", "渲染完成"),
    ("queue.broken", "Render failed", "渲染失败"),
    ("queue.no_timeline", "Open a timeline to render it", "打开一条时间线再渲染"),
    ("queue.no_waiting", "Nothing waits to be rendered", "没有等待渲染的任务"),
    ("queue.none_running", "Nothing is being rendered", "没有正在渲染的任务"),
    ("queue.none_paused", "No render is paused", "没有暂停的渲染"),
    ("queue.none_done", "No finished jobs", "没有已完成的任务"),
    ("queue.running", "The job is being rendered; cancel it to change it", "任务正在渲染，取消后才能修改"),
    ("queue.not_prores", "ProRes has a fixed bit rate", "ProRes 的码率是固定的"),
    ("queue.by_rate", "The bit rate decides while it is not 0", "码率不为 0 时由码率决定"),
    ("queue.by_constant", "Has no effect with a constant rate: the rate is kept", "恒定码率下不起作用：以码率为准"),
    ("queue.two_passes", "Needs an average bit rate and no alpha", "需要平均码率，且没有透明通道"),
    ("queue.mark_unread", "The watermark {name} cannot be read: nothing was written without it", "无法读取水印 {name}，未写入缺少水印的文件"),
    ("queue.only_movie", "Only for movies", "仅用于影片"),
    ("queue.only_movie_file", "Only for movies in one file", "仅用于单个影片文件"),
    ("queue.no_credentials", "Turn Content credentials on", "请打开“内容凭证”"),
    ("queue.only_chapters", "Only for movies and M4A", "仅用于影片和 M4A"),
    ("queue.only_images", "Only for images", "仅用于图像"),
    ("queue.only_animation", "Only for animations", "仅用于动图"),
    ("queue.only_gif", "Only for GIF", "仅用于 GIF"),
    ("queue.only_individual", "Only for individual clips", "仅用于逐片段"),
    ("queue.only_hdr", "Only for HDR10", "仅用于 HDR10"),
    ("queue.only_hevc", "Only for movies of H.265", "仅用于 H.265 影片"),
    ("queue.no_dynamic_file", "Only when the metadata comes from a file", "仅当元数据来自文件时"),
    ("queue.no_mark", "There is no watermark", "没有水印"),
    ("queue.no_patch", "Nothing is patched", "没有开启局部替换"),
    ("queue.is_patch", "Patching takes its pictures from the timeline", "局部替换的画面来自时间线"),
    ("queue.no_embed", "There are no subtitle tracks in the file", "文件内没有字幕轨道"),
    ("queue.no_burn", "Subtitles are not burnt in", "没有烧录字幕"),
    ("queue.the_picture", "The picture", "画面"),
    ("queue.node_gone", "The node is gone", "节点已不存在"),
    ("queue.burn_shown", "All that show", "全部显示的字幕"),
    ("queue.no_picture", "Audio only has no picture", "仅音频没有画面"),
    ("queue.no_sound", "Images have no sound", "图像没有声音"),
    ("queue.only_sound", "Only for audio only", "仅用于仅音频"),
    ("queue.only_aac", "Only for AAC and Opus", "仅用于 AAC 和 Opus"),
    ("queue.loud_off", "Turn Loudness on to use it", "打开“响度”后才会使用"),
    ("queue.mov_only", "ProRes needs MOV", "ProRes 需要 MOV"),
    ("queue.mxf_only", "VC-3 and JPEG 2000 are written into MXF", "VC-3 与 JPEG 2000 写入 MXF"),
    ("queue.only_dcp", "Of a DCP (Package: DCP)", "仅用于 DCP（封装：DCP）"),
    ("queue.only_package", "Of a package (Package: DCP or IMF)", "仅用于封装包（封装：DCP 或 IMF）"),
    ("queue.imf_decides", "An IMF master decides it: track files of its own, 4:4:4 of 12 bits or ProRes", "由 IMF 母版决定：自有轨道文件，12 位 4:4:4 或 ProRes"),
    ("queue.dcp_decides", "A DCP decides it: X'Y'Z' JPEG 2000 of its picture, full range", "由 DCP 决定：按其画面的 X'Y'Z' JPEG 2000，全范围"),
    ("queue.only_mxf", "Of MXF files", "仅用于 MXF 文件"),
    ("queue.only_j2k", "Of JPEG 2000 and HTJ2K", "仅用于 JPEG 2000 与 HTJ2K"),
    ("queue.only_store", "Of a package for a store (Package: Film package or Media manifest)", "仅用于商店包（封装：影片包或媒体清单包）"),
    ("queue.master_decides", "It is as the master has it: nothing is rendered", "与母版一致：不渲染任何画面"),
    ("queue.in_package", "The subtitles are in the package as text", "字幕以文本形式写在封装包里"),
    ("queue.only_near", "For a rate 0.1 % beside the timeline's (23.976 and 24)", "仅用于与时间线相差 0.1% 的帧率（如 23.976 与 24）"),
    ("queue.not_vc3", "VC-3 has the bit rate of its class", "VC-3 的码率由其等级决定"),
    ("queue.group.user", "Yours", "我的预设"),
    ("queue.group.web", "Web", "网络"),
    ("queue.group.social", "Social", "社交"),
    ("queue.group.hdr", "HDR", "HDR"),
    ("queue.group.master", "Master", "母版"),
    ("queue.group.review", "Review", "审片"),
    ("queue.group.audio", "Audio", "音频"),
    ("queue.group.images", "Images", "图像"),
    ("queue.hdr_note", "{n} jobs", "{n} 个任务"),
    ("queue.reveal", "Show in Finder", "在访达中显示"),
    ("queue.unread", "Frame {n}: {names} cannot be read", "第 {n} 帧：无法读取 {names}"),
    ("queue.unheard", "The sound of {names} cannot be read", "无法读取 {names} 的声音"),
    ("queue.full", "{v} is full", "{v} 已满"),
    ("queue.missed", "Loudness is {v} LUFS instead of {t}: the peaks meet the limit", "响度为 {v} LUFS，未达到 {t}：峰值已触及限幅"),
    ("queue.done_damaged", "Done with damage", "完成，有损坏"),
    ("queue.anyway", "Deliver anyway", "仍然交付"),
    ("queue.anyway_body", "Pictures that cannot be decoded are replaced by their neighbours, damaged sound is silent; every place is listed.", "无法解码的画面用相邻画面代替，损坏的声音静音；每一处都会列出。"),
    ("queue.checking", "Checking the damage", "正在检查损坏范围"),
    ("queue.damage", "Damage", "损坏"),
    ("queue.damaged", "{n} damaged frames in {k} places, the first at {t}: {names}", "{n} 帧损坏，共 {k} 处，首处 {t}：{names}"),
    ("queue.damaged_some", "At least {n} damaged frames in {k} places, the first at {t}: {names}", "至少 {n} 帧损坏，共 {k} 处，首处 {t}：{names}"),
    ("queue.damaged_sound", "Damaged sound in {k} places, the first at {t}: {names}", "声音损坏 {k} 处，首处 {t}：{names}"),
    ("queue.concealed", "{n} frames concealed in {k} places, the first at {t}", "已用相邻画面代替 {n} 帧，共 {k} 处，首处 {t}"),
    ("queue.silenced", "Sound silent in {k} places, the first at {t}", "声音静音 {k} 处，首处 {t}"),
    ("queue.sound", "Sound", "声音"),
    ("queue.frames", "{n} frames", "{n} 帧"),
    ("queue.report", "Show the list of damage", "查看损坏清单"),
    ("queue.no_access", "No permission to write to {v}", "没有写入 {v} 的权限"),
    ("queue.log", "Log", "日志"),
    ("queue.no_log", "Nothing has happened to this job yet", "此任务还没有日志"),
    ("queue.log.queued", "Queued", "已加入"),
    ("queue.log.started", "Started", "开始"),
    ("queue.log.waits", "Waits", "等待"),
    ("queue.log.resumed", "Resumed", "继续"),
    ("queue.log.warning", "Warning", "警告"),
    ("queue.log.through", "goes on while somebody plays or records", "播放或录制时也继续"),
    ("queue.not_taken", "Not copied: {why}", "未直通：{why}"),
    ("queue.log.unbegun", "before it was started", "开始之前"),
    ("queue.relink", "Relink", "重新链接"),
    ("queue.tokens", "Words in braces: {t}", "大括号内可用：{t}"),
];
const DRAFT_H: f32 = 152.0;
const CARD_H: f32 = 76.0;

/// A start that waits for an answer.
struct Ask {
    ids: Vec<Id>,
    /// Every file that goes when it is said so, and the mark of what they are: these are replaced and no other one.
    files: Vec<PathBuf>,
    mark: String,
}
/// What the interface knows about jobs, refreshed once per frame.
#[derive(Default)]
pub struct State {
    /// The draft as it is used.
    pub draft: RenderJob,
    /// Of which state of the project, and of which timeline.
    of: (usize, Id),
    /// uuid of the project all of this is about.
    project: String,
    wired: bool,
    status: HashMap<Id, JobStatus>,
    last: HashMap<JobKey, JobState>,
    tasks: HashMap<JobKey, Task>,
    dock: Option<u32>,
    ask: Option<Ask>,
    /// Finished jobs whose bar has been seen.
    seen: HashSet<Id>,
    /// Logs as they were read last: of which project, at which line.
    logs: std::cell::RefCell<((String, usize), HashMap<Id, std::sync::Arc<Vec<Line>>>)>,
    /// File of the render whose end was told last: what its message shows, whatever is selected.
    pub told: Option<String>,
    /// Results of deep checks, by job and the revision they were made for.
    checks: std::sync::Arc<std::sync::Mutex<HashMap<Id, (usize, Vec<Finding>)>>>,
    quick: HashMap<Id, (usize, f64, Vec<Finding>)>,
    folder: Option<(Id, Ticket<Vec<PathBuf>>)>,
    /// Jobs that write what another one writes, and the jobs whose render was cancelled when that was found (they write nothing).
    clash: HashMap<Id, Id>,
    clash_of: Vec<Id>,
    /// States for tests and pictures, in place of the exporter's.
    #[doc(hidden)]
    pub inject: HashMap<Id, JobStatus>,
    /// The numbered name that the draft would get, and the name that is taken.
    free: (usize, Option<(String, String)>),
}
impl Session {
    /// A job of the queue; 0 = the draft.
    pub fn job(&self, id: Id) -> Option<&RenderJob> {
        if id == 0 { Some(&self.jobs.draft) } else { self.f.p.queue.iter().find(|j| j.id == id) }
    }
    pub fn job_status(&self, id: Id) -> Option<&JobStatus> {
        self.jobs.status.get(&id)
    }
    /// Jobs that the selection means; empty = none selected.
    pub fn selected_jobs(&self) -> Vec<Id> {
        self.ids(Kind::Job)
    }
}
fn stamp<T: std::any::Any + Send + Sync>(a: &std::sync::Arc<T>) -> usize {
    crate::number::number(a)
}
/// Once per frame, before the panels.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let ex = s.app.engine.exporter.clone();
    if !s.jobs.wired {
        s.jobs.wired = true;
        let w = ui.waker();
        ex.on_change(move || w.wake());
    }
    let of = (stamp(&s.f.p), s.seq().map_or(0, |q| q.id));
    if s.jobs.of != of {
        s.jobs.of = of;
        s.jobs.draft = pn_commands::tools::job_draft(&s.f.p, s.seq().map(|q| &**q));
        s.jobs.clash_of = vec![Id::MAX];
        let ids: HashSet<Id> = s.f.p.queue.iter().map(|j| j.id).collect();
        s.sel.retain(|o| !matches!(o, Obj::Job(i) if *i != 0 && !ids.contains(i)));
        s.jobs.seen.retain(|i| ids.contains(i));
    }
    let all: Vec<JobStatus> = ex.list();
    let p = s.f.p.clone();
    if s.jobs.project != p.uuid {
        // numbers mean other jobs in another project
        s.jobs.project = p.uuid.clone();
        s.jobs.status.clear();
        s.jobs.quick.clear();
        s.jobs.seen.clear();
        s.jobs.ask = None;
        s.jobs.checks.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    let live: HashMap<Id, JobStatus> = all.iter().filter(|j| j.project == p.uuid).map(|j| (j.id, j.clone())).collect();
    let mut status = HashMap::new();
    for j in &p.queue {
        if let Some(st) = s.jobs.inject.get(&j.id).cloned() {
            status.insert(j.id, st);
        } else if let Some(st) = live.get(&j.id).cloned().or_else(|| s.jobs.status.get(&j.id).filter(|x| !x.live()).cloned()).or_else(|| ex.status(j.id)) {
            status.insert(j.id, st);
        }
    }
    s.jobs.status = status;
    // (one whose render was cancelled or failed writes nothing until it is started again)
    let mut stopped: Vec<Id> = s.jobs.status.iter().filter(|x| x.1.stopped()).map(|x| *x.0).collect();
    stopped.sort_unstable();
    if s.jobs.clash_of != stopped {
        s.jobs.clash = jobs::clashes(&s.f.p, &|id| stopped.binary_search(&id).is_ok());
        s.jobs.clash_of = stopped;
    }
    // transitions: a task in the bottom bar while rendering, words at the end
    let mut running: Option<f32> = None;
    for st in &all {
        let key = st.key();
        let was = s.jobs.last.insert(key.clone(), st.state);
        match st.state {
            JobState::Running => {
                running = Some(running.map_or(st.progress, |x| x.max(st.progress)));
                let task = s.jobs.tasks.entry(key.clone()).or_insert_with(|| s.tasks.start(st.name.clone(), "render", ui.waker())).clone();
                task.progress(st.progress, &timing(st));
                if task.cancelled() {
                    ex.cancel_key(&key);
                }
            }
            end if was.is_some_and(|w| matches!(w, JobState::Running)) => {
                if let Some(task) = s.jobs.tasks.remove(&key) {
                    task.finish(if end == JobState::Failed { Err(st.error.clone()) } else { Ok(()) });
                }
                match end {
                    JobState::Done if !st.warnings.is_empty() || !st.damage.is_empty() => {
                        let (why, what) = (doubts(st), crate::photo_jobs::ended(st));
                        ui.plat.notify(tr("queue.finished").text, &format!("{what}: {why}"));
                        s.toast(ui, Toast::new(ToastKind::Warn, format!("{}: {what}: {why}", tr("queue.finished"))).action(tr("queue.reveal").text, "job.show"));
                        s.jobs.told = Some(st.path.clone());
                    }
                    JobState::Done => {
                        let what = crate::photo_jobs::ended(st);
                        ui.plat.notify(tr("queue.finished").text, &what);
                        s.toast(ui, Toast::new(ToastKind::Ok, format!("{}: {what}", tr("queue.finished"))).action(tr("queue.reveal").text, "job.show"));
                        s.jobs.told = Some(st.path.clone());
                    }
                    JobState::Failed => {
                        ui.plat.notify(tr("queue.broken").text, &format!("{}: {}", st.name, st.error));
                        let why = failure(&s.f.p, st);
                        s.toast(ui, Toast::new(ToastKind::Error, format!("{}: {}: {why}", tr("queue.broken"), st.name)));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let dock = running.map(|p| (p * 200.0) as u32);
    if dock != s.jobs.dock {
        s.jobs.dock = dock;
        ui.plat.dock_progress(running);
    }
    if let Some((id, t)) = &s.jobs.folder {
        if let Some(v) = t.poll() {
            let id = *id;
            s.jobs.folder = None;
            if let Some(d) = v.first() {
                set(s, ui, id, "location", json!(d.to_string_lossy()));
            }
        }
    }
    question(s, ui);
}
fn set(s: &mut Session, ui: &mut Ui, id: Id, k: &str, v: serde_json::Value) {
    s.run(ui, "param_set", json!({"target": format!("job:{id}"), "values": {k: v}}));
}
/// Render jobs; asks first when files exist.
pub fn start(s: &mut Session, ui: &mut Ui, ids: Vec<Id>) {
    let (files, mark) = pn_commands::tools::jobs_replace(&s.app, &ids);
    if files.is_empty() {
        return go(s, ui, ids, json!({"hash": mark}));
    }
    s.jobs.ask = Some(Ask { ids, files: files.into_iter().map(|f| f.0).collect(), mark });
    ui.repaint();
}
fn go(s: &mut Session, ui: &mut Ui, ids: Vec<Id>, extra: serde_json::Value) {
    let v: Vec<String> = ids.iter().map(|i| format!("job:{i}")).collect();
    let mut a = json!({"op": "start", "jobs": v});
    if let (Some(a), Some(e)) = (a.as_object_mut(), extra.as_object()) {
        a.extend(e.clone());
    }
    // (a file came or was changed since: asked again, about what is there now)
    if let Some(h) = extra["hash"].as_str() && pn_commands::tools::jobs_replace(&s.app, &ids).1 != h {
        return start(s, ui, ids);
    }
    if let Some(o) = s.run(ui, "render", a) {
        if let Some(r) = o.json["refused"].as_array().and_then(|v| v.first()) {
            s.toast(ui, Toast::new(ToastKind::Error, r["reason"].as_str().unwrap_or("").to_string()));
        }
    }
}
/// What a question about these files says: each of them by its name, and where it lies. (Pictures with numbers are one.)
fn named(files: &[PathBuf]) -> (String, String) {
    let name = |f: &PathBuf| pn_base::file_name(&f.to_string_lossy()).to_string();
    if let [f] = files {
        return (trf("queue.exists", &[("f", &name(f))]), tr("queue.exists_body").text.into());
    }
    let said: Vec<String> = pn_commands::rights::listed(files).into_iter().map(|(f, n)| if n > 1 { format!("{f} ({n})") } else { f }).collect();
    let names: Vec<String> = said.iter().map(|f| pn_base::file_name(f).to_string()).collect();
    let title = if names.len() <= 6 { trf("queue.exist", &[("f", &names.join(pick(", ", "、")))]) } else { trf("queue.exist_n", &[("n", &files.len().to_string())]) };
    (title, format!("{}\n{}", tr("queue.exist_body").text, said.join("\n")))
}
fn question(s: &mut Session, ui: &mut Ui) {
    let Some(a) = &s.jobs.ask else { return };
    let (title, body) = named(&a.files);
    let ans = Question::new("overwrite", &title, &body, Caption::keyed("keep", tr("queue.keep").text), Caption::keyed("replace", tr("queue.replace").text)).show(ui);
    if ans == Answer::None {
        return;
    }
    if let Some(a) = s.jobs.ask.take() {
        let how = if ans == Answer::Proceed { json!({"overwrite": true, "hash": a.mark}) } else { json!({"keep_both": true}) };
        go(s, ui, a.ids, how);
    }
}
/// Jobs that Render all starts: not held, not done, not under way, and of a timeline that is neither off nor in the Trash (GT-1).
pub fn to_render(s: &Session) -> Vec<Id> {
    let p = &s.f.p;
    p.queue
        .iter()
        .filter(|j| jobs::sequence(p, j).is_none_or(|q| !q.off && (q.bin == 0 || !p.trashed_bins().contains(&q.bin))))
        .filter(|j| !j.held && !s.job_status(j.id).is_some_and(|x| matches!(x.state, JobState::Done | JobState::Running | JobState::Queued)))
        .map(|j| j.id)
        .collect()
}
/// Adds the draft to the queue; its id.
pub fn add(s: &mut Session, ui: &mut Ui) -> Option<Id> {
    let label = format!("{} · {}", ui.cmds.label("job.add"), s.name(&Obj::Job(0)));
    let o = s.run(ui, "render", json!({"op": "add", "start": false, "label": label}))?;
    let id: Id = o.json["job"].as_str()?.strip_prefix("job:")?.parse().ok()?;
    Some(id)
}
/// The file of a finished job, while it is there.
fn written(s: &Session, id: Id) -> Option<String> {
    s.job_status(id).filter(|x| x.state == JobState::Done && std::path::Path::new(&x.path).is_file()).map(|x| x.path.clone())
}
/// What `qc op=verify` says of a file, as findings: the checks that failed, the faults that are not the timeline's, or that all is well.
fn verified(o: &serde_json::Value) -> Vec<Finding> {
    let said = |v: &serde_json::Value| v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string);
    let mut v: Vec<Finding> = vec![];
    for c in o["checks"].as_array().into_iter().flatten().filter(|c| c["ok"] == false) {
        let m = format!("{}: {}", said(&c["check"]), said(&c["text"]));
        v.push(Finding { names: vec![format!("verify.{}", said(&c["check"])), said(&c["found"]), said(&c["expected"])], ..Finding::new("verify", Grade::Error, m) })
    }
    for f in o["faults"].as_array().into_iter().flatten().filter(|f| f["meant"] != true) {
        let m = format!("{} at {}: {}", said(&f["rule"]), said(&f["at"]), said(&f["text"]));
        v.push(Finding { names: vec![format!("verify.{}", said(&f["rule"])), said(&f["at"]), String::new()], count: f["frames"].as_u64().unwrap_or(0) as usize, ..Finding::new("verify", Grade::Error, m) })
    }
    if v.is_empty() {
        let n = o["checks"].as_array().map_or(0, Vec::len);
        v.push(Finding { count: n, ..Finding::new("verified", Grade::Ok, format!("the file is as it should be: {n} checks")) })
    }
    v
}
/// Looks at pictures and listens to the mix in the background; of a finished job, the file that it wrote is decoded again.
pub fn check(s: &mut Session, ui: &mut Ui, id: Id) {
    let Some(j) = s.job(id).cloned() else { return };
    let (app, p, out, of) = (s.app.clone(), s.f.p.clone(), s.jobs.checks.clone(), stamp(&s.f.p));
    if written(s, id).is_some() {
        let name = format!("{} · {}", tr("queue.verify"), s.name(&Obj::Job(id)));
        let here = s.app.here();
        s.tasks.spawn(name, "check", ui.waker(), move |task| {
            let progress = |p: f64, note: &str| task.progress(p as f32, note);
            let cancelled = || task.cancelled();
            let c = pn_commands::Ctx { progress: &progress, cancelled: &cancelled, actor: "person" };
            let o = app.for_project(&here, || app.call(&c, "qc", json!({"op": "verify", "job": format!("job:{id}")})))?;
            out.lock().unwrap_or_else(|e| e.into_inner()).insert(id, (of, verified(&o.json)));
            Ok(())
        });
        return;
    }
    let name = format!("{} · {}", ui.cmds.label("job.check"), s.name(&Obj::Job(id)));
    s.tasks.spawn(name, "check", ui.waker(), move |task| {
        let v = jobs::deep_check(&app.engine, &p, &j, &|x, what| task.progress(x as f32, what), &|| task.cancelled())?;
        out.lock().unwrap_or_else(|e| e.into_inner()).insert(id, (of, v));
        Ok(())
    });
}
/// What is known about a job before it is rendered; the fast part is looked at again every two seconds at most.
pub fn findings(s: &mut Session, ui: &Ui, id: Id) -> Vec<Finding> {
    let Some(j) = s.job(id).cloned() else { return vec![] };
    let (of, now) = (stamp(&s.f.p), ui.time());
    let p = s.f.p.clone();
    let q = s.jobs.quick.entry(id).or_insert((0, f64::MIN, vec![]));
    if q.0 != of && now - q.1 > 0.5 || now - q.1 > 10.0 {
        *q = (of, now, jobs::quick_check(&p, &j, &|id| s.jobs.status.get(&id).is_some_and(|x| x.stopped())));
    }
    let mut v = q.2.clone();
    if let Some((at, d)) = s.jobs.checks.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
        if *at == of {
            v.extend(d.iter().cloned());
        }
    }
    v.sort_by_key(|f| std::cmp::Reverse(f.level));
    v
}
pub fn clock(secs: f64) -> String {
    let n = secs.max(0.0).round() as i64;
    if n >= 3600 { format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60) } else { format!("{:02}:{:02}", n / 60, n % 60) }
}
/// "62 %  ·  48.2 fps  ·  01:24 left"
fn timing(st: &JobStatus) -> String {
    let stage = match st.stage {
        Stage::Loudness => Some("queue.measuring"),
        Stage::Checking => Some("queue.checking"),
        _ => None,
    };
    if let Some(k) = stage {
        return format!("{} {:.0} %", tr(k), st.progress * 100.0);
    }
    let mut t = trf("queue.progress", &[("p", &format!("{:.0}", st.progress * 100.0)), ("f", &pn_ui::num!("{:.1}", st.fps))]);
    if st.eta > 0.5 && st.progress > 0.01 {
        t += &format!("  ·  {}", trf("queue.left", &[("t", &clock(st.eta))]));
    }
    t
}
pub fn preset_label(id: &str) -> &'static str {
    PRESETS.iter().find(|p| p.id == id).map_or(tr(if id.starts_with(own_presets::OWN) { "queue.group.user" } else { "queue.no_preset" }).text, |p| pick(p.en, p.zh))
}
/// Whether a job still is what its preset says.
pub fn differs(j: &RenderJob) -> bool {
    let Some(p) = jobs::preset_params(&j.preset) else { return true };
    let sc = schemas::job();
    sc.defs.iter().enumerate().filter(|(_, d)| jobs::is_preset_param(d.id)).any(|(i, d)| {
        j.params.get(sc, i, Time::ZERO) != p.get(sc, i, Time::ZERO) || j.params.text(d.id) != p.text(d.id)
    })
}
/// The preset as a parameter row: choosing sets everything it decides, `R` returns to it.
fn preset_row(ui: &mut Ui, s: &mut Session, id: Id, reason: Option<&str>) {
    let Some(j) = s.job(id) else { return };
    // (the new job of an album is one of photos, with their presets)
    let of_photos = j.photos.is_some();
    let changed = !of_photos && differs(j);
    let own = own_presets::shelf();
    let photos = if of_photos { pn_commands::tools::photo_out::presets() } else { vec![] };
    let names: Vec<String> = photos.iter().map(|p| p.names.map_or(p.name.clone(), |n| pick(n.0, n.1).to_string())).collect();
    let mut items: Vec<Choice> = vec![];
    let mut all: Vec<(&str, &str)> = vec![];
    if of_photos {
        for (p, n) in photos.iter().zip(&names) {
            items.push(Choice::new(&p.id, n));
            all.push((p.id.as_str(), n.as_str()));
        }
    } else {
        for p in PRESETS {
            items.push(Choice { sub: tr(group_key(p.group)).text, ..Choice::new(p.id, pick(p.en, p.zh)) });
            all.push((p.id, pick(p.en, p.zh)));
        }
        for p in &own.presets {
            items.push(Choice { sub: tr("queue.group.user").text, ..Choice::new(&p.id, &p.name) });
            all.push((p.id.as_str(), p.name.as_str()));
        }
    }
    let cur = all.iter().position(|p| p.0 == j.preset);
    if cur.is_none() {
        items.push(Choice::new("none", tr(if of_photos { "out.own" } else { "queue.no_preset" }).text));
    }
    let at = cur.unwrap_or(all.len()) as f32;
    let a = format!("job:{id}.preset");
    let d = ParamDesc { plain: true, ..ParamDesc::choice("preset", tr("queue.preset").text, &items).def(if changed { -1.0 } else { at }) };
    let v = ParamVal { addr: &a, reason, ..ParamVal::scalar(at) };
    for act in ui.param_row(&d, &v) {
        let k = match act {
            // what the pointer is over is not chosen yet
            ParamAct::Set { v, phase: EditPhase::End | EditPhase::Once, .. } => v[0] as usize,
            ParamAct::Reset => cur.unwrap_or(0),
            _ => continue,
        };
        if let Some(p) = all.get(k) {
            let mut a = json!({"op": "set", "job": format!("job:{id}"), "preset": p.0, "label": format!("{} · {}", tr("queue.preset"), p.1)});
            if id == 0 && (of_photos || s.f.p.draft.photos.is_some()) {
                a["photos"] = json!(of_photos)
            }
            s.run(ui, "render", a);
        }
    }
}
pub fn group_key(g: &str) -> &'static str {
    match g {
        "web" => "queue.group.web",
        "social" => "queue.group.social",
        "hdr" => "queue.group.hdr",
        "master" => "queue.group.master",
        "review" => "queue.group.review",
        "audio" => "queue.group.audio",
        _ => "queue.group.images",
    }
}
/// Parameters of a job with what they mean for it: output spaces as a list, the timeline's size instead of 0, reasons.
struct Source<'a> {
    p: &'a mut Params,
    whole: Option<&'a str>,
    set: ExportSettings,
    ids: Vec<&'static str>,
    /// Rows as they are shown: every group once, whatever came to its parameters later.
    order: Vec<usize>,
    place: String,
    pattern: String,
    /// Output space of the project.
    output: String,
    /// The rate is 0.1 % beside that of the timeline.
    near: bool,
    /// Another kind of sound file, or sound alone (true) instead of a movie, and the codec that the file holds.
    both: Option<(pn_media::SoundFormat, pn_media::AudioCodec, bool)>,
}
impl<'a> Source<'a> {
    fn at(&self, row: usize) -> usize {
        self.order.get(row).copied().unwrap_or(row)
    }
    fn hdr10(&self) -> bool {
        let id = if self.set.color_space.is_empty() { &self.output } else { &self.set.color_space };
        pn_color::space(id).tf == pn_color::Transfer::Pq
    }
    fn why(&self, id: &str) -> Option<&'static str> {
        let k = self.set.kind;
        let images = matches!(k, Output::ImageSequence | Output::Still);
        let key = match id {
            // (pictures that have a place for one)
            "timecode_track" if images && matches!(self.set.image_format, pn_media::ImageFormat::Exr | pn_media::ImageFormat::Dpx10 | pn_media::ImageFormat::Dpx12 | pn_media::ImageFormat::Dpx16) => return None,
            "codec" | "rate_control" | "profile" | "level" | "pixel_aspect" | "best_quality" | "parallel" | "two_passes" | "container" | "bitrate_mbps" | "all_intra" | "gop_secs" | "b_frames" | "faststart" | "timecode_track" | "quality" | "embed_subtitles" | "embed_as" if k != Output::Movie => "queue.only_movie",
            "patch" | "patch_at" | "passthrough" if k != Output::Movie => "queue.only_movie",
            "rate_change" if !self.near || k != Output::Movie => "queue.only_near",
            "patch_at" if !self.set.patch => "queue.no_patch",
            "passthrough" if self.set.patch => "queue.is_patch",
            "embed_as" if !self.set.embed_subtitles => "queue.no_embed",
            // (an interoperable master has track files of its own; the codec is the job's)
            "container" | "mxf_pattern" | "faststart" | "alpha" | "embed_as" | "full_range" | "excursions" | "pixel_aspect" | "parallel" | "passthrough" if k == Output::Movie && self.set.dcp.imf() => "queue.imf_decides",
            "container" if self.set.codec.is_prores() => "queue.mov_only",
            "container" if self.set.codec.is_mxf() => "queue.mxf_only",
            "mxf_pattern" if k != Output::Movie || !self.set.codec.is_mxf() => "queue.only_mxf",
            // (of a master and a DCP it is 12)
            "j2k_bits" if k == Output::Movie && self.set.dcp.imf() => "queue.imf_decides",
            "j2k_bits" if k == Output::Movie && self.set.dcp.on() => "queue.dcp_decides",
            "j2k_bits" if !(k == Output::Movie && self.set.codec.is_j2k() || images && self.set.image_format.is_j2k()) => "queue.only_j2k",
            "package" if k != Output::Movie => "queue.only_movie",
            "master_package" | "store_provider" | "store_title" | "store_textless" if k != Output::Movie || !self.set.dcp.store() => "queue.only_store",
            // (made of a master: what the timeline would be rendered with is not asked)
            x if k == Output::Movie && self.set.dcp.store() && !["kind", "package", "master_package", "store_provider", "store_title", "store_textless", "file_name", "location", "collision"].contains(&x) => "queue.master_decides",
            "content_kind" | "base_package" if k != Output::Movie || !self.set.dcp.on() && !self.set.dcp.imf() => "queue.only_package",
            "dcp_standard" | "dcp_format" | "reel_minutes" | "subtitle_font" if k != Output::Movie || !self.set.dcp.on() => "queue.only_dcp",
            // (a DCP is X'Y'Z' in JPEG 2000 of the cinema profile, of its container, of full range: ST 429-2)
            "container" | "codec" | "bitrate_mbps" | "quality" | "all_intra" | "gop_secs" | "b_frames" | "rate_control" | "best_quality" | "two_passes" | "profile" | "level" | "parallel" | "faststart" | "mxf_pattern" | "size" | "fit" | "color_space" | "full_range" | "excursions" | "alpha" | "pixel_aspect" | "tag_primaries" | "tag_transfer" | "tag_matrix" | "embed_as" if k == Output::Movie && self.set.dcp.on() => "queue.dcp_decides",
            "bitrate_mbps" | "quality" | "all_intra" | "gop_secs" | "b_frames" | "rate_control" | "best_quality" | "two_passes" | "profile" | "level" if self.set.codec.is_prores() => "queue.not_prores",
            "bitrate_mbps" | "quality" | "all_intra" | "gop_secs" | "b_frames" | "rate_control" | "best_quality" | "two_passes" | "profile" | "level" | "parallel" if self.set.codec.is_vc3() => "queue.not_vc3",
            "two_passes" if !(pn_engine::export::ExportSettings { two_passes: true, ..self.set.clone() }).passes_twice() => "queue.two_passes",
            "quality" if self.set.bitrate_mbps > 0.0 => "queue.by_rate",
            "best_quality" if self.set.rate_first() => "queue.by_constant",
            "image_format" if !images => "queue.only_images",
            "exr_compression" | "exr_float" if !images || self.set.image_format != pn_media::ImageFormat::Exr => "queue.only_images",
            "size" | "fit" | "rate" | "color_space" | "full_range" | "excursions" | "peak_nits" | "tag_primaries" | "tag_transfer" | "tag_matrix" | "bypass_grades" | "burn_subtitles" | "burn_timecode" | "sidecar" | "alpha" | "watermark" | "matte_of" if k == Output::AudioOnly => "queue.no_picture",
            x if (x.starts_with("burn_") || x.starts_with("watermark")) && k == Output::AudioOnly => "queue.no_picture",
            "burn_subtitles" if self.set.carries_subtitles() => "queue.in_package",
            "burn_track" if !self.set.burn_subtitles => "queue.no_burn",
            "watermark_position" | "watermark_size" | "watermark_opacity" if self.set.watermark.trim().is_empty() => "queue.no_mark",
            "animation" | "loops" if k != Output::Animation => "queue.only_animation",
            "colors" | "dither" if k != Output::Animation || self.set.animation != pn_engine::export::AnimationFormat::Gif => "queue.only_gif",
            "handles" | "source_size" if self.set.mode != pn_engine::export::Mode::Individual => "queue.only_individual",
            "max_cll" | "max_fall" | "master_max" | "master_min" | "master_display" if k != Output::Movie || !self.hdr10() => "queue.only_hdr",
            "dynamic_hdr" | "dynamic_hdr_file" if k != Output::Movie || !matches!(self.set.codec, pn_media::VideoCodec::Hevc | pn_media::VideoCodec::Hevc10 | pn_media::VideoCodec::Hevc42210) => "queue.only_hevc",
            "dynamic_hdr_file" if self.set.dynamic_hdr != pn_engine::dynamic_hdr::Carry::File => "queue.no_dynamic_file",
            "audio_file" | "audio_of" if k != Output::AudioOnly => "queue.only_sound",
            "credentials" | "credentials_name" if k != Output::Movie || self.set.dcp.package != Default::default() => "queue.only_movie_file",
            "credentials_name" if !self.set.credentials => "queue.no_credentials",
            "encrypt" if k != Output::Movie || !self.set.dcp.on() => "queue.only_dcp",
            "cover" if k != Output::Movie && k != Output::AudioOnly => "queue.only_movie",
            "chapters" if k != Output::Movie && !(k == Output::AudioOnly && self.set.audio_file == pn_media::SoundFormat::M4a) => "queue.only_chapters",
            "audio" | "audio_tracks" | "audio_languages" | "audio_channels" | "sample_rate" | "loudness_on" | "loudness_lufs" | "true_peak" | "audio_bitrate_kbps" if images || k == Output::Animation => "queue.no_sound",
            "audio_bitrate_kbps" if !matches!(self.set.audio, pn_media::AudioCodec::Aac | pn_media::AudioCodec::Opus) && !(k == Output::AudioOnly && self.set.audio_file == pn_media::SoundFormat::Mp3) => "queue.only_aac",
            "loudness_lufs" | "true_peak" if self.set.loudness_lufs.is_none() => "queue.loud_off",
            _ => return None,
        };
        Some(tr(key).text)
    }
}
impl ParamSource for Source<'_> {
    fn count(&self) -> usize {
        self.order.len()
    }
    fn desc(&self, i: usize) -> ParamDesc<'_> {
        let i = self.at(i);
        let mut d = self.p.desc(i);
        d.animatable = false;
        d.plain = true;
        match self.ids[i] {
            "size" => {
                d.decimals = Some(0);
                d.comp_names = &["W", "H"];
            }
            "rate_control" => d.help = tr("queue.constant").text,
            "location" => d.help = &self.place,
            "file_name" => d.help = &self.pattern,
            _ => {}
        }
        d
    }
    fn value(&self, i: usize) -> ParamVal<'_> {
        let i = self.at(i);
        let mut v = self.p.value(i);
        if v.reason.is_none() {
            v.reason = self.whole.or_else(|| self.why(self.ids[i]));
        }
        v
    }
    fn act(&mut self, i: usize, act: ParamAct) {
        let i = self.at(i);
        if let (true, ParamAct::Set { v, phase: EditPhase::End | EditPhase::Once, .. }) = (self.ids[i] == "audio_file", &act) {
            // a file that does not hold the codec is chosen together with one that it holds
            if let Some(f) = pn_media::SoundFormat::ALL.get(v[0] as usize).filter(|f| !f.takes(self.set.audio)) {
                self.both = Some((*f, f.usual(), false));
                return;
            }
        }
        if let (true, ParamAct::Set { v, phase: EditPhase::End | EditPhase::Once, .. }) = (self.ids[i] == "kind", &act) {
            let alone = schemas::job().def("kind").and_then(|d| d.choices.get(v[0] as usize)).is_some_and(|c| *c == "audio_only");
            let f = self.set.audio_file;
            if alone && self.set.kind != Output::AudioOnly && !f.takes(self.set.audio) {
                self.both = Some((f, f.usual(), true));
                return;
            }
        }
        self.p.act(i, act)
    }
    fn group_name(&self, g: &str) -> String {
        group_name(g).into()
    }
    fn group_addr(&self, g: &str) -> String {
        self.p.group_addr(g)
    }
}
/// Where a job cannot be changed, and why.
fn locked(s: &Session, id: Id) -> Option<&'static str> {
    s.job_status(id).is_some_and(|st| st.state == JobState::Running).then(|| tr("queue.running").text)
}
fn source<'a>(s: &Session, id: Id, p: &'a mut Params, ids: Vec<&'static str>) -> Option<Source<'a>> {
    let j = s.job(id)?;
    let set = ExportSettings::from_params(&j.params).unwrap_or_default();
    let place = tidy(&jobs::location(j));
    let sc = schemas::job();
    let group = |i: usize| sc.def(ids[i]).map_or("", |d| d.group);
    let first = |g: &str| (0..ids.len()).find(|i| group(*i) == g).unwrap_or(0);
    // (whose sound, and the kind of file, come before what is in it; which subtitles behind whether there are any)
    let rank = |i: usize| ["audio_of", "audio_file", "burn_subtitles", "burn_track", "embed_subtitles", "embed_as", "sidecar"].iter().position(|x| *x == ids[i]).map_or(9, |k| k);
    let mut order: Vec<usize> = (0..ids.len()).collect();
    order.sort_by_key(|i| (first(group(*i)), rank(*i)));
    // (what becomes of the frames stands under the rate)
    let row = |o: &[usize], id: &str| o.iter().position(|i| ids[*i] == id);
    if let (Some(a), Some(b)) = (row(&order, "rate_change"), row(&order, "rate")) {
        let x = order.remove(a);
        order.insert(b + (b < a) as usize, x);
    }
    // (rows of a package are there when it is one)
    let of_package = |id: &str| match id {
        "dcp_standard" | "dcp_format" | "reel_minutes" | "subtitle_font" | "encrypt" => Some(set.dcp.on()),
        "content_kind" | "base_package" => Some(set.dcp.on() || set.dcp.imf()),
        "master_package" | "store_provider" | "store_title" | "store_textless" => Some(set.dcp.store()),
        _ => None,
    };
    order.retain(|i| of_package(ids[*i]).is_none_or(|yes| yes && set.kind == Output::Movie));
    order.retain(|i| ids[*i] != "hooks" || !pn_commands::doors::held(pn_commands::doors::Door::Hooks));
    let near = jobs::sequence(&s.f.p, &j).zip(set.rate).is_some_and(|(q, r)| jobs::faster(q.rate, r).is_some());
    Some(Source {
        p,
        whole: locked(s, id),
        set,
        order,
        ids,
        place,
        output: s.f.p.color_shown().output.clone(),
        pattern: "{timeline}".into(),
        near,
        both: None,
    })
}
/// "~/Movies/Pounce"
fn tidy(p: &std::path::Path) -> String {
    pn_base::with_tilde(&p.to_string_lossy())
}
/// Sections of the Inspector for a job: preset, file, video, colour, audio, burn in, advanced, what it will weigh, what to look at.
pub fn sections(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(j) = s.job(id) else { return };
    if j.photos.is_some() {
        if id == 0 {
            preset_row(ui, s, 0, None);
        }
        crate::photo_jobs::sections(ui, s, id);
        return log_section(ui, s, id);
    }
    ui.push_scope("job");
    ui.gap(0.0);
    // what is wrong comes first; what turns up while the job is shown is said in the header and listed where it moves nothing
    let hurt = s.job_status(id).is_some_and(|x| !x.damage.is_empty());
    let shown = ui.state::<(Id, bool)>(damage_id());
    if shown.0 != id {
        *shown = (id, hurt);
    }
    let first = shown.1;
    if first {
        damage(ui, s, id);
    }
    ui.space(4.0);
    preset_row(ui, s, id, locked(s, id));
    if let Some(mut p) = Params::of(s, &[Obj::Job(id)], false, |_| true) {
        let ids: Vec<&'static str> = schemas::job().defs.iter().map(|d| d.id).collect();
        let mut both = None;
        if let Some(mut src) = source(s, id, &mut p, ids) {
            PropertyGrid::new("params").show(ui, &mut src);
            both = src.both;
        }
        p.apply(ui, s);
        if let Some((f, c, alone)) = both {
            let name = schemas::job().def(if alone { "kind" } else { "audio_file" }).map_or("", crate::params::param_name);
            let mut v = json!({"audio_file": f, "audio": c});
            if alone {
                v["kind"] = json!("audio_only");
            }
            s.run(ui, "param_set", json!({"target": format!("job:{id}"), "values": v, "label": format!("{name} · {}", f.name())}));
        }
    }
    summary(ui, s, id);
    checks(ui, s, id);
    if !first {
        damage(ui, s, id);
    }
    log_section(ui, s, id);
    ui.pop_scope();
}
/// What happened to a job, as far as it is known here.
pub fn log(s: &Session, id: Id) -> std::sync::Arc<Vec<Line>> {
    let ex = &s.app.engine.exporter;
    // looked at every frame; read again when a line came, in another project or for another job
    let of = (s.f.p.uuid.clone(), ex.log_stamp());
    let mut g = s.jobs.logs.borrow_mut();
    if g.0 != of {
        *g = (of, HashMap::new());
    }
    g.1.entry(id).or_insert_with(|| std::sync::Arc::new(ex.log_of(id))).clone()
}
fn log_word(w: What) -> &'static str {
    tr(match w {
        What::Queued => "queue.log.queued",
        What::Started => "queue.log.started",
        What::Loudness => "queue.measuring",
        What::Rendering => "queue.rendering",
        What::Checking => "queue.checking",
        What::Waits => "queue.log.waits",
        What::Paused => "queue.paused",
        What::Resumed => "queue.log.resumed",
        What::Warning => "queue.log.warning",
        What::Done => "queue.done",
        What::Failed => "queue.failed",
        What::Cancelled => "queue.cancelled",
    })
    .text
}
/// What a line of the log says, in the words of the window where it has them.
pub fn log_said(l: &Line) -> String {
    match l.text.as_str() {
        pn_engine::export::THROUGH => tr("queue.log.through").text.into(),
        pn_engine::export::UNBEGUN => tr("queue.log.unbegun").text.into(),
        t if matches!(l.what, What::Warning) => warning_said(t),
        t if matches!(l.what, What::Failed) => crate::said::told(t),
        pn_engine::export::ASLEEP => crate::said::line(pn_engine::export::ASLEEP, "The Mac goes to sleep", "Mac 即将睡眠"),
        t => crate::said::find(SLEPT, t, woke).or_else(|| crate::said::find(LOG, t, str::to_string)).unwrap_or_else(|| t.into()),
    }
}
/// How long a job stood still for the Mac's sleep, and what showed that the Mac was awake (`pn_engine::export::Exporter::wake`).
const SLEPT: &[crate::said::Line] = &[(
    "stood still {} for the Mac's sleep; goes on because {}",
    "Stood still {0} for the Mac's sleep; goes on because {1}",
    "因 Mac 睡眠停了 {0}；继续，因为{1}",
)];
/// What showed that the Mac is awake (`pn_engine::asleep`, and who called `Engine::alive`, `sign_of_life`, `resumed`), in the window's words.
const WOKE: &[crate::said::Line] = &[
    ("the system says so", "the system says so", "系统说它已醒来"),
    ("it did not go to sleep", "it did not go to sleep", "它没有睡眠"),
    ("it slept, and a display is lit", "it slept, and a display is lit", "它睡眠过，且有显示器亮着"),
    ("it has run for five minutes since it slept", "it has run for five minutes since it slept", "它睡眠后已运行五分钟"),
    ("a program asked", "a program asked", "有程序发来请求"),
    ("the window was used", "the window was used", "有人使用了窗口"),
    ("a render was resumed", "a render was resumed", "有渲染被继续"),
    ("a render was cancelled", "a render was cancelled", "有渲染被取消"),
    ("background work was resumed or cancelled", "background work was resumed or cancelled", "后台工作被继续或取消"),
];
fn woke(x: &str) -> String {
    WOKE.iter().find(|w| w.0 == x).map_or_else(|| x.to_string(), |w| crate::said::line(w.0, w.1, w.2))
}
/// Lines of the log of a job that the engine writes (`pn_engine::export`: what was done, how far it came, what it waits for), in the window's words.
const LOG: &[crate::said::Line] = &[
    ("{} · {} frames in {} s ({} fps) · {}", "{0} · {1} frames in {2} s ({3} fps) · {4}", "{0} · {1} 帧，用时 {2} 秒（{3} fps）· {4}"),
    ("{} · {} of {} in {} s · {}", "{0} · {1} of {2} in {3} s · {4}", "{0} · {1}/{2}，用时 {3} 秒 · {4}"),
    ("after {} of {} frames", "After {0} of {1} frames", "完成 {0}/{1} 帧后"),
    ("after {} of {}", "After {0} of {1}", "完成 {0}/{1} 后"),
    ("frame {}: waits for a decoder for {}", "Frame {0}: waits for a decoder for {1}", "第 {0} 帧：正在等待 {1} 的解码器"),
];
/// A warning of a render in the window's words: why pictures were not copied (`not_taken`), or what the refusals say of it; else as it is.
pub fn warning_said(w: &str) -> String {
    // (what the check said of covered clips before, as `pn_engine::uncovered` words it)
    const SAID: [&str; 6] = ["frames of what is shown now", "covers hide nothing", "covered by a version", "rendered without grades", "nobody has looked at what lies", "its file has "];
    if let Some((who, rest)) = SAID.iter().find_map(|k| w.split_once(k)).filter(|x| x.0.starts_with("clip:")) {
        let (who, n) = who.rsplit_once(": ").unwrap_or((who, ""));
        let names = who.split('\'').skip(1).step_by(2).take(3).collect::<Vec<_>>().join(pick(", ", "、"));
        let n = Some(n.trim()).filter(|n| !n.is_empty()).or_else(|| rest.split(" frames").next().and_then(|x| x.rsplit(' ').next())).filter(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or("");
        return trf(of_covers(w), &[("n", n), ("names", &names)]);
    }
    if w.starts_with("not taken over: ") {
        return crate::not_taken::said(w);
    }
    crate::said::told(w)
}
/// The log of a job as text: its name, then a line per line.
pub fn log_text(s: &Session, id: Id) -> String {
    let v = log(s, id);
    if v.is_empty() {
        return String::new();
    }
    let one = |l: &Line| format!("{}  {}{}{}", pn_base::sys::local_time(l.at), log_word(l.what), if l.text.is_empty() { "" } else { "  " }, log_said(l));
    format!("{}\n{}\n", s.name(&Obj::Job(id)), v.iter().map(one).collect::<Vec<_>>().join("\n"))
}
/// Newest first: that is what is asked for.
fn log_section(ui: &mut Ui, s: &mut Session, id: Id) {
    let v = log(s, id);
    if v.is_empty() || !Section::new(Caption::keyed("log", tr("queue.log").text)).closed(true).show(ui).open {
        return;
    }
    let t = ui.theme;
    for (i, l) in v.iter().enumerate().rev() {
        let r = ui.alloc_fill(20.0).inset2(10.0, 0.0);
        if !ui.draw.visible(r) {
            continue;
        }
        let (icon, c) = match l.what {
            What::Failed => ("error", t.err),
            What::Warning | What::Waits => ("warning", t.warn),
            What::Done => ("check", t.ok),
            _ => ("info", t.text_3),
        };
        let (word, said) = (log_word(l.what), log_said(l));
        let when = pn_ui::i18n::local_time(l.at);
        let id = ui.make_id(("log", i));
        let o = ui.interact(r, id, Sense::HOVER);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        ui.draw.icon(rect(r.x, r.y, 14.0, r.h), icon, 12.0, c);
        let mut b = rect(r.x + 20.0, r.y, r.w - 20.0, r.h);
        // the day is in the tip
        let clock = when.split(' ').next_back().unwrap_or(&when).to_string();
        let w = ui.draw.text.width(&clock, N11) + 8.0;
        ui.draw.text_in(b.cut_l(w), &clock, N11, t.text_3, Align::Left);
        let w = ui.draw.text.width(word, T11) + 8.0;
        ui.draw.text_in(b.cut_l(w), word, T11, t.text_1, Align::Left);
        ui.draw.text_elided(b, &said, T11, t.text_2, Align::Left, Elide::Middle);
        ui.node(id, format!("log.{i}"), r, Role::Row, word, |n| {
            n.value(said.clone());
        });
        o.tip(ui, &format!("{when}  {word}\n{said}"));
    }
    ui.space(6.0);
}
fn damage_id() -> WidgetId {
    WidgetId::new("job.damage")
}
/// Another target is shown in the Inspector: the next job is seen for the first time.
pub fn forget(ui: &mut Ui) {
    ui.remove_state::<(Id, bool)>(damage_id());
}
/// Every damaged place of a job: where it is in the timeline, in what, why; a click goes there.
fn damage(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(st) = s.job_status(id).filter(|x| !x.damage.is_empty()).cloned() else { return };
    let t = ui.theme;
    if !Section::new(Caption::keyed("damage", tr("queue.damage").text)).show(ui).open {
        return;
    }
    let rate = s.job(id).and_then(|j| jobs::sequence(&s.f.p, j)).map(|q| q.rate);
    for (i, d) in st.damage.iter().enumerate() {
        let r = ui.alloc_fill(22.0).inset2(10.0, 0.0);
        if !ui.draw.visible(r) {
            continue;
        }
        let id = ui.make_id(("place", i));
        let o = ui.press_row("damage", r, id);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        ui.draw.icon(rect(r.x, r.y, 14.0, r.h), if d.sound { "waveform" } else { "warning" }, 12.0, t.warn);
        let n = if d.sound { tr("queue.sound").to_string() } else { trf("queue.frames", &[("n", &(d.to - d.from).to_string())]) };
        let when = format!("{} – {}", d.tc, d.tc_end);
        let mut b = rect(r.x + 20.0, r.y, r.w - 20.0, r.h);
        let w = ui.draw.text.width(&when, N11) + 10.0;
        ui.draw.text_in(b.cut_l(w), &when, N11, t.text_1, Align::Left);
        let nw = ui.draw.text.width(&n, N11) + 8.0;
        ui.draw.text_in(b.cut_r(nw), &n, N11, t.text_2, Align::Right);
        ui.draw.text_elided(b, &d.name, T11, t.text_2, Align::Left, Elide::Middle);
        ui.node(id, format!("damage.{i}"), r, Role::Row, &d.name, |x| {
            x.value(format!("{when} {n}"));
        });
        if let Some(rate) = rate.filter(|_| o.clicked) {
            s.push_back();
            s.place_playhead(rate.from_frame(d.from), false);
        }
    }
    ui.space(6.0);
}
fn summary(ui: &mut Ui, s: &Session, id: Id) {
    let t = ui.theme;
    let Some(j) = s.job(id) else { return };
    let Some(q) = jobs::sequence(&s.f.p, j) else { return };
    let o = Section::new(Caption::keyed("result", tr("queue.file").text)).show(ui);
    if !o.open {
        return;
    }
    let set = ExportSettings::from_params(&j.params).unwrap_or_default();
    let path = jobs::output_path(j, &s.f.p, q);
    let size = estimate(s, j);
    let frames = jobs::range(j, q).map(|(a, b)| q.rate.timecode(b - a, q.drop_frame)).unwrap_or_default();
    for (k, v) in [(tr("queue.size").text, format!("{size}  ·  {frames}")), (tr("queue.file").text, pn_base::file_name(&path.to_string_lossy()).to_string()), ("", set.summary(q, &s.f.p.color_of(q).output)), ("", trf("queue.tokens", &[("t", &jobs::TOKENS.join(", "))]))] {
        let r = ui.alloc_fill(20.0).inset2(10.0, 0.0);
        let lw = if k.is_empty() { 0.0 } else { (0.38 * r.w).clamp(88.0, 128.0) };
        ui.draw.text_elided(rect(r.x + if k.is_empty() { 0.0 } else { 4.0 }, r.y, lw, r.h), k, T11, t.text_2, Align::Left, Elide::End);
        ui.draw.text_elided(rect(r.x + lw + 6.0, r.y, r.w - lw - 6.0, r.h), &v, N11, if k.is_empty() { t.text_3 } else { t.text_1 }, Align::Left, Elide::Middle);
    }
    ui.space(6.0);
}
pub fn estimate(s: &Session, j: &RenderJob) -> String {
    let Some(q) = jobs::sequence(&s.f.p, j) else { return "–".into() };
    let Ok((a, b)) = jobs::range(j, q) else { return "–".into() };
    let set = ExportSettings::from_params(&j.params).unwrap_or_default();
    about(set.estimate(q, (q.rate.from_frame(b) - q.rate.from_frame(a)).secs()))
}
/// A size that is expected, not one of a file that is there (C-47).
fn about(bytes: u64) -> String {
    format!("≈ {}", size(bytes))
}
fn checks(ui: &mut Ui, s: &mut Session, id: Id) {
    let t = ui.theme;
    let o = Section::new(Caption::keyed("checks", tr("queue.checks").text)).show(ui);
    if !o.open {
        return;
    }
    // above what it finds: the list grows while the button stays
    let r = ui.alloc_fill(30.0).inset2(10.0, 4.0);
    Button::cmd("job.check").at(rect(r.x, r.y, 110.0f32.min(r.w), 22.0)).show(ui);
    let list = findings(s, ui, id);
    if list.is_empty() {
        let r = ui.alloc_fill(22.0).inset2(10.0, 0.0);
        ui.draw.icon(rect(r.x, r.y, 14.0, r.h), "check", 12.0, t.ok);
        ui.draw.text_in(rect(r.x + 20.0, r.y, r.w - 20.0, r.h), tr("queue.all_good").text, T11, t.text_2, Align::Left);
    }
    for (i, f) in list.iter().enumerate() {
        let (icon, c) = match f.level {
            Grade::Error => ("error", t.err),
            Grade::Warning => ("warning", t.warn),
            Grade::Info => ("info", t.info),
            Grade::Ok => ("check", t.ok),
        };
        let w = ui.avail().w - 46.0;
        let text = finding_text(f);
        let lines = ((ui.draw.text.width(&text, T11) / w.max(40.0)).ceil() as usize).clamp(1, 4);
        let r = ui.alloc_fill(6.0 + 16.0 * lines as f32).inset2(10.0, 0.0);
        let id = ui.make_id(("finding", i));
        let o = ui.press_row("findings", r, id);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        ui.draw.icon(rect(r.x, r.y + 3.0, 14.0, 16.0), icon, 12.0, c);
        ui.draw.text_wrapped(rect(r.x + 20.0, r.y + 3.0, w, 16.0 * lines as f32), &text, T11, t.text_1, Align::Left, lines);
        ui.node(id, format!("finding.{}", f.kind), r, Role::Row, &text, |n| {
            n.value(format!("{:?}", f.level).to_lowercase());
        });
        // a place in time: go and look
        if let Some(at) = f.at.first().copied().filter(|_| o.clicked) {
            s.push_back();
            s.place_playhead(Time::from_secs(at), false);
        }
    }
    ui.space(6.0);
}
/// Media that a failed job needs: select it and relink.
struct Relink(Id);
/// Why a job failed, in the language of the interface where the cause is known.
fn failure(p: &pn_model::Project, x: &JobStatus) -> String {
    if x.can_conceal && !x.damage.is_empty() {
        return damage_text(x, if x.damage_partial { "queue.damaged_some" } else { "queue.damaged" }, "queue.damaged_sound");
    }
    let dir = std::path::Path::new(&x.path).parent().map(tidy).unwrap_or_default();
    match &x.cause {
        Cause::Media { media, frame } => {
            let names: Vec<&str> = media.iter().take(3).map(|i| p.media.get(i).map_or("?", |m| m.name.as_str())).collect();
            let names = names.join(pick(", ", "、"));
            if *frame < 0 { trf("queue.unheard", &[("names", &names)]) } else { trf("queue.unread", &[("n", &frame.to_string()), ("names", &names)]) }
        }
        Cause::DiskFull => trf("queue.full", &[("v", &dir)]),
        Cause::NoAccess => trf("queue.no_access", &[("v", &dir)]),
        Cause::Other => plain(&x.error),
    }
}
/// A reason that the window has words for, in them.
fn plain(e: &str) -> String {
    if let Some((codec, _)) = e.split_once("does not take two passes of ").and_then(|x| x.1.split_once(" with these settings")) {
        return trf("check.two_passes", &[("names", codec)]);
    }
    if let Some((f, _)) = e.split_once("the watermark ").and_then(|x| x.1.split_once(" cannot be read")) {
        return trf("queue.mark_unread", &[("name", pn_base::file_name(f))]);
    }
    e.to_string()
}
/// What the file of a job holds of a constant rate, in words; and that of a rate that was not kept.
fn held(x: &JobStatus) -> Option<String> {
    let h = x.rate?;
    Some(trf("queue.rate_held", &[("v", &pn_ui::num!("{}", h.asked)), ("a", &pn_ui::num!("{:.1}", h.least)), ("b", &pn_ui::num!("{:.1}", h.most))]))
}
fn over(x: &JobStatus) -> Option<String> {
    let h = x.rate.filter(|h| !h.kept())?;
    Some(trf("queue.over", &[("v", &pn_ui::num!("{}", h.asked)), ("b", &pn_ui::num!("{:.1}", h.most))]))
}
/// What is not as asked although the job is done.
fn doubts(x: &JobStatus) -> String {
    let missed = x.normalised.as_ref().filter(|n| n.missed()).map(|n| trf("queue.missed", &[("v", &db_text(n.lufs, 1)), ("t", &db_text(n.target, 1))]));
    let hurt = (!x.damage.is_empty()).then(|| damage_text(x, "queue.concealed", "queue.silenced"));
    match (hurt, missed) {
        (None, None) => x.warnings.iter().map(|w| if w.contains("over the constant rate") { over(x).unwrap_or_else(|| w.clone()) } else { warning_said(w) }).collect::<Vec<_>>().join("; "),
        (a, b) => a.into_iter().chain(b).collect::<Vec<_>>().join("; "),
    }
}
/// How much of a render is damaged and where, in pictures or, when those are whole, in sound.
fn damage_text(x: &JobStatus, pictures: &'static str, sound: &'static str) -> String {
    let (seen, heard): (Vec<_>, Vec<_>) = x.damage.iter().partition(|d| !d.sound);
    let (key, list) = if seen.is_empty() { (sound, heard) } else { (pictures, seen) };
    let n: i64 = list.iter().map(|d| d.to - d.from).sum();
    let mut names: Vec<&str> = vec![];
    for d in &list {
        if !names.contains(&d.name.as_str()) {
            names.push(&d.name);
        }
    }
    let names = names[..names.len().min(3)].join(pick(", ", "、"));
    trf(key, &[("n", &n.to_string()), ("k", &list.len().to_string()), ("t", list.first().map_or("", |d| d.tc.as_str())), ("names", &names)])
}
/// Delivers a job although its media is damaged: concealed, with every place listed.
fn anyway(s: &mut Session, ui: &mut Ui, id: Id) {
    let label = format!("{} · {}", tr("queue.anyway"), s.name(&Obj::Job(id)));
    if s.run(ui, "render", json!({"op": "set", "job": format!("job:{id}"), "values": {"damaged": "conceal"}, "label": label})).is_some() {
        s.f.p = s.app.engine.doc.snapshot();
        start(s, ui, vec![id]);
    }
}
/// "2.1 GB", as the language writes it.
fn size(n: u64) -> String {
    pn_ui::i18n::digits(jobs::bytes(n))
}
/// What is said of covered clips (`pn_engine::uncovered`).
fn of_covers(m: &str) -> &'static str {
    match m {
        m if m.contains("without grades") => "check.covers_bare",
        m if m.contains("handles are left out") => "check.covers_handles",
        m if m.contains("between those that the timeline shows") => "check.covers_between",
        m if m.contains("did not write down") => "check.covers_old",
        m if m.contains("covers hide nothing") => "check.covers_off",
        _ => "check.covers",
    }
}
/// Findings in the language of the interface.
pub fn finding_text(f: &Finding) -> String {
    let n = f.count.to_string();
    let names = f.names.iter().take(3).cloned().collect::<Vec<_>>().join(pick(", ", "、"));
    let v = f.value.map(|v| db_text(v as f32, 1)).unwrap_or_default();
    let l = f.limit.map(|v| db_text(v as f32, 1)).unwrap_or_default();
    let key = match f.kind {
        "offline" if !names.is_empty() && f.message.contains("relink") => "check.offline",
        "offline" if !names.is_empty() && f.message.contains("not mounted") => "check.not_mounted",
        "forbidden" => "check.forbidden",
        "gaps" => "check.gaps",
        "speed" if !names.is_empty() => if f.message.contains(" is silent ") { "check.too_fast" } else { "check.fast" },
        "compound" if !names.is_empty() => if f.message.contains(" is silent ") { "check.silent" } else { "check.black" },
        "sync" => "check.sync",
        "ducking" => "check.ducking",
        "chapters" if f.level == Grade::Info => "check.chapters_off",
        "chapters" => if f.message.contains("have no title") { "check.chapters_untitled" } else { "check.chapters_close" },
        "mask" if !names.is_empty() => match &f.message {
            m if m.contains("has not been guessed") => "check.no_depth",
            m if m.contains("windows") => "check.no_mask",
            _ => "check.not_found",
        },
        "repair" if !names.is_empty() => "check.no_good",
        "impulse_response" => "check.response",
        "ocio" => if f.message.contains("rendered by Pounce") { "check.ocio_view" } else { "check.ocio" },
        "sidechain" => if f.message.contains(" gates ") { "check.gate_key" } else { "check.comp_key" },
        "short" if f.names.len() > 1 => "check.short",
        "missing" if !names.is_empty() => "check.missing",
        "network" => "check.network",
        "unknown" => "check.unknown",
        "grown" if !names.is_empty() => "check.grown",
        "gamut" => "check.gamut",
        "loudness" if f.value.is_some() => "check.loudness",
        "true_peak" => "check.true_peak",
        "proxies" => "check.proxies",
        "exists" => "check.exists",
        "same" => "check.same",
        "cut" => "check.cut",
        "longer" => "check.longer",
        "depth" => "check.depth",
        "rate" if f.names.len() == 2 => {
            // (more frames: the movie is faster)
            let up = f.names[1].parse::<f64>().unwrap_or(0.0) > f.names[0].parse::<f64>().unwrap_or(0.0);
            let key = match (f.level == Grade::Info, up) {
                (true, true) => "check.frames_up",
                (true, false) => "check.frames_down",
                (false, true) => "check.rate_up",
                (false, false) => "check.rate_down",
            };
            return trf(key, &[("a", &f.names[0]), ("b", &f.names[1])]);
        }
        "two_passes" if f.level == Grade::Error => "check.two_passes",
        "constant_rate" if !names.is_empty() => "check.constant_rate",
        "best_quality" => "check.best_quality",
        "behind" => "check.behind",
        "covers" => of_covers(&f.message),
        "damaged" => if f.level == Grade::Error { "check.damaged" } else { "check.concealed" },
        "range" if names.contains(pick(", ", "、")) => {
            let n = |v: Option<f64>| format!("{:.0}", v.unwrap_or(0.0));
            let key = if f.level == Grade::Warning { "check.range_up" } else { "check.range_down" };
            return trf(key, &[("a", &f.names[0]), ("b", &f.names[1]), ("v", &n(f.limit)), ("p", &n(f.value))]);
        }
        "verify" => {
            let [what, a, b] = &f.names[..] else { return f.message.clone() };
            let what = tr(crate::params::look::intern(what)).text;
            return match (f.count, b.as_str()) {
                (0, "") => format!("{what}{}{a}", pick(": ", "：")),
                (0, _) => trf("check.verify", &[("k", what), ("a", a), ("b", b)]),
                _ => trf("check.fault", &[("k", what), ("t", a), ("n", &n)]),
            };
        }
        "verified" => "check.verified",
        "size" => return trf("check.size", &[("a", &size(f.value.unwrap_or(0.0) as u64)), ("n", &n)]),
        "space" => {
            return trf("check.space", &[("a", &size(f.value.unwrap_or(0.0) as u64)), ("b", &size(f.limit.unwrap_or(0.0) as u64))]);
        }
        _ => return f.message.clone(),
    };
    trf(key, &[("n", &n), ("names", &names), ("v", &v), ("l", &l), ("s", &pn_ui::num!("{:.1}", f.value.unwrap_or(0.0)))])
}
pub const CHECKS: &[Entry] = &[
    ("check.offline", "{n} media items are offline: {names}. Relink them.", "{n} 个媒体离线：{names}。请重新链接。"),
    ("check.not_mounted", "{n} media items are not available, their volume is not mounted: {names}", "{n} 个媒体不可用，所在磁盘未挂载：{names}"),
    ("check.forbidden", "{n} media items must not be read, there is no permission: {names}", "{n} 个媒体没有读取权限：{names}"),
    ("check.no_depth", "The depth of {n} clips has not been guessed, what goes by it does nothing: {names}", "{n} 个片段尚未估算深度，依深度的特效不起作用：{names}"),
    ("check.no_mask", "The masks of {n} windows are not on this Mac, the windows cover nothing: {names}", "{n} 个窗口的遮罩不在这台 Mac 上，窗口不起作用：{names}"),
    ("check.not_found", "What effects of {n} clips go by has not been found yet, they do nothing: {names}", "{n} 个片段的特效所依据的内容尚未查找，不起作用：{names}"),
    ("check.no_good", "{n} clips have frames replaced and no good one near, they are shown as they are: {names}", "{n} 个片段有需要替换的帧，但附近没有完好的帧，仍按原样显示：{names}"),
    ("check.short", "{n} clips reach behind the end of their media: {names}", "{n} 个片段超出素材结尾：{names}"),
    ("check.missing", "{n} pictures of a sequence are missing or cannot be read: {names}", "序列中有 {n} 帧画面缺失或无法读取：{names}"),
    ("check.unknown", "{n} effects are not known to this version of Pounce and are left out: {names}", "此版本的 Pounce 不认识 {n} 个特效，画面与声音不含它们：{names}"),
    ("check.network", "{n} effects are made with Pounce's own network, the chosen one is not on this Mac: {names}", "{n} 处效果改用 Pounce 自带的模型，所选模型不在本机：{names}"),
    ("check.grown", "{n} new pictures lie beside a sequence: {names}", "序列旁边有 {n} 帧新画面：{names}"),
    ("check.gaps", "{n} gaps without a picture, {s} s in all", "{n} 处没有画面的空隙，共 {s} 秒"),
    ("check.frames_up", "The timeline of {a} is delivered at {b}: every frame once, picture and sound 0.1 % faster", "时间线为 {a}，以 {b} 交付：逐帧对应，画面与声音加快 0.1%"),
    ("check.frames_down", "The timeline of {a} is delivered at {b}: every frame once, picture and sound 0.1 % slower", "时间线为 {a}，以 {b} 交付：逐帧对应，画面与声音放慢 0.1%"),
    ("check.rate_up", "The timeline has {a} and this job {b} frames a second: one of a thousand frames comes twice. “At another rate: every frame once” plays each once, 0.1 % faster", "时间线为 {a}，此任务为 {b}：每千帧会重复一帧。将“改变帧率时”设为“逐帧对应”，则每帧只出现一次，整体加快 0.1%"),
    ("check.rate_down", "The timeline has {a} and this job {b} frames a second: one of a thousand frames is left out. “At another rate: every frame once” plays each once, 0.1 % slower", "时间线为 {a}，此任务为 {b}：每千帧会丢掉一帧。将“改变帧率时”设为“逐帧对应”，则每帧都保留，整体放慢 0.1%"),
    ("check.too_fast", "{n} clips are silent by their speed: {names}", "{n} 个片段因速度过快或过慢而没有声音：{names}"),
    ("check.fast", "{n} clips are quieter by their speed: {names}", "{n} 个片段因速度过快或过慢而声音变小：{names}"),
    ("check.black", "{names} is black for a while: the timeline inside has no picture there", "{names} 有一段黑场：内部时间线在那里没有画面"),
    ("check.silent", "{names} is silent: the timeline inside has no sound there", "{names} 没有声音：内部时间线在那里没有声音"),
    ("check.verify", "{k}: {a}, not {b}", "{k}：{a}，应为 {b}"),
    ("check.fault", "{k} at {t}, {n} frames", "{k}：{t}，{n} 帧"),
    ("check.verified", "The file is as it should be: {n} checks", "文件符合要求：{n} 项检查"),
    ("verify.subtitles", "Subtitle tracks", "字幕轨道"),
    ("verify.opens", "Opens", "打开"),
    ("verify.picture", "Picture", "画面"),
    ("verify.sound", "Sound", "声音"),
    ("verify.codec", "Codec", "编码"),
    ("verify.bit_rate", "Bit rate, Mb/s", "码率（Mb/s）"),
    ("verify.container", "Container", "封装"),
    ("verify.fast_start", "Index at the beginning", "索引在文件开头"),
    ("verify.texts", "Title and the like", "标题等文字"),
    ("verify.sound_codec", "Sound codec", "声音编码"),
    ("verify.duplicate", "Pictures that come again", "重复的画面"),
    ("verify.size", "Size", "尺寸"),
    ("verify.tags", "Colour tags", "色彩标签"),
    ("verify.timecode", "Timecode", "时间码"),
    ("verify.rate", "Frame rate", "帧率"),
    ("verify.sound_format", "Sound format", "声音格式"),
    ("verify.decodes", "Pictures that decode", "可解码的画面"),
    ("verify.decodes_sound", "Sound that decodes", "可解码的声音"),
    ("verify.frames", "Frames", "帧数"),
    ("verify.duration", "Duration, s", "时长（秒）"),
    ("verify.lengths", "Picture and sound differ in length", "画面与声音长度不同"),
    ("verify.starts", "Sound begins beside the picture", "声音与画面起点不同"),
    ("verify.content", "Pictures of the timeline in their places", "画面与时间线对应"),
    ("verify.same_sound", "Sound of the timeline in its place, by channel", "声音与时间线逐声道对应"),
    ("verify.streams", "Sounds", "声音流"),
    ("verify.av_offset", "Sound against picture, s", "音画偏差（秒）"),
    ("verify.loudness", "Loudness", "响度"),
    ("verify.checksum", "Checksum", "校验和"),
    ("verify.black", "Black", "黑场"),
    ("verify.flash", "Flash", "闪帧"),
    ("verify.frozen", "Frozen", "定格"),
    ("verify.levels", "Illegal levels", "越界电平"),
    ("verify.offline", "Picture that cannot be decoded", "无法解码的画面"),
    ("verify.clipping", "Clipping", "削波"),
    ("verify.silence", "Silence", "静音"),
    ("verify.phase", "Out of phase", "反相"),
    ("check.ocio", "The OpenColorIO configuration cannot be read; {n} effects are left out: {names}", "无法读取 OpenColorIO 配置；{n} 个效果未应用：{names}"),
    ("check.ocio_view", "The OpenColorIO configuration cannot be read; the pictures are rendered by Pounce instead of {names}", "无法读取 OpenColorIO 配置；画面由 Pounce 渲染，而不是 {names}"),
    ("check.response", "{n} convolutions cannot be rendered, their impulse response is not there: {names}", "{n} 个卷积混响无法渲染，脉冲响应文件不在：{names}"),
    ("check.gate_key", "{n} gates listen to nothing and stay shut: {names}", "{n} 个噪声门的侧链没有来源，保持关闭：{names}"),
    ("check.comp_key", "{n} compressors listen to nothing and do nothing: {names}", "{n} 个压缩器的侧链没有来源，不起作用：{names}"),
    ("check.size", "The file comes to about {a}, measured at {n} places", "文件约 {a}，按 {n} 处画面测得"),
    ("check.chapters_off", "The timeline has {n} chapters, the file will not have them: turn Chapters on", "时间线有 {n} 个章节，文件不会包含：请打开“章节”"),
    ("check.chapters_close", "{n} chapters are shorter than 10 s: {names}", "{n} 个章节短于 10 秒：{names}"),
    ("check.chapters_untitled", "{n} chapters have no title and are left out", "{n} 个章节没有标题，不会写入"),
    ("check.ducking", "{n} tracks duck under nothing: {names}", "{n} 条轨道的闪避没有来源：{names}"),
    ("check.sync", "{n} linked clips are out of sync", "{n} 个链接的片段不同步"),
    ("check.gamut", "{n} sampled frames leave the output range, up to {s} %", "{n} 个抽查帧超出输出范围，最多 {s} %"),
    ("check.loudness", "Integrated loudness {v} LUFS, target {l}", "综合响度 {v} LUFS，目标 {l}"),
    ("check.true_peak", "True peak {v} dBTP is above {l} at {n} places", "真峰值 {v} dBTP 超过 {l}，共 {n} 处"),
    ("check.proxies", "{n} clips will be rendered from proxies", "{n} 个片段将使用代理渲染"),
    ("check.range_up", "Graded for {a} at {v} nits, written as {b} at {p} nits: look at it on an HDR display", "按 {a}（{v} 尼特）调色，输出为 {b}（{p} 尼特）：请在 HDR 显示器上检查"),
    ("check.range_down", "Graded for {a} at {v} nits, written as {b} at {p} nits", "按 {a}（{v} 尼特）调色，输出为 {b}（{p} 尼特）"),
    ("check.cut", "Its timeline is shorter now: {n} frames of this job are not there", "时间线变短了：此任务有 {n} 帧已不存在"),
    ("check.longer", "Its timeline is longer now: {n} frames behind its end are not in this job", "时间线变长了：末尾多出的 {n} 帧不在此任务内"),
    ("check.covers", "{n} frames were not looked at, and somebody may be seen there: choose Cover faces, plates and screens again ({names})", "有 {n} 帧没有查看过，可能有人露出：请重新执行“人脸、车牌、屏幕打码”（{names}）"),
    ("check.covers_off", "{n} covers hide nothing: switch their nodes on, or delete them ({names})", "{n} 处打码没有遮住画面：请启用对应的节点，或将其删除（{names}）"),
    ("check.covers_old", "Covered by an earlier version of Pounce: look at every picture, or cover again ({names})", "由较早版本的 Pounce 打码：请逐一查看画面，或重新打码（{names}）"),
    ("check.covers_bare", "Rendered without grades, and so without covers: what they hide is seen ({names})", "不含调色渲染，打码也不会出现：被遮住的内容会露出（{names}）"),
    ("check.covers_handles", "Covered clips get no handles where nobody looked: make them longer, cover them again and trim them back ({names})", "已打码的片段在没有查看过的部分不带余量：请加长片段、重新打码，再修剪回来（{names}）"),
    ("check.covers_between", "Files at the rate of the recording have frames that nobody looked at: look at them, or render at the rate of the timeline ({names})", "按素材帧率渲染的文件含有没有查看过的帧：请查看文件，或按时间线帧率渲染（{names}）"),
    ("check.behind", "Its range lies behind the end of its timeline: choose another render range", "任务范围在时间线结尾之后：请重新选择渲染范围"),
    ("check.same", "{names} writes the same file: rename one of them", "“{names}”写入同一个文件：请改名"),
    ("check.damaged", "{n} sampled frames are damaged: the render would fail", "{n} 个抽查帧损坏：渲染会失败"),
    ("check.concealed", "{n} sampled frames are damaged and will be concealed", "{n} 个抽查帧损坏，将用相邻画面代替"),
    ("check.exists", "The file exists already; you will be asked", "文件已存在，渲染时会询问"),
    ("check.constant_rate", "Constant rate of {names}: MP4 and MOV hold no stuffing, so flat passages take less; none is to take more (with a buffer of half a second)", "恒定码率 {names}：MP4 和 MOV 不含填充数据，平坦的段落会低于该码率；任何段落都不应超过它（缓冲为半秒）"),
    ("queue.constant", "Constant: the rate is a cap. MP4 and MOV hold no stuffing, so flat passages take less; none is to take more (with a buffer of half a second)", "恒定：码率为上限。MP4 和 MOV 不含填充数据，平坦的段落会低于该码率；任何段落都不应超过它（缓冲为半秒）"),
    ("queue.rate_held", "Constant rate of {v} Mb/s: the seconds of the file take {a} to {b} Mb/s", "恒定码率 {v} Mb/s：文件各秒为 {a} 至 {b} Mb/s"),
    ("queue.over", "The encoder went over the constant rate: up to {b} Mb/s in a second, {v} were asked for", "编码器超出了恒定码率：单秒最高 {b} Mb/s，要求为 {v} Mb/s"),
    ("check.best_quality", "Highest quality has no effect with a constant rate: the rate is kept. For the highest quality, set Rate control to Variable.", "恒定码率下“最高质量”不起作用：以码率为准。如需最高质量，请将“码率控制”设为“可变”。"),
    ("check.two_passes", "{names}: the encoder of this Mac does not take two passes with these settings. Turn Two passes off, or choose another codec.", "{names}：这台 Mac 的编码器不支持以这些设置进行两遍编码，请关闭“两遍编码”，或选择其他编码"),
    ("check.depth", "{names}: 8 bit show bands in HDR. Choose a codec with 10 bit.", "{names}：8 位 HDR 会出现色带，请选择 10 位编码"),
    ("check.space", "About {a} needed, {b} free on the volume", "约需 {a}，磁盘剩余 {b}"),
];
// ------------------------------------------------------------------ panel
#[derive(Default)]
pub struct Queue {
    rename: Option<(Id, String)>,
    menu_of: Option<Id>,
}
impl Queue {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let n = s.f.p.queue.len();
        let out = Panel::new("queue", tr("panel.queue")).tools(move |ui| {
            if n > 0 {
                let text = trf("queue.hdr_note", &[("n", &n.to_string())]);
                Label::new(&text).font(T10).color(ui.theme.text_3).show(ui);
            }
            IconButton::cmd("job.removeDone").small().show(ui);
        });
        out.show(ui, area, |ui| self.body(ui, s));
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session) {
        let mut r = ui.avail();
        let foot = r.cut_b(52.0);
        let t = ui.theme;
        ui.draw.hline(foot.x, foot.y, foot.w, t.line_soft);
        let order: Vec<Obj> = std::iter::once(Obj::Job(0)).chain(s.f.p.queue.iter().map(|j| Obj::Job(j.id))).collect();
        let range = |a: &Obj, b: &Obj| -> Vec<Obj> {
            let f = |o: &Obj| order.iter().position(|x| x == o).unwrap_or(0);
            let (x, y) = (f(a).min(f(b)), f(a).max(f(b)));
            // the draft is not a job of the queue: it is never part of a range of them
            order[x..=y].iter().filter(|o| x == y || **o != Obj::Job(0)).cloned().collect()
        };
        let queue = s.f.p.queue.clone();
        let mut sel = std::mem::take(&mut s.sel);
        let mut moved = None;
        let mut events = vec![];
        let mut menu = WidgetId::NONE;
        ScrollArea::vertical("scroll").show(ui, r, |ui| {
            ui.gap(0.0);
            let mut it = Items::begin(ui, "jobs", r, &mut sel, &range, ItemsOpts { marquee: false, movable: true, verbs: true, ..Default::default() });
            menu = it.id().child("menu");
            ui.space(6.0);
            let c = ui.alloc_fill(DRAFT_H).inset2(8.0, 0.0);
            let o = it.item(ui, 0usize, &Obj::Job(0), c);
            card(ui, c, &o);
            draft(ui, s, c);
            ui.node(o.resp.id, "job.0", rect(c.x, c.y, c.w, 24.0), Role::Row, tr("queue.draft").text, |n| {
                n.addr = "job:0".into();
                n.flag(Flags::SELECTED, o.selected);
            });
            let mut rects = vec![];
            for (i, j) in queue.iter().enumerate() {
                ui.space(6.0);
                let c = ui.alloc_fill(CARD_H).inset2(8.0, 0.0);
                rects.push(c);
                if !ui.draw.visible(c) {
                    continue;
                }
                let o = it.item(ui, j.id as usize, &Obj::Job(j.id), c);
                card(ui, c, &o);
                if o.selected {
                    s.jobs.seen.insert(j.id);
                }
                self.job(ui, s, c, j, i, &o, menu);
            }
            ui.space(6.0);
            if queue.is_empty() {
                let rest = rect(r.x, c.b(), r.w, (r.b() - c.b()).max(120.0));
                EmptyState { icon: "queue", text: tr("queue.empty").text, hint: tr("queue.empty_hint").text, cmds: &[] }.show(ui, rest);
            }
            // where a dragged job would go
            let mut land = None;
            if let Some(m) = it.moved() {
                if m.grabbed != Obj::Job(0) {
                    let y = ui.input.mouse.y;
                    let k = rects.iter().filter(|b| y > b.cy()).count();
                    let ly = rects.get(k).map_or_else(|| rects.last().map_or(c.b(), |b| b.b() + 3.0), |b| b.y - 3.0);
                    ui.overlay(|ui| ui.drop_line(c.x, ly, c.w));
                    land = Some((m.phase, m.copy, k));
                }
            }
            let nav = |l: Option<&Obj>, _: i32, dy: i32| -> Option<Obj> {
                let i = l.and_then(|l| order.iter().position(|x| x == l));
                match (i, dy) {
                    (Some(i), 0) => Some(order[i].clone()),
                    (None, 0) => None,
                    (i, d) => order.get(i.map_or(0, |i| (i as i64 + d as i64).clamp(0, order.len() as i64 - 1)) as usize).cloned(),
                }
            };
            let (ev, _) = it.end(ui, &|| order[1..].to_vec(), &nav);
            events = ev;
            moved = land;
        });
        s.sel = sel;
        if let Some((EditPhase::End, copy, k)) = moved {
            let ids = s.selected_jobs();
            for (n, id) in ids.iter().filter(|i| **i != 0).enumerate() {
                if copy {
                    s.run(ui, "render", json!({"op": "duplicate", "job": format!("job:{id}")}));
                } else {
                    let at = s.f.p.queue.iter().position(|j| j.id == *id).unwrap_or(0);
                    let to = (k + n).saturating_sub((at < k) as usize);
                    if to != at {
                        s.run(ui, "render", json!({"op": "move", "job": format!("job:{id}"), "index": to}));
                    }
                }
            }
        }
        for e in events {
            match e {
                ItemEvent::Selected(_) => {
                    s.held = true;
                    s.sub.clear();
                }
                ItemEvent::Verb(v) => verb(s, ui, &v),
                ItemEvent::Rename(Obj::Job(id)) if id != 0 => self.rename = Some((id, s.job(id).map(|j| j.name.clone()).unwrap_or_default())),
                ItemEvent::Open(Obj::Job(id)) if id != 0 => {
                    if let Some(st) = s.job_status(id).filter(|st| st.state == JobState::Done) {
                        ui.plat.open_url(&crate::chat::file_address(std::path::Path::new(&st.path)));
                    }
                }
                ItemEvent::Menu(Some(Obj::Job(id)), _) => {
                    self.menu_of = Some(id);
                    ui.open_context_menu(menu);
                }
                _ => {}
            }
        }
        self.menu(ui, s, menu);
        for Relink(m) in ui.drain::<Relink>() {
            s.sel.replace(Obj::Media(m));
            ui.run("media.relink");
        }
        let b = foot.inset2(10.0, 12.0);
        let w = 132.0f32.min(b.w);
        Button::cmd("job.renderAll").large().at(rect(b.x, b.y, w, 28.0)).show(ui);
        // what the button would write
        let ids = to_render(s);
        let waiting: Vec<&RenderJob> = s.f.p.queue.iter().filter(|j| ids.contains(&j.id)).collect();
        if !waiting.is_empty() {
            let total = waiting.iter().filter_map(|j| bytes_of(s, j)).sum::<u64>();
            let free = waiting.first().and_then(|j| free_space(s, ui.time(), j));
            let text = match free {
                Some(f) => format!("{} / {}", about(total), size(f)),
                None => about(total),
            };
            ui.draw.text_elided(rect(b.x + w + 10.0, b.y, b.w - w - 10.0, 28.0), &text, N11, t.text_3, Align::Right, Elide::End);
        }
    }
    /// One job (C-47).
    fn job(&mut self, ui: &mut Ui, s: &mut Session, c: Rect, j: &RenderJob, index: usize, o: &ItemOut, menu: WidgetId) {
        let t = ui.theme;
        let st = s.job_status(j.id).cloned();
        let q = jobs::sequence(&s.f.p, j).cloned();
        let photos = j.photos.is_some();
        let path = match (&st, &q) {
            (Some(st), _) if !st.path.is_empty() => st.path.clone(),
            _ if photos => j.params.text("location").to_string(),
            (_, Some(q)) => jobs::output_path(j, &s.f.p, q).to_string_lossy().into_owned(),
            _ => String::new(),
        };
        let name = match &j.name {
            _ if photos => pn_commands::tools::photo_job_name(j, &s.f.p),
            n if n.is_empty() => pn_base::file_name(&path).to_string(),
            n => n.clone(),
        };
        ui.push_scope(("job", j.id as usize));
        let mut relink = None;
        let mut conceal = false;
        let mut b = c.inset2(10.0, 10.0);
        let running = st.as_ref().is_some_and(|x| x.state == JobState::Running);
        let set = ExportSettings::from_params(&j.params).unwrap_or_default();
        // frames, when the job makes pictures
        let of = st.as_ref().filter(|x| set.kind != Output::AudioOnly && x.frames_total > 1).map(|x| [("n", x.frames_done.to_string()), ("t", x.frames_total.to_string())]);
        let say = |key: &'static str| of.as_ref().map(|v| trf(key, &[(v[0].0, &v[0].1), (v[1].0, &v[1].1)]));
        if running && set.kind != Output::AudioOnly && !photos {
            // from the first moment, so that nothing moves when the first frame is there
            let f = b.cut_l(64.0);
            let f = rect(f.x, f.cy() - 18.0, 64.0, 36.0);
            b.cut_l(10.0);
            ui.draw.rect(f, t.bg_black);
            let tex = s.app.engine.exporter.preview(j.id);
            if let Some(tex) = &tex {
                let k = (f.w / tex.width() as f32).min(f.h / tex.height() as f32);
                let (w, h) = (tex.width() as f32 * k, tex.height() as f32 * k);
                ui.draw.image(f.centered(w, h), tex, &ImageOpts { opaque: true, ..Default::default() });
            }
            ui.node(ui.id_of("picture"), "picture", f, Role::Image, tr("queue.picture").text, |n| {
                n.value(if tex.is_some() { "on" } else { "off" });
            });
        }
        let l1 = rect(b.x, b.y, b.w, 18.0);
        let l2 = rect(b.x, b.y + 19.0, b.w, 18.0);
        let l3 = rect(b.x, b.y + 38.0, b.w, 18.0);
        let (icon, word, color) = look(t, j, st.as_ref());
        // status at the right of the first line
        let mut right = l1;
        let act = right.cut_r(22.0);
        if running {
            if IconButton::new("close", Caption::keyed("cancel", ui.cmds.label("job.cancel").as_str())).small().at(rect(act.x + 2.0, act.y - 1.0, 20.0, 20.0)).show(ui).clicked {
                s.run(ui, "render", json!({"op": "cancel", "job": format!("job:{}", j.id)}));
            }
            // (one that waits while somebody plays or records goes on meanwhile)
            let paused = st.as_ref().is_some_and(|x| x.paused || x.held.is_some());
            let p = right.cut_r(22.0);
            let (ic, cmd) = if paused { ("play", "job.resume") } else { ("pause", "job.pause") };
            if IconButton::new(ic, Caption::keyed("pause", ui.cmds.label(cmd).as_str())).small().at(rect(p.x + 2.0, p.y - 1.0, 20.0, 20.0)).show(ui).clicked {
                s.run(ui, "render", json!({"op": if paused { "resume" } else { "pause" }, "job": format!("job:{}", j.id)}));
            }
        } else if st.as_ref().is_some_and(|x| matches!(x.state, JobState::Failed | JobState::Cancelled)) {
            let r = IconButton::new("refresh", Caption::keyed("retry", tr("queue.retry").text)).small().at(rect(act.x + 2.0, act.y - 1.0, 20.0, 20.0)).show(ui);
            if r.clicked {
                start(s, ui, vec![j.id]);
            }
            if let Some(Cause::Media { media, .. }) = st.as_ref().map(|x| &x.cause).filter(|_| st.as_ref().is_some_and(|x| x.state == JobState::Failed)) {
                let p = right.cut_r(22.0);
                if IconButton::new("relink", Caption::keyed("relink", tr("queue.relink").text)).small().at(rect(p.x + 2.0, p.y - 1.0, 20.0, 20.0)).show(ui).clicked {
                    relink = media.first().copied();
                }
            }
        } else if IconButton::new("more", Caption::keyed("more", tr("ui.more").text)).small().at(rect(act.x + 2.0, act.y - 1.0, 20.0, 20.0)).show(ui).clicked {
            self.menu_of = Some(j.id);
            ui.open_context_menu(menu);
        }
        let ww = ui.draw.text.width(&word, N11) + 4.0;
        let w = right.cut_r(ww);
        ui.draw.text_in(w, &word, N11, color, Align::Right);
        if !icon.is_empty() {
            let i = right.cut_r(18.0);
            ui.draw.icon(i, icon, 14.0, color);
        }
        right.cut_r(6.0);
        match &mut self.rename {
            Some((id, text)) if *id == j.id => {
                let e = TextField::new(Caption::keyed("name", tr("queue.file").text)).at(rect(right.x - 4.0, right.y - 2.0, right.w, 22.0)).held().show(ui, text);
                if e.focus_lost || e.ended || e.cancelled {
                    let text = text.trim().to_string();
                    let kept = !e.cancelled && crate::said::needs_name(s, ui, &text, &j.name);
                    // refused: the field has the text again and says why
                    if e.cancelled || kept || s.run(ui, "render", json!({"op": "set", "job": format!("job:{}", j.id), "name": text})).is_some() {
                        self.rename = None;
                    }
                } else if !e.focused {
                    ui.set_focus(e.id, true);
                }
            }
            _ => {
                let ink = if j.held { t.text_4 } else { t.text_1 };
                let renamed = jobs::renamed(&s.f.p, j).map(|n| trf("queue.renamed", &[("name", n)]));
                let open = st.as_ref().is_none_or(|x| matches!(x.state, JobState::Failed | JobState::Cancelled));
                let clash = s.jobs.clash.get(&j.id).filter(|_| open).map(|o| trf("check.same", &[("names", &s.name(&Obj::Job(*o)))]));
                let length = q.as_ref().filter(|_| open).and_then(|q| jobs::length(j, q)).map(|(k, n)| {
                    let key = CHECKS.iter().find(|e| e.0.strip_prefix("check.") == Some(k)).map_or("check.cut", |e| e.0);
                    trf(key, &[("n", &n.to_string())])
                });
                let clash = clash.or(length);
                let note = clash.clone().or(renamed);
                // the name first; the note takes what it leaves, whole or as its glyph
                let nw = note.as_ref().map_or(0.0, |n| ui.draw.text.width(n, T10) + 18.0);
                let tw = ui.draw.text.width(&name, T11.weight(600));
                let words = tw + 8.0 + nw <= right.w;
                let room = if note.is_none() { right.w } else if words { tw } else { (right.w - 18.0).max(0.0) };
                let drawn = ui.draw.text_elided(rect(right.x, right.y, room, right.h), &name, T11.weight(600), ink, Align::Left, Elide::Middle);
                if j.held {
                    let y = ui.draw.snap(drawn.cy());
                    ui.draw.hline(drawn.x, y, drawn.w, ink);
                }
                if let Some(n) = note {
                    let c = if clash.is_some() { t.warn } else { t.text_3 };
                    let b = rect(drawn.r() + 8.0, right.y, if words { nw } else { 14.0 }, right.h);
                    ui.draw.icon(rect(b.x, b.y, 12.0, b.h), if clash.is_some() { "warning" } else { "info" }, 12.0, c);
                    if words {
                        ui.draw.text_in(rect(b.x + 16.0, b.y, b.w - 16.0, b.h), &n, T10, c, Align::Left);
                    }
                    let id = ui.make_id("note");
                    let e = ui.interact(b, id, Sense::HOVER);
                    ui.tooltip(&e, &n, None, None);
                    ui.node(id, "note", b, Role::Text, &n, |_| {});
                }
            }
        }
        let sum = match &q {
            _ if photos => crate::photo_jobs::line(s, j),
            Some(q) => set.summary(q, &s.f.p.color_of(q).output),
            None => tr("queue.no_timeline").to_string(),
        };
        let frame = match &st {
            Some(x) if running && photos => Some(crate::photo_jobs::progress(x.frames_done, x.frames_total)),
            _ if running && st.as_ref().is_some_and(|x| !matches!(x.stage, Stage::Loudness | Stage::Checking)) => say("queue.frame_of"),
            _ => None,
        };
        let mut l2 = l2;
        if let Some(f) = &frame {
            let r = l2.cut_r(ui.draw.text.width(f, N11));
            l2.cut_r(8.0);
            ui.draw.text_in(r, f, N11, t.text_2, Align::Right);
        }
        ui.draw.text_elided(l2, &sum, T11, t.text_3, Align::Left, Elide::End);
        match &st {
            Some(x) if running => {
                let text = timing(x);
                let tw = ui.draw.text.width(&text, N11) + 8.0;
                let bar = rect(l3.x, l3.cy() - 2.0, (l3.w - tw).max(24.0), 4.0);
                ui.draw.rrect(bar, 2.0, t.bg_well);
                ui.draw.rrect(rect(bar.x, bar.y, bar.w * x.progress.clamp(0.0, 1.0), bar.h), 2.0, if x.paused { t.text_3 } else { t.accent });
                ui.draw.text_in(l3, &text, N11, t.text_2, Align::Right);
            }
            Some(x) if x.state == JobState::Failed => {
                let text = failure(&s.f.p, x);
                let mut l3 = l3;
                if x.can_conceal {
                    let word = tr("queue.anyway").text;
                    let b = l3.cut_r((ui.draw.text.width(word, T11.weight(500)) + 18.0).ceil().min(l3.w * 0.5));
                    let body = tr("queue.anyway_body").text;
                    if Button::new(Caption::keyed("anyway", word)).small().tip(body).at(b.mid_strip(18.0)).show(ui).clicked {
                        conceal = true;
                    }
                    l3.cut_r(6.0);
                }
                ui.draw.text_elided(l3, &text, T11, t.err, Align::Left, Elide::End);
                let id = ui.make_id("error");
                let e = ui.interact(l3, id, Sense::HOVER);
                ui.tooltip(&e, if x.can_conceal { &text } else { &x.error }, None, None);
                ui.node(id, "error", l3, Role::Text, &text, |_| {});
            }
            Some(x) if x.state == JobState::Done => {
                let whole = x.warnings.is_empty() && x.damage.is_empty();
                // (where photos went is said at once)
                let fresh = !s.jobs.seen.contains(&j.id) && whole && !photos;
                let text = if whole { held(x).into_iter().chain([tidy(std::path::Path::new(&path))]).collect::<Vec<_>>().join("  ·  ") } else { doubts(x) };
                let (ink, el) = if whole { (t.text_3, Elide::Middle) } else { (t.warn, Elide::End) };
                if fresh {
                    let bar = rect(l3.x, l3.cy() - 2.0, l3.w, 4.0);
                    ui.draw.rrect(bar, 2.0, t.ok);
                } else {
                    ui.draw.text_elided(l3, &text, T11, ink, Align::Left, el);
                }
                if !whole {
                    let id = ui.make_id("warning");
                    let e = ui.interact(l3, id, Sense::HOVER);
                    let mut tip: Vec<String> = x.warnings.iter().take(12).map(|w| warning_said(w)).collect();
                    if x.warnings.len() > tip.len() {
                        tip.push("…".into());
                    }
                    ui.tooltip(&e, &tip.join("\n"), None, None);
                    ui.node(id, "warning", l3, Role::Text, &text, |_| {});
                }
            }
            _ => {
                let text = tidy(std::path::Path::new(&path));
                // what it may become; of a cancelled job, what is there: the frames of a sequence stay, a file that is not whole does not
                let size = match &st {
                    Some(x) if x.state == JobState::Cancelled => if set.kind == Output::ImageSequence && x.frames_done > 0 && !photos { say("queue.kept").unwrap_or_default() } else { String::new() },
                    _ if photos => String::new(),
                    _ => estimate(s, j),
                };
                let sw = if size.is_empty() { 0.0 } else { ui.draw.text.width(&size, N11) + 6.0 };
                ui.draw.text_in(l3, &size, N11, t.text_3, Align::Right);
                ui.draw.text_elided(rect(l3.x, l3.y, l3.w - sw, l3.h), &text, T11, t.text_3, Align::Left, Elide::Middle);
                ui.node(ui.id_of("file"), "file", l3, Role::Text, &text, |n| {
                    n.value(size.clone());
                });
            }
        }
        ui.pop_scope();
        let val = match &st {
            Some(x) if running => format!("{word} {:.0} %{}", x.progress * 100.0, frame.map_or(String::new(), |f| format!("  ·  {f}"))),
            _ => word.clone(),
        };
        ui.node(o.resp.id, format!("job.{}", j.id), c, Role::Row, &name, |n| {
            n.addr = format!("job:{}", j.id);
            n.value(val);
            n.flag(Flags::SELECTED, o.selected).flag(Flags::OFF, j.held);
        });
        let _ = index;
        if conceal {
            anyway(s, ui, j.id);
        }
        if let Some(m) = relink {
            // the media item becomes the subject of the command; the job is selected again after it
            ui.post(Relink(m));
        }
    }
    fn menu(&mut self, ui: &mut Ui, s: &mut Session, menu: WidgetId) {
        let Some(id) = self.menu_of else { return };
        let Some(j) = s.job(id).cloned() else { return };
        let (name, addr) = (s.name(&Obj::Job(id)), format!("job:{id}"));
        let st = s.job_status(id).cloned();
        let m = ui.popup_open(menu).then(|| {
            let avail = |v: &str| match v {
                "object.reset" => Ok(()),
                "object.remove" | "object.duplicate" | "object.enable" | "object.edit" | "object.cut" if id != 0 => Ok(()),
                "object.copy" => Ok(()),
                "object.paste" | "object.pasteOnto" if holds_jobs(s) => Ok(()),
                "object.paste" | "object.pasteOnto" => Err(tr(if s.app.clipboard_kind().is_none() { "obj.empty_clipboard" } else { "obj.other_clipboard" }).to_string()),
                _ => Err(format!("{} {}", tr("reason.not_for"), Kind::Job.name())),
            };
            let mut e = Menu::new();
            if id != 0 {
                let state = st.as_ref().map(|x| x.state);
                let word = match state {
                    Some(JobState::Failed | JobState::Cancelled) => tr("queue.retry").text,
                    Some(JobState::Done) => tr("queue.again").text,
                    _ => ui_render(),
                };
                let live = st.as_ref().is_some_and(|x| x.live());
                e = e.local("job.render").named(word).unavailable(live.then(|| tr("queue.running").text));
                e = e.cmds(&["job.pause", "job.resume", "job.cancel", "job.copyLog"]);
                // (what is made of it goes on: to a platform, a key for a cinema, other Macs)
                e = e.sep().cmds(&["job.upload", "job.key", "job.otherMacs"]).sep();
                e = e.item("first", tr("queue.first").text).icon("chevron_up");
                if j.photos.is_none() {
                    e = e.item("draft", tr("queue.to_draft").text);
                }
                if st.as_ref().is_some_and(|x| x.can_conceal) {
                    e = e.item("anyway", tr("queue.anyway").text);
                }
                if st.as_ref().is_some_and(|x| !x.damage_report.is_empty()) {
                    e = e.item("report", tr("queue.report").text).icon("info");
                }
                let done = state == Some(JobState::Done);
                e = e.local("media.show").named(tr("queue.reveal").text).unavailable((!done).then(|| tr("queue.none_done").text));
            }
            e = e.local("job.check").named(tr(if written(s, id).is_some() { "queue.verify" } else { "queue.deep" }).text);
            crate::kinds::menu(ui, s, &Obj::Job(id), &name, &addr, &avail, e)
        });
        let x = m.and_then(|m| ui.context_menu_at(menu, || m));
        match x.as_deref() {
            Some("job.render") => start(s, ui, vec![id]),
            Some("first") => {
                s.run(ui, "render", json!({"op": "move", "job": addr, "index": 0}));
            }
            Some("draft") => {
                let mut v = j.params.to_view(schemas::job(), None);
                // (hooks that somebody else has named for it are not named by whoever uses its settings)
                if !pn_commands::tools::hooks_of_person(&s.app, id) {
                    v.as_object_mut().and_then(|m| m.remove("hooks"));
                }
                s.run(ui, "render", json!({"op": "set", "job": "job:0", "preset": j.preset, "values": v, "label": tr("queue.to_draft").text}));
                s.sel.replace(Obj::Job(0));
            }
            Some("anyway") => anyway(s, ui, id),
            Some("report") => {
                if let Some(x) = &st {
                    ui.plat.open_url(&crate::chat::file_address(std::path::Path::new(&x.damage_report)));
                }
            }
            Some("media.show") => {
                if let Some(x) = &st {
                    ui.plat.reveal(std::path::Path::new(&x.path));
                }
            }
            Some("job.check") => check(s, ui, id),
            Some("object.address") => ui.plat.set_clipboard_text(&addr),
            Some(v) => {
                let v = v.to_string();
                if v == "object.edit" {
                    self.rename = Some((id, j.name.clone()));
                } else {
                    verb(s, ui, &v);
                }
            }
            None => {}
        }
    }
}
fn ui_render() -> &'static str {
    pick("Render", "渲染")
}
/// Verbs of selected jobs.
pub fn verb(s: &mut Session, ui: &mut Ui, v: &str) {
    let ids = s.selected_jobs();
    let real: Vec<String> = ids.iter().filter(|i| **i != 0).map(|i| format!("job:{i}")).collect();
    // one step of the history, named after what was done to what
    let what = match &ids[..] {
        [] => return,
        [i] => s.name(&Obj::Job(*i)),
        v => trf("queue.hdr_note", &[("n", &v.len().to_string())]),
    };
    let label = format!("{} · {what}", ui.cmds.label(v));
    let all = |s: &mut Session, ui: &mut Ui, calls: Vec<serde_json::Value>| {
        let ops: Vec<_> = calls.into_iter().map(|a| json!({"tool": "render", "args": a})).collect();
        if !ops.is_empty() {
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
    };
    match v {
        "object.remove" | "object.removeClose" if !real.is_empty() => {
            s.run(ui, "render", json!({"op": "remove", "jobs": real, "label": label}));
        }
        "object.duplicate" if !real.is_empty() => all(s, ui, real.iter().map(|j| json!({"op": "duplicate", "job": j})).collect()),
        // D: on hold, skipped by Render all
        "object.enable" if !real.is_empty() => {
            let held = ids.iter().filter_map(|i| s.job(*i)).any(|j| j.held);
            all(s, ui, real.iter().map(|j| json!({"op": "set", "job": j, "enabled": held})).collect());
        }
        "object.reset" => {
            // (a job of photos goes back to its preset of photos; one that has none, or one of films that a version before 8 set, has nothing to go back to)
            let preset = |j: &pn_model::RenderJob| if j.photos.is_some() { pn_commands::tools::photo_job_preset(j).map(str::to_string) } else { Some(j.preset.clone()) };
            let calls = ids.iter().filter_map(|id| Some(json!({"op": "set", "job": format!("job:{id}"), "preset": preset(s.job(*id)?)?}))).collect();
            all(s, ui, calls);
        }
        // the clipboard is text that an agent can read (G-32)
        "object.copy" | "object.cut" => {
            let list: Vec<_> = ids
                .iter()
                .filter_map(|i| s.job(*i))
                .map(|j| {
                    let mut o = json!({"preset": j.preset, "name": j.name, "timeline": j.sequence, "enabled": !j.held, "values": j.params.to_view(schemas::job(), None)});
                    // a copy has the range of what it is a copy of; the draft has none
                    if let (Some(a), Some(b), Some(q)) = (j.mark_in, j.mark_out, jobs::sequence(&s.f.p, j).filter(|_| j.id != 0)) {
                        o["from"] = json!(format!("{}f", q.rate.to_frame(a)));
                        o["to"] = json!(format!("{}f", q.rate.to_frame(b - Time(1)) + 1));
                    }
                    o
                })
                .collect();
            let payload = json!({"pounce": "jobs", "jobs": list});
            ui.plat.set_clipboard_text(&payload.to_string());
            s.app.set_clipboard(payload);
            if v == "object.cut" && !real.is_empty() {
                s.run(ui, "render", json!({"op": "remove", "jobs": real, "label": label}));
            }
        }
        "object.paste" | "object.pasteInsert" => paste(s, ui, &label),
        "object.pasteOnto" => {
            let c = s.app.clipboard();
            let Some(j) = c["jobs"].get(0).filter(|_| holds_jobs(s)).cloned() else {
                ui.set_hint(tr(if c.is_null() { "obj.empty_clipboard" } else { "obj.other_clipboard" }).text);
                return;
            };
            // settings: where it goes and what it is called stay the job's own
            let mut vals = j["values"].as_object().cloned().unwrap_or_default();
            ["file_name", "location", "range"].iter().for_each(|k| drop(vals.remove(*k)));
            let calls = ids
                .iter()
                .map(|i| {
                    let mut a = json!({"op": "set", "job": format!("job:{i}"), "values": vals});
                    if let Some(p) = j["preset"].as_str().filter(|p| !p.is_empty()) {
                        a["preset"] = json!(p);
                    }
                    a
                })
                .collect();
            all(s, ui, calls);
        }
        // the place in the order of rendering
        x if x.starts_with("object.nudge") && !real.is_empty() => {
            let (n, id) = (s.f.p.queue.len(), ids.iter().copied().find(|i| *i != 0).unwrap_or(0));
            let Some(i) = s.f.p.queue.iter().position(|j| j.id == id) else { return };
            let down = x.starts_with("object.nudgeForward");
            let to = if x.ends_with("Stepped") { if down { n - 1 } else { 0 } } else if down { (i + 1).min(n - 1) } else { i.saturating_sub(1) };
            if to != i {
                s.run(ui, "render", json!({"op": "move", "job": format!("job:{id}"), "index": to, "label": label}));
            }
        }
        "object.address" => ui.plat.set_clipboard_text(&ids.iter().map(|i| format!("job:{i}")).collect::<Vec<_>>().join(" ")),
        _ => {
            let hint = format!("{}: {} {}", ui.cmds.label(v), tr("reason.not_for"), Kind::Job.name());
            ui.set_hint(&hint);
        }
    }
}
/// Whether there are jobs on the clipboard; text that another Pounce or an agent put there counts.
fn holds_jobs(s: &Session) -> bool {
    s.app.clipboard_kind().as_deref() == Some("jobs")
}
/// Jobs of the clipboard into the queue, behind the others.
fn paste(s: &mut Session, ui: &mut Ui, label: &str) {
    if s.app.clipboard().is_null() {
        if let Some(j) = ui.plat.clipboard_text().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).filter(|j| j["pounce"] == "jobs") {
            s.app.set_clipboard(j);
        }
    }
    let c = s.app.clipboard();
    if !holds_jobs(s) {
        ui.set_hint(tr(if c.is_null() { "obj.empty_clipboard" } else { "obj.other_clipboard" }).text);
        return;
    }
    let before: HashSet<Id> = s.f.p.queue.iter().map(|j| j.id).collect();
    let mut ops = vec![];
    for j in c["jobs"].as_array().into_iter().flatten() {
        let mut a = json!({"op": "add", "start": false, "values": j["values"], "name": j["name"], "settings": {}});
        // (what lies on the clipboard anybody can have put there: the person names the hooks of a job, and no text does)
        a["values"].as_object_mut().and_then(|m| m.remove("hooks"));
        if let Some(p) = j["preset"].as_str().filter(|p| !p.is_empty()) {
            a["preset"] = json!(p);
        }
        if let Some(q) = j["timeline"].as_u64().filter(|q| s.f.p.sequences.contains_key(q)) {
            a["timeline"] = json!(format!("timeline:{q}"));
            ["from", "to"].into_iter().filter(|k| j[*k].is_string()).for_each(|k| a[k] = j[k].clone());
        }
        ops.push(json!({"tool": "render", "args": a}));
    }
    if s.run(ui, "batch", json!({"ops": ops, "label": label})).is_some() {
        let p = s.app.engine.doc.snapshot();
        s.sel.set(p.queue.iter().filter(|j| !before.contains(&j.id)).map(|j| Obj::Job(j.id)));
        s.held = true;
    }
}
fn card(ui: &mut Ui, c: Rect, o: &ItemOut) {
    let t = ui.theme;
    ui.draw.rrect(c, R4, t.bg_stripe);
    ui.card_outline(c, R4, o.selected, o.resp.hovered);
}
/// The card of the draft: the four parameters used most and the one primary button.
fn draft(ui: &mut Ui, s: &mut Session, c: Rect) {
    let t = ui.theme;
    let mut b = rect(c.x, c.y + 6.0, c.w, c.h - 12.0);
    ui.push_scope("draft");
    let head = b.cut_t(18.0);
    ui.draw.text_in(head.inset2(10.0, 0.0), tr("queue.draft").text, T11.weight(600), t.text_1, Align::Left);
    let j = s.jobs.draft.clone();
    let photos = j.photos.is_some();
    if differs(&j) && !photos {
        ui.draw.text_in(head.inset2(10.0, 0.0), tr("queue.changed").text, T10, t.text_3, Align::Right);
    }
    let rows = b.cut_t(96.0);
    let has = s.seq().is_some();
    if has {
        ui.column(rows, |ui| {
            ui.gap(0.0);
            preset_row(ui, s, 0, None);
            // (photos have the names of their files, and no range)
            if let Some(mut p) = Params::of(s, &[Obj::Job(0)], false, |d| if photos { d.id == "location" } else { matches!(d.id, "file_name" | "location" | "range") }) {
                let ids = if photos { vec!["location"] } else { vec!["file_name", "location", "range"] };
                let mut acts: Vec<(usize, ParamAct)> = vec![];
                let mut choose = false;
                if let Some(src) = source(s, 0, &mut p, ids) {
                    for i in 0..src.count() {
                        let r = ui.alloc_fill(24.0);
                        for a in ui.param_at(r, &src.desc(i), &src.value(i), ParamLook::Row) {
                            acts.push((i, a));
                        }
                        if i == !photos as usize {
                            // inside the field, at its end
                            let f = rect(r.r() - 10.0 - 22.0, r.y + 2.0, 21.0, 20.0);
                            ui.draw.rect(f.inset(1.0), t.bg_well);
                            choose = IconButton::new("folder_open", Caption::keyed("choose", tr("queue.choose").text)).small().at(rect(f.x, f.y, 20.0, 20.0)).show(ui).clicked;
                        }
                    }
                }
                for (i, a) in acts {
                    p.act(i, a);
                }
                p.apply(ui, s);
                // what it writes has the room of the rows that photos have not
                if photos {
                    let r = ui.alloc_fill(24.0).inset2(10.0, 0.0);
                    let text = crate::photo_jobs::line(s, &j);
                    ui.draw.text_elided(r, &text, T11, t.text_3, Align::Left, Elide::End);
                    ui.node(ui.id_of("writes"), "writes", r, Role::Text, &text, |_| {});
                }
                if choose {
                    let dir = jobs::location(&s.jobs.draft);
                    let t = ui.plat.open_panel(OpenPanel { title: tr("queue.choose").to_string(), prompt: tr("queue.choose").to_string(), choice: None, extensions: vec![], directories: true, files: false, multiple: false, dir: dir.exists().then_some(dir) });
                    s.jobs.folder = Some((0, t));
                }
            }
        });
    } else {
        ui.draw.text_in(rows, tr("queue.no_timeline").text, T11, t.text_3, Align::Center);
    }
    let foot = rect(c.x + 10.0, c.b() - 30.0, c.w - 20.0, 24.0);
    let label = ui.cmds.label("job.add");
    let w = (ui.draw.text.width(&label, T11.weight(500)) + 44.0).min(foot.w * 0.6);
    Button::cmd("job.add").primary().at(rect(foot.r() - w, foot.y + 1.0, w, 22.0)).show(ui);
    if has && !photos {
        let size = estimate(s, &j);
        let ext = jobs::extension(&j.params).to_uppercase();
        let text = format!("{size}  ·  {ext}");
        let tw = ui.draw.text_elided(rect(foot.x, foot.y, foot.w - w - 8.0, 24.0), &text, N11, t.text_2, Align::Left, Elide::End).w;
        // a taken name is not taken twice: the number is said before the job exists
        let of = stamp(&s.f.p);
        if s.jobs.free.0 != of {
            let mut k = j.clone();
            let changed = jobs::make_unique(&s.f.p, &mut k, &|id| s.jobs.status.get(&id).is_some_and(|x| x.stopped()));
            s.jobs.free = (of, changed.then(|| (jobs::sequence(&s.f.p, &k).map(|q| pn_base::file_name(&jobs::output_path(&k, &s.f.p, q).to_string_lossy()).to_string()).unwrap_or_default(), k.renamed)));
        }
        if let Some((name, was)) = &s.jobs.free.1 {
            let r = rect(foot.x + tw + 10.0, foot.y, foot.w - w - tw - 18.0, 24.0);
            let tip = trf("queue.renamed", &[("name", was)]);
            ui.draw.text_elided(r, name, N11, t.text_3, Align::Left, Elide::Middle);
            let id = ui.make_id("free");
            let e = ui.interact(r, id, Sense::HOVER);
            ui.tooltip(&e, &tip, None, None);
            ui.node(id, "free", r, Role::Text, name, |n| {
                n.desc(&tip);
            });
        }
    }
    ui.pop_scope();
}
fn bytes_of(s: &Session, j: &RenderJob) -> Option<u64> {
    let q = jobs::sequence(&s.f.p, j).filter(|_| j.photos.is_none())?;
    let (a, b) = jobs::range(j, q).ok()?;
    let set = ExportSettings::from_params(&j.params).ok()?;
    Some(set.estimate(q, (q.rate.from_frame(b) - q.rate.from_frame(a)).secs()))
}
/// Free bytes where a job writes, from its last check (asking the disk is not free).
fn free_space(s: &Session, _now: f64, j: &RenderJob) -> Option<u64> {
    s.jobs.quick.get(&j.id).and_then(|q| q.2.iter().find(|f| f.kind == "space")).and_then(|f| f.limit).map(|x| x as u64)
}
fn look(t: &Theme, j: &RenderJob, st: Option<&JobStatus>) -> (&'static str, String, Color) {
    match st {
        Some(x) if x.state == JobState::Running && x.paused => ("pause", tr("queue.paused").to_string(), t.text_2),
        // (what waits in the queue while the Mac sleeps says so too)
        Some(x) if x.live() && x.held.is_some() => ("clock", x.held.map_or("", crate::kept::why).to_string(), t.text_2),
        Some(x) if x.state == JobState::Running => ("", match x.stage { Stage::Loudness => tr("queue.measuring"), Stage::Checking => tr("queue.checking"), _ => tr("queue.rendering") }.to_string(), t.text_1),
        Some(x) if x.done_with_damage() => ("warning", format!("{}  {}  ·  {}", tr("queue.done_damaged"), clock(x.elapsed), size(x.size)), t.warn),
        Some(x) if x.state == JobState::Done => ("check", format!("{}  {}  ·  {}", tr("queue.done"), clock(x.elapsed), size(x.size)), t.ok),
        Some(x) if x.state == JobState::Failed => ("error", tr("queue.failed").to_string(), t.err),
        Some(x) if x.state == JobState::Cancelled => ("", tr("queue.cancelled").to_string(), t.text_3),
        Some(_) => ("clock", tr("queue.waiting").to_string(), t.text_2),
        None if j.held => ("pause", tr("queue.held").to_string(), t.text_4),
        None => ("clock", tr("queue.waiting").to_string(), t.text_3),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What a render says of covered clips (`pn_engine::uncovered`), before it begins and in its job, is said in the language of the window, with the names of the clips and how many frames it is.
    #[test]
    fn what_is_said_of_covered_clips_has_its_words() {
        use pn_base::*;
        use pn_model::*;
        use std::sync::Arc;
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::Zh));
        let r = FrameRate::new(25, 1);
        let mut p = Project { next_id: 100, ..Default::default() };
        let info = MediaInfo { duration: Time::SECOND * 10, file_size: 9, fingerprint: 7, video: vec![VideoStream { rate: r, frames: 250, duration: Time::SECOND * 10, width: 320, height: 180, ..Default::default() }], ..Default::default() };
        let m = p.add_media(MediaItem { name: "a.mov".into(), path: "/m/a.mov".into(), info, ..Default::default() });
        let cover = Node { id: 90, kind: NodeType::Fx, fx: "mosaic".into(), label: format!("{}person:1", edit::COVER), hides: "person:1".into(), ..Default::default() };
        let c = Clip { id: 10, media: m, name: "a.mov".into(), dur: Time::SECOND * 2, src_in: Time::SECOND * 2, grade: Some(Arc::new(Grade { nodes: vec![cover], output: 90, ..Default::default() })), ..Default::default() };
        let id = p.add_sequence(Sequence { rate: r, width: 320, height: 180, video: vec![Arc::new(Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
        let looked = pn_model::looked::Looked::now(&p, p.seq(id).unwrap(), 10).map(Arc::new);
        let each = pn_engine::export::ExportSettings { mode: pn_engine::export::Mode::Individual, handles: 12, ..Default::default() };
        let said = |p: &Project, set: &pn_engine::export::ExportSettings| pn_engine::uncovered::findings(p, p.seq(id).unwrap(), set, (0, 50)).into_iter().map(|f| (finding_text(&f), warning_said(&f.message))).collect::<Vec<_>>();
        let mut all = said(&p, &Default::default());
        p.clip_mut(id, 10).unwrap().looked = looked;
        assert!(said(&p, &Default::default()).is_empty());
        all.extend(said(&p, &each));
        all.extend(said(&p, &pn_engine::export::ExportSettings { bypass_grades: true, ..Default::default() }));
        p.clip_mut(id, 10).unwrap().src_in = r.from_frame(60);
        all.extend(said(&p, &Default::default()));
        p.clip_mut(id, 10).unwrap().src_in = r.from_frame(50);
        Arc::make_mut(p.clip_mut(id, 10).unwrap().grade.as_mut().unwrap()).nodes[0].enabled = false;
        all.extend(said(&p, &Default::default()));
        assert_eq!(all.len(), 5, "{all:?}");
        for (a, b) in &all {
            assert!(a == b && a.contains("a.mov") && !a.contains("cover") && !a.contains('{'), "{a} / {b}");
        }
        assert!(all[3].0.contains(" 10 ") && all[4].0.starts_with("1 "), "{all:?}");
        pn_ui::i18n::set_thread_lang(None);
    }
    #[test]
    fn words() {
        crate::strings::register();
        assert_eq!((clock(84.2).as_str(), clock(3725.0).as_str()), ("01:24", "1:02:05"));
        let mut j = RenderJob::default();
        jobs::apply_preset(&mut j, "hdr10_4k").unwrap();
        assert!(!differs(&j));
        j.params.set_text("file_name", "x");
        assert!(!differs(&j), "the name is not the preset's");
        j.params.set_json(schemas::job(), "bitrate_mbps", &json!(40), None).unwrap();
        assert!(differs(&j));
        // what a check found, in words of the window
        let mut f = Finding::new("depth", Grade::Warning, "for agents".into());
        f.names = vec!["Rec.2100 HLG".into(), "H.264".into()];
        let t = finding_text(&f);
        assert!(t.contains("Rec.2100 HLG") && t.contains("H.264") && t.contains("10") && !t.contains("for agents"), "{t}");
        let mut f = Finding::new("two_passes", Grade::Error, "for agents".into());
        f.names = vec!["H.265 10 bit".into()];
        let t = finding_text(&f);
        assert!(t.contains("H.265 10 bit") && t.contains("two passes") && !t.contains("for agents"), "{t}");
        use pn_ui::i18n::{Lang, set_thread_lang};
        // what a mask and a guess of depth lack
        for (m, en, zh) in [("how near things are has not been guessed in {n} clips", "The depth of 1 clips", "估算深度"), ("the masks of {n} windows are not on this Mac", "The masks of 1 windows", "遮罩不在")] {
            let f = Finding { names: vec!["A001".into()], count: 1, ..Finding::new("mask", Grade::Error, m.into()) };
            for (lang, w) in [(Lang::En, en), (Lang::Zh, zh)] {
                set_thread_lang(Some(lang));
                let t = finding_text(&f);
                assert!(t.contains(w) && t.contains("A001"), "{t}");
            }
        }
        set_thread_lang(Some(Lang::En));
        // a constant rate: what it is before, what came of it, and one that was not kept
        let mut f = Finding::new("constant_rate", Grade::Info, "for agents".into());
        f.names = vec!["12 Mb/s".into()];
        let x = |least: f64, most: f64, ahead: f64| JobStatus { rate: Some(pn_media::Held { asked: 12.0, mean: 9.0, least, most, ahead }), warnings: if ahead > 0.6 { vec!["the encoder went 0.90 s over the constant rate, for agents".into()] } else { vec![] }, ..Default::default() };
        for (lang, less, cap) in [(Lang::En, "flat passages take less", "none is to take more"), (Lang::Zh, "平坦的段落会低于该码率", "任何段落都不应超过它")] {
            set_thread_lang(Some(lang));
            let t = finding_text(&f);
            assert!(t.contains("12 Mb/s") && t.contains(less) && t.contains(cap) && !t.contains("for agents"), "{t}");
            let t = tr("queue.constant").text;
            assert!(t.contains(less) && t.contains(cap), "{t}");
            let t = held(&x(2.4, 12.6, 0.3)).unwrap();
            assert!(["12 Mb/s", "2.4", "12.6"].iter().all(|w| t.contains(w)), "{t}");
            let t = doubts(&x(2.4, 19.0, 0.9));
            assert!(t.contains("19.0") && !t.contains("for agents"), "{t}");
        }
        set_thread_lang(Some(Lang::En));
        assert!(held(&JobStatus::default()).is_none() && over(&x(2.4, 12.6, 0.3)).is_none());
        // why a render failed, the same
        let t = plain("cannot create /x/a.mp4: the encoder of this Mac does not take two passes of H.265 10 bit with these settings (preparing the encoder: -17691); turn two_passes off");
        assert!(t.contains("H.265 10 bit") && !t.contains("-17691"), "{t}");
        let t = plain("the watermark /Volumes/Work/logo.png cannot be read: Permission denied (os error 13)");
        assert!(t.contains("logo.png") && !t.contains("/Volumes"), "{t}");
        assert_eq!(plain("something else"), "something else");
    }
}
