//! Why pictures of a render were encoded although its job copies what is untouched (`passthrough`, 直通未改动的画面), in the words of the window. The engine
//! says it among the warnings of the job as "not taken over: …" (`pn_engine::export::through`); its sentences are these.
use crate::said::Line;

const SAID: &str = "not taken over: ";
/// In the order in which they are looked for: of two that begin alike the longer first.
pub(crate) const WHY: &[Line] = &[
    // of the whole render
    ("the movie has another frame rate than the timeline", "The movie has another frame rate than the timeline", "影片的帧率与时间线不同"),
    ("the movie has another size than the timeline", "The movie has another size than the timeline", "影片的尺寸与时间线不同"),
    ("proxies are used", "Proxies are used", "使用了代理"),
    ("the timeline has both eyes", "The timeline has both eyes", "时间线有双眼画面"),
    ("a matte is written", "A matte is written", "写入的是遮罩"),
    ("texts or a watermark are written over the pictures", "Texts or a watermark are written over the pictures", "画面上叠加了文字或水印"),
    ("the timeline has a grade", "The timeline has a grade", "时间线有调色"),
    ("the timeline has effects or a sizing of its own", "The timeline has effects or a sizing of its own", "时间线有自己的效果或尺寸调整"),
    ("the movie says other colours of itself than those it is made in", "The movie is tagged with other colours than it is made in", "影片标记的色彩与制作所用的不同"),
    ("a setting of the movie is not known to leave its pictures as they are", "A setting of the movie may change its pictures", "影片的某项设置可能改变画面"),
    ("nowhere is one recording all that is seen, with nothing done to it", "Nowhere is one recording seen alone and untouched", "没有任何一处只显示一段未改动的录制画面"),
    // of a recording
    ("{}: its pictures are turned, cropped, of fields or of two eyes", "{0}: its pictures are turned, cropped, interlaced or of two eyes", "{0}：画面经过旋转或裁切，或是隔行、双眼画面"),
    ("{}: its coding changes inside of it", "{0}: its coding changes inside of it", "{0}：编码在文件中途改变"),
    ("{}: its pictures lie in it in another form than in a MOV or MP4", "{0}: its pictures are stored otherwise than in a MOV or MP4", "{0}：画面的存储方式不同于 MOV 或 MP4"),
    ("{}: it has alpha", "{0}: it has alpha", "{0}：带有 Alpha 通道"),
    ("{}: its pictures come at irregular times", "{0}: its pictures come at irregular times", "{0}：帧的间隔不均匀"),
    ("{}: no picture", "{0}: it has no picture", "{0}：没有画面"),
    ("{}: {} of {} bits {} is not written by Pounce", "{0}: {1} of {2} bits {3} is not written by Pounce", "{0}：Pounce 不写入 {2} 位 {3} 的 {1}"),
    ("{}: its codec is another than that of the movie", "{0}: its codec is another than that of the movie", "{0}：编码格式与影片不同"),
    ("{}: its size is another than that of the movie", "{0}: its size is another than that of the movie", "{0}：尺寸与影片不同"),
    ("{}: its frame rate is another than that of the movie", "{0}: its frame rate is another than that of the movie", "{0}：帧率与影片不同"),
    ("{}: its pixels have another shape than those of the movie", "{0}: its pixels have another shape than those of the movie", "{0}：像素宽高比与影片不同"),
    ("{}: its colours are tagged {}/{}/{}, those of the movie {}/{}/{}", "{0}: its colours are tagged {1}/{2}/{3}, those of the movie {4}/{5}/{6}", "{0}：色彩标记为 {1}/{2}/{3}，影片为 {4}/{5}/{6}"),
    ("{}: its range is another than that of the movie", "{0}: its range is another than that of the movie", "{0}：范围与影片不同"),
    ("{}: it has no metadata of Dolby Vision 8.4", "{0}: it has no metadata of Dolby Vision 8.4", "{0}：没有杜比视界 8.4 元数据"),
    ("{}: its pictures are not those of the timeline one by one", "{0}: its pictures are not those of the timeline one by one", "{0}：画面与时间线并非逐帧对应"),
    // of its pictures, as they were looked at
    ("{}: a picture of it is damaged (frame {})", "{0}: a picture of it is damaged (frame {1})", "{0}：有一帧已损坏（第 {1} 帧）"),
    ("{}: a picture of it cannot be decoded: {} (frame {})", "{0}: a picture of it cannot be decoded (frame {2})", "{0}：有一帧无法解码（第 {2} 帧）"),
    ("{}: a picture of it cannot be decoded (frame {})", "{0}: a picture of it cannot be decoded (frame {1})", "{0}：有一帧无法解码（第 {1} 帧）"),
    ("{}: it holds light beyond the video range, which the movie cuts off (excursions keeps it) (frame {})", "{0}: it holds light beyond the video range, which the movie cuts off; Keep sub-black and super-white keeps it (frame {1})", "{0}：亮度超出视频范围，影片会将其切除，“保留超黑超白”可保留（第 {1} 帧）"),
    ("{}: its pictures are stored in a way that cannot be compared (frame {})", "{0}: its pictures are stored in a way that cannot be compared (frame {1})", "{0}：画面的存储方式无法比较（第 {1} 帧）"),
    ("{}: a picture of it cannot be rendered as it is (frame {})", "{0}: a picture of it cannot be rendered as it is (frame {1})", "{0}：有一帧无法按原样渲染（第 {1} 帧）"),
    ("{}: what is seen of it at frame {} is not what it holds (frame {})", "{0}: what is seen at frame {1} is not what it holds", "{0}：第 {1} 帧显示的不是其原有内容"),
    // of its groups of pictures
    (
        "{}: no group of its pictures that begins anew lies whole inside of the cut at frame {} (its groups are open, and a stream of H.264 begins only with an IDR)",
        "{0}: no group of its pictures that begins anew lies whole inside the cut at frame {1}: its groups are open, and H.264 begins only with an IDR",
        "{0}：第 {1} 帧的剪切之内没有完整且可独立开始的画面组：其画面组是开放的，而 H.264 只能从 IDR 开始",
    ),
    (
        "{}: no group of its pictures that begins anew lies whole inside of the cut at frame {} (its first picture is an I picture that is no IDR, and a stream of H.264 begins only with an IDR)",
        "{0}: no group of its pictures that begins anew lies whole inside the cut at frame {1}: its first picture is an I picture that is no IDR, and H.264 begins only with an IDR",
        "{0}：第 {1} 帧的剪切之内没有完整且可独立开始的画面组：其第一帧是 I 帧而非 IDR，而 H.264 只能从 IDR 开始",
    ),
    ("{}: no group of its pictures that begins anew lies whole inside of the cut at frame {}", "{0}: no group of its pictures that begins anew lies whole inside the cut at frame {1}", "{0}：第 {1} 帧的剪切之内没有完整且可独立开始的画面组"),
    ("frame {}: its group of pictures does not begin anew, and pictures of the same coding lie right before it", "Frame {0}: its group of pictures does not begin anew, and pictures of the same coding lie right before it", "第 {0} 帧：其画面组不能独立开始，且紧邻其前的是同一编码的画面"),
    ("{}: frames {} to {} begin with an I picture that is no IDR, and a stream of H.264 begins only with an IDR", "{0}: frames {1} to {2} begin with an I picture that is no IDR, and H.264 begins only with an IDR", "{0}：第 {1} 至 {2} 帧以非 IDR 的 I 帧开始，而 H.264 只能从 IDR 开始"),
];
/// A warning of a job in the words of the window, where it says why pictures were not copied; any other one as it is.
pub fn said(w: &str) -> String {
    let Some(why) = w.strip_prefix(SAID) else { return w.into() };
    let why = crate::said::find(WHY, why, str::to_string).unwrap_or_else(|| why.to_string());
    pn_ui::i18n::trf("queue.not_taken", &[("why", &why)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::i18n::{Lang, set_thread_lang};
    /// Every sentence of the engine that says why pictures were not copied is said in the window's words (the sources of `export::through` and of the reader of
    /// recordings are read), and none of these lines is hidden behind one before it.
    #[test]
    fn every_reason_of_a_copy_has_its_words() {
        crate::strings::register();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut said: Vec<String> = vec![];
        for f in ["engine/src/export/through.rs", "media/src/imp/write/through.rs"] {
            let src = std::fs::read_to_string(root.join(f)).unwrap();
            // sentences in quotation marks that begin as a reason does, what is filled in as {}
            for s in src.split('"').skip(1).step_by(2) {
                let s = s.replace("{name}", "{}").replace("{e:#}", "{}").replace("{w}", "{}").replace("{e}", "{}").replace("{frame}", "{}").replace("{open}", "");
                if ["its ", "it ", "the movie", "the timeline", "proxies", "a matte", "texts or", "a setting", "nowhere", "a picture", "what is seen", "frame {}:", "{}: ", "no picture", "{} of {} bits"].iter().any(|b| s.starts_with(b)) && s.len() > 8 {
                    said.push(s)
                }
            }
        }
        assert!(said.len() > 30, "{said:?}");
        let mut bad = vec![];
        for s in said.iter().filter(|s| !["{}: {} (frame {})", "a picture is not seen"].contains(&s.as_str())) {
            // whole, behind the name of a recording, or of a picture of it (what is filled in: a name, numbers)
            let text = s.replace("{}", "7");
            let found = [text.clone(), format!("7: {text}"), format!("7: {text} (frame 7)")].iter().any(|t| WHY.iter().any(|l| crate::said::parts(l.0, t).is_some()));
            if !found {
                bad.push(s.clone())
            }
        }
        set_thread_lang(Some(Lang::Zh));
        // in the order in which they are looked for, each finds itself
        for (p, _, zh) in WHY {
            let n = p.matches("{}").count();
            let words: Vec<String> = (0..n).map(|i| format!("Q{i}")).collect();
            let s = p.split("{}").enumerate().map(|(i, b)| if i < n { format!("{b}Q{i}") } else { b.to_string() }).collect::<String>();
            if crate::said::find(WHY, &s, str::to_string).as_deref() != Some(&*crate::said::fill(zh, &words)) {
                bad.push(format!("hidden: {p}"))
            }
        }
        let zh = super::said("not taken over: 0.mp4: frames 0 to 34 begin with an I picture that is no IDR, and a stream of H.264 begins only with an IDR");
        set_thread_lang(None);
        assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
        assert_eq!(zh, "未直通：0.mp4：第 0 至 34 帧以非 IDR 的 I 帧开始，而 H.264 只能从 IDR 开始");
    }
}
