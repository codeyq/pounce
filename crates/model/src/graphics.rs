//! Drawn graphics that are compositions with published settings (title-shapes, title-callouts): what there is, by its name.

pub struct Graphic {
    /// "callout.arrow"; "shape/star": the graphic `shape` as a star.
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// Category in the library.
    pub cat: &'static str,
}
const fn g(id: &'static str, en: &'static str, zh: &'static str, cat: &'static str) -> Graphic {
    Graphic { id, en, zh, cat }
}
pub static GRAPHICS: [Graphic; 12] = [
    g("shape/rectangle", "Rectangle shape", "矩形图形", "shape"),
    g("shape/ellipse", "Ellipse shape", "椭圆图形", "shape"),
    g("shape/polygon", "Polygon shape", "多边形图形", "shape"),
    g("shape/star", "Star shape", "星形图形", "shape"),
    g("shape/line", "Line shape", "直线图形", "shape"),
    g("shape/arrow", "Arrow shape", "箭头图形", "shape"),
    g("callout.arrow", "Drawn arrow", "箭头标注", "callout"),
    g("callout.circle", "Drawn circle", "圈选标注", "callout"),
    g("callout.box", "Highlight box", "高亮框", "callout"),
    g(MAGNIFIER, "Magnifier", "放大镜", "callout"),
    g("callout.counter", "Counter", "数字计数器", "callout"),
    g("callout.progress", "Progress bar", "进度条", "callout"),
];
/// It enlarges a part of the picture of a clip, so it is an effect of it and no clip of its own.
pub const MAGNIFIER: &str = "callout.magnifier";

pub fn graphic(id: &str) -> Option<&'static Graphic> {
    GRAPHICS.iter().find(|g| g.id == id)
}
impl Graphic {
    /// Whether it comes and goes by itself (its length is fitted into its clip).
    pub fn moves(&self) -> bool {
        self.cat == "callout"
    }
}
