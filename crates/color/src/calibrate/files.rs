//! Readings of measuring programs as files: CGATS.17 (ANSI CGATS.17, ISO 28178: keywords, `BEGIN_DATA_FORMAT` with the names of the columns, `BEGIN_DATA` with the rows), and tables
//! (comma, semicolon or tab) with the names of their columns in the first line. Columns: red, green and blue of the code; X, Y and Z in cd/m², or Y and the chromaticity x, y.
use super::*;

/// How large a file may be, and how many colours it may have.
pub const MOST: u64 = 4 << 20;
const ROWS: usize = 20_000;

/// What the columns of a file are.
#[derive(Copy, Clone, PartialEq, Debug)]
enum Col {
    R,
    G,
    B,
    X,
    Y,
    Z,
    Cx,
    Cy,
}
/// A column by its name. `x`, `y` (small) are the chromaticity, `X`, `Y`, `Z` the light.
fn column(name: &str) -> Option<Col> {
    let n = name.trim().trim_matches('"').trim();
    Some(match n {
        "X" => Col::X,
        "Y" | "L" => Col::Y,
        "Z" => Col::Z,
        "x" => Col::Cx,
        "y" => Col::Cy,
        _ => match &*n.to_ascii_lowercase().replace([' ', '-', '.'], "_") {
            "r" | "red" | "rgb_r" => Col::R,
            "g" | "green" | "rgb_g" => Col::G,
            "b" | "blue" | "rgb_b" => Col::B,
            "xyz_x" => Col::X,
            "xyz_y" | "xyy_capy" | "luminance" | "y_cd_m2" | "y_(cd/m2)" | "y_(cd/m²)" | "cd/m2" | "cd/m²" | "nits" => Col::Y,
            "xyz_z" => Col::Z,
            "xyy_x" | "cie_x" => Col::Cx,
            "xyy_y" | "cie_y" => Col::Cy,
            _ => return None,
        },
    })
}
/// Words of a line: at spaces, or at a sign; in quotation marks they are one.
fn words(l: &str, at: Option<char>) -> Vec<String> {
    let mut v = vec![];
    let (mut w, mut quoted, mut any) = (String::new(), false, false);
    for c in l.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true
            }
            c if !quoted && at.map_or(c.is_whitespace(), |a| a == c) => {
                if any || at.is_some() {
                    v.push(std::mem::take(&mut w).trim().to_string())
                }
                any = false
            }
            c => {
                w.push(c);
                any |= !c.is_whitespace()
            }
        }
    }
    if any || at.is_some() {
        v.push(w.trim().to_string())
    }
    v
}
/// The readings of a file.
pub fn parse(text: &str) -> Result<Vec<Reading>> {
    let text = text.trim_start_matches('\u{feff}');
    if text.lines().any(|l| l.trim() == "BEGIN_DATA_FORMAT") { cgats(text) } else { table(text) }
}
fn cgats(text: &str) -> Result<Vec<Reading>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let (mut cols, mut rows) = (vec![], vec![]);
    let (mut share, mut white) = (false, None);
    // (a file can hold several tables: the first is the readings)
    while let Some(l) = lines.next() {
        match l {
            "BEGIN_DATA_FORMAT" => cols = lines.by_ref().take_while(|l| *l != "END_DATA_FORMAT").flat_map(|l| words(l, None)).collect(),
            "BEGIN_DATA" => {
                rows = lines.by_ref().take_while(|l| *l != "END_DATA").take(ROWS + 1).map(|l| words(l, None)).collect();
                break;
            }
            _ => {
                let w = words(l, None);
                match w.first().map(String::as_str) {
                    Some("NORMALIZED_TO_Y_100") => share = w.get(1).is_some_and(|x| x == "YES"),
                    Some("LUMINANCE_XYZ_CDM2") => white = w.get(1).and_then(|x| x.split_whitespace().nth(1)?.parse::<f64>().ok()),
                    _ => {}
                }
            }
        }
    }
    let mut v = read(&cols, &rows)?;
    if share {
        // light as hundredths of that of white, which stands in the head of the file
        let w = white.filter(|w| *w > 0.0).context("the light in this file is relative to white (NORMALIZED_TO_Y_100), and it does not say how much light white is (LUMINANCE_XYZ_CDM2)")?;
        v.iter_mut().for_each(|r| r.light = r.light.map(|x| x * w / 100.0))
    }
    Ok(v)
}
fn table(text: &str) -> Result<Vec<Reading>> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(ROWS + 2).collect();
    let first = lines.first().context("the file is empty")?;
    let at = [';', '\t', ','].into_iter().find(|c| first.contains(*c));
    let mut rows: Vec<Vec<String>> = lines.iter().map(|l| words(l, at)).collect();
    // (where a semicolon stands between numbers, a comma stands inside of them)
    if at == Some(';') {
        rows.iter_mut().skip(1).flatten().for_each(|x| *x = x.replace(',', "."))
    }
    if rows[0].iter().all(|x| x.parse::<f64>().is_ok()) {
        ensure!(rows[0].len() == 6, "a table without names of its columns has six: red, green, blue, X, Y, Z. This one has {}", rows[0].len());
        return read(&["R", "G", "B", "X", "Y", "Z"].map(String::from), &rows);
    }
    let cols = rows.remove(0);
    read(&cols, &rows)
}
fn read(cols: &[String], rows: &[Vec<String>]) -> Result<Vec<Reading>> {
    let is: Vec<Option<Col>> = cols.iter().map(|c| column(c)).collect();
    let find = |c: Col| is.iter().position(|x| *x == Some(c));
    let all = |v: [Col; 3]| -> Option<[usize; 3]> { Some([find(v[0])?, find(v[1])?, find(v[2])?]) };
    let code = all([Col::R, Col::G, Col::B]).context("there are no columns R, G and B (or RGB_R, RGB_G, RGB_B) with the codes of the colours")?;
    let light = all([Col::X, Col::Y, Col::Z]);
    let yxy = all([Col::Y, Col::Cx, Col::Cy]);
    let at = light.or(yxy).context("there are no columns X, Y and Z (or XYZ_X, XYZ_Y, XYZ_Z), or Y, x and y, with the light of the colours")?;
    ensure!(!rows.is_empty(), "there are no readings in this file");
    ensure!(rows.len() <= ROWS, "there are more than {ROWS} readings in this file");
    let mut v = vec![];
    for (i, r) in rows.iter().enumerate() {
        let num = |k: usize| r.get(k).and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite()).with_context(|| format!("reading {} has no number in the column {}", i + 1, cols[k]));
        let c = [num(code[0])?, num(code[1])?, num(code[2])?];
        let l = [num(at[0])?, num(at[1])?, num(at[2])?];
        let l = if light.is_some() { l } else { from_yxy(l) };
        v.push(Reading { code: c, light: sensible(l).with_context(|| format!("reading {}", i + 1))? })
    }
    // what the codes are counted to: 1, 100 (percent), 255, 1023, 65535
    let top = v.iter().flat_map(|r| r.code).fold(0.0, f64::max);
    let low = v.iter().flat_map(|r| r.code).fold(0.0, f64::min);
    let full = [1.0, 100.0, 255.0, 1023.0, 4095.0, 65535.0].into_iter().find(|f| top <= f * 1.0001).context("codes are counted from 0 to 1, 100, 255, 1023, 4095 or 65535")?;
    ensure!(low >= 0.0 && top >= full * 0.9999, "the codes go from {low} to {top}: without white (1, 100, 255, 1023, 4095 or 65535) it cannot be told how they are counted");
    v.iter_mut().for_each(|r| r.code = r.code.map(|x| (x / full).min(1.0)));
    Ok(v)
}
/// Colours for a measuring program: CGATS.17, codes in percent.
pub fn cgats_of(p: &[Patch]) -> String {
    let mut s = String::from("CGATS.17\nORIGINATOR \"Pounce\"\nDESCRIPTOR \"Colours of a display calibration, in percent\"\nNUMBER_OF_FIELDS 5\nBEGIN_DATA_FORMAT\nSAMPLE_ID SAMPLE_NAME RGB_R RGB_G RGB_B\nEND_DATA_FORMAT\n");
    s += &format!("NUMBER_OF_SETS {}\nBEGIN_DATA\n", p.len());
    for (i, p) in p.iter().enumerate() {
        s += &format!("{} \"{}\" {:.5} {:.5} {:.5}\n", i + 1, p.name, p.code[0] * 100.0, p.code[1] * 100.0, p.code[2] * 100.0)
    }
    s + "END_DATA\n"
}
/// The same as a table, with room for what is read.
pub fn table_of(p: &[Patch]) -> String {
    let mut s = String::from("Number,Name,R,G,B,X,Y,Z\r\n");
    for (i, p) in p.iter().enumerate() {
        s += &format!("{},{},{:.6},{:.6},{:.6},,,\r\n", i + 1, p.name, p.code[0], p.code[1], p.code[2])
    }
    s
}
/// Readings of a file as a probe: it says what the file says of a code.
pub struct Read(pub Vec<Reading>);
impl Probe for Read {
    fn name(&self) -> String {
        "File".into()
    }
    fn read(&mut self, sent: [f64; 3]) -> Result<Light> {
        let d = |c: [f64; 3]| (0..3).map(|i| (c[i] - sent[i]).abs()).fold(0.0, f64::max);
        let r = self.0.iter().min_by(|a, b| d(a.code).total_cmp(&d(b.code))).filter(|r| d(r.code) <= NEAR);
        Ok(r.with_context(|| format!("the file has no reading of {}", name(sent)))?.light)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const GOOD: [Reading; 2] = [Reading { code: [1.0; 3], light: [95.0, 100.0, 109.0] }, Reading { code: [0.0, 0.5, 0.0], light: [5.0, 10.0, 2.0] }];
    fn same(a: &[Reading], b: &[Reading]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| near(x.code, y.code, 1e-6) && near(x.light, y.light, 1e-6))
    }
    #[test]
    fn files_of_all_kinds_say_the_same() {
        for t in [
            "CGATS.17\nNUMBER_OF_FIELDS 7\nBEGIN_DATA_FORMAT\nSAMPLE_ID RGB_R RGB_G RGB_B\nXYZ_X XYZ_Y XYZ_Z\nEND_DATA_FORMAT\nNUMBER_OF_SETS 2\nBEGIN_DATA\n1 100 100 100 95 100 109\n\"a b\" 0 50 0 5 10 2\nEND_DATA\n",
            "CTI3   \n\nNORMALIZED_TO_Y_100 \"YES\"\nLUMINANCE_XYZ_CDM2 \"190 200 218\"\nBEGIN_DATA_FORMAT\nRGB_R RGB_G RGB_B XYZ_X XYZ_Y XYZ_Z \nEND_DATA_FORMAT\nBEGIN_DATA\n100 100 100 47.5 50 54.5\n0 50 0 2.5 5 1\nEND_DATA\nCAL\nBEGIN_DATA_FORMAT\nRGB_I\nEND_DATA_FORMAT\nBEGIN_DATA\n0\nEND_DATA\n",
            "# a table\nName,R,G,B,X,Y,Z\n\"white, all\",255,255,255,95,100,109\ngreen,0,127.5,0,5,10,2\n",
            "R;G;B;X;Y;Z\n1023;1023;1023;95,0;100,0;109\n0;511,5;0;5;10;2\n",
            "R\tG\tB\tY\tx\ty\n1\t1\t1\t100\t0.3125\t0.3289473684\n0\t0.5\t0\t10\t0.2941176470588235\t0.5882352941176471\n",
            "1 1 1 95 100 109\n0 0.5 0 5 10 2\n",
            "\u{feff}r,g,b,X,Y,Z\r\n100,100,100,95,100,109\r\n0,50,0,5,10,2\r\n",
        ] {
            let v = parse(t).unwrap_or_else(|e| panic!("{t}: {e:#}"));
            assert!(same(&v, &GOOD), "{t}: {v:?}");
        }
    }
    #[test]
    fn what_is_no_reading_says_why() {
        for (t, says) in [
            ("", "empty"),
            ("R,G,B\n1,1,1\n", "X, Y and Z"),
            ("X,Y,Z\n1,1,1\n", "R, G and B"),
            ("R,G,B,X,Y,Z\n", "no readings"),
            ("R,G,B,X,Y,Z\n1,1,1,95,abc,109\n", "reading 1 has no number in the column Y"),
            ("R,G,B,X,Y,Z\n1,1,1,95,,109\n", "reading 1"),
            ("R,G,B,X,Y,Z\n1,1,1,95,NaN,109\n", "reading 1"),
            ("R,G,B,X,Y,Z\n1,1,1,95,-40,109\n", "from 0 to 30000"),
            ("R,G,B,X,Y,Z\n0.5,0.5,0.5,20,22,24\n", "without white"),
            ("R,G,B,X,Y,Z\n-5,1,1,20,22,24\n", "without white"),
            ("1 2 3\n", "six"),
            ("NORMALIZED_TO_Y_100 \"YES\"\nBEGIN_DATA_FORMAT\nRGB_R RGB_G RGB_B XYZ_X XYZ_Y XYZ_Z\nEND_DATA_FORMAT\nBEGIN_DATA\n100 100 100 95 100 109\nEND_DATA\n", "LUMINANCE_XYZ_CDM2"),
        ] {
            let e = format!("{:#}", parse(t).unwrap_err());
            assert!(e.contains(says), "{t}: {e}");
        }
        // (any bytes at all)
        let mut s = 7u64;
        for n in 0..3000 {
            let text: String = (0..n % 90).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1); b"BEGIN_DATA RGB_XYZ,;\t\n\"0123456789.-eE"[(s >> 33) as usize % 37] as char }).collect();
            let _ = parse(&text);
            let _ = parse(&format!("R,G,B,X,Y,Z\n{text}"));
            let _ = parse(&format!("BEGIN_DATA_FORMAT\n{text}\nEND_DATA_FORMAT\nBEGIN_DATA\n{text}"));
        }
    }
    #[test]
    fn colours_for_a_program_come_back() {
        let p = patches("quick");
        let t = table_of(&p).lines().enumerate().map(|(i, l)| if i == 0 { l.to_string() + "\n" } else { format!("{}10,20,30\n", l.trim_end_matches(",,,").to_string() + ",") }).collect::<String>();
        let v = parse(&t).unwrap();
        assert!(v.len() == p.len() && v.iter().zip(&p).all(|(a, b)| near(a.code, b.code, 1e-6) && a.light == [10.0, 20.0, 30.0]));
        let c = cgats_of(&p);
        assert!(c.contains("\"Grey 50 %\" 50.00000 50.00000 50.00000") && c.contains(&format!("NUMBER_OF_SETS {}", p.len())));
        let mut r = Read(v);
        assert_eq!(r.read([0.5004, 0.5, 0.4996]).unwrap(), [10.0, 20.0, 30.0]);
        assert!(r.read([0.123, 0.5, 0.5]).unwrap_err().to_string().contains("no reading"));
    }
}
