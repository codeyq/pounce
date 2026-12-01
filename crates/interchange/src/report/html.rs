//! A list as a page of its own: nothing is loaded from elsewhere, it prints well.
use super::Table;
use pn_base::base64_encode;

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
pub(super) fn write(t: &Table, zh: bool) -> String {
    let mut o = format!(
        "<!doctype html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title>\n<style>\n\
         :root{{color-scheme:light dark}}body{{font:13px/1.45 -apple-system,BlinkMacSystemFont,\"PingFang SC\",sans-serif;margin:24px;color:CanvasText;background:Canvas}}\
         h1{{font-size:20px;margin:0 0 4px}}p{{margin:0 0 12px;opacity:.7}}table{{border-collapse:collapse;width:100%}}\
         th,td{{text-align:left;vertical-align:top;padding:4px 8px;border-bottom:1px solid color-mix(in srgb,CanvasText 18%,transparent)}}\
         th{{position:sticky;top:0;background:Canvas;font-weight:600}}.r{{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}}\
         td{{white-space:pre-wrap;overflow-wrap:anywhere}}img{{display:block;width:160px;height:auto}}\
         @media print{{body{{margin:0}}tr{{break-inside:avoid}}th{{position:static}}}}\n</style></head><body>\n<h1>{}</h1>\n",
        if zh { "zh" } else { "en" },
        esc(&t.title),
        esc(&t.title)
    );
    for a in &t.about {
        o += &format!("<p>{}</p>\n", esc(a));
    }
    let pictures = t.pictures.iter().any(Option::is_some);
    o += "<table><thead><tr>";
    if pictures {
        o += if zh { "<th>画面</th>" } else { "<th>Picture</th>" };
    }
    for c in &t.columns {
        o += &format!("<th{}>{}</th>", if c.right { " class=\"r\"" } else { "" }, esc(if zh { c.zh } else { c.en }));
    }
    o += "</tr></thead><tbody>\n";
    for (i, r) in t.rows.iter().enumerate() {
        o += "<tr>";
        if pictures {
            o += &match t.pictures.get(i).and_then(Option::as_ref) {
                Some(p) => format!("<td><img alt=\"\" width=\"{}\" height=\"{}\" src=\"data:image/jpeg;base64,{}\"></td>", p.width, p.height, base64_encode(&p.jpeg)),
                None => "<td></td>".into(),
            };
        }
        for (c, x) in t.columns.iter().zip(r) {
            o += &format!("<td{}>{}</td>", if c.right { " class=\"r\"" } else { "" }, esc(x));
        }
        o += "</tr>\n";
    }
    o + "</tbody></table>\n</body></html>\n"
}
