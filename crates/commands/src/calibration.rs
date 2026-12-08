//! The calibration of a display that goes on (hw-probe): the colour that is shown now, where, and what was read. What was read is kept with every reading, one file for each
//! calibration, beside the other things of the library; the LUT that comes of it lies with the LUTs.
use crate::*;
use pn_color::calibrate::{self as cal, Patch, Probe, Reading, Target};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const MARK: u32 = 1;
pub const EXT: &str = "pouncecalibration";
/// How large a kept one may be.
const MOST: u64 = 16 << 20;
/// Where colours are shown.
pub const SURFACES: [&str; 2] = ["viewer", "feed"];

/// As it lies in its file.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub pounce_calibration: u32,
    #[serde(skip)]
    pub name: String,
    /// The space that the display is to be: the output of the project that it was begun in.
    pub space: String,
    pub set: String,
    /// Seconds since 1970.
    pub begun: i64,
    pub readings: Vec<Reading>,
    /// The LUT, its points a side, and the light of white (cd/m²) and of black (X, Y, Z) that it makes.
    pub lut: String,
    pub points: u32,
    pub white: f64,
    pub black: cal::Light,
    /// What was read with the LUT in place.
    pub checked: Vec<Reading>,
    /// The person at this Mac has begun it, or looks through its LUT: nobody else changes it.
    pub theirs: bool,
    /// The file that is its LUT's, also where that is not made yet (it was begun anew).
    pub own: String,
}
impl Kept {
    pub fn target(&self) -> Result<Target> {
        Ok(Target::new(Target::space(&self.space)?, self.white, self.black))
    }
    /// What the display was without the LUT, against its own white.
    pub fn before(&self) -> Option<cal::Summary> {
        let at = |c| cal::mean(&self.readings, [c; 3]);
        cal::summary(&Target::new(Target::space(&self.space).ok()?, at(1.0)?[1].max(1e-3), at(0.0).unwrap_or_default()), &self.readings)
    }
    /// What it is with the LUT.
    pub fn after(&self) -> Option<cal::Summary> {
        cal::summary(&self.target().ok().filter(|t| t.white > 0.0)?, &self.checked)
    }
    /// The colours that are measured first, or those that the LUT is looked at with.
    pub fn patches(&self, check: bool) -> Vec<Patch> {
        if check { Target::space(&self.space).map(|s| cal::checks(s.space)).unwrap_or_default() } else { cal::patches(&self.set) }
    }
    fn file(&self) -> Result<PathBuf> {
        file_of(&self.name)
    }
    pub fn save(&self) -> Result<()> {
        std::fs::create_dir_all(folder())?;
        pn_base::output::write_own(&self.file()?, &serde_json::to_vec(self)?, pn_base::output::Taken::Replace)?;
        Ok(())
    }
}
pub fn folder() -> PathBuf {
    support_dir().join("Calibrations")
}
/// Where LUTs of displays lie.
pub fn luts() -> PathBuf {
    support_dir().join("LUTs").join("Displays")
}
pub fn file_of(name: &str) -> Result<PathBuf> {
    pn_base::one_part("name", name.trim())?;
    ensure!(name.trim().chars().count() <= 60, "the name of a calibration has up to 60 letters");
    Ok(folder().join(format!("{}.{EXT}", name.trim())))
}
pub fn get(name: &str) -> Result<Kept> {
    let f = file_of(name)?;
    ensure!(f.is_file(), "no calibration is called '{name}'; device(op=calibrate, action=list) says which there are");
    let b = pn_base::bounded::read(&f, MOST).with_context(|| format!("{} cannot be read", f.display()))?;
    let k: Kept = serde_json::from_slice(&b).with_context(|| format!("{} is no calibration", f.display()))?;
    ensure!(k.pounce_calibration == MARK && cal::SETS.contains(&&*k.set), "{} is no calibration that this Pounce reads", f.display());
    Ok(Kept { name: name.trim().into(), ..k })
}
/// Every one that is kept, by name.
pub fn all() -> Vec<Kept> {
    let mut v: Vec<Kept> = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == EXT)).filter_map(|f| get(file_stem(&f.to_string_lossy())).ok()).collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}
/// One goes out of the list; its file stays in the folder Removed.
pub fn remove(name: &str) -> Result<()> {
    let f = file_of(name)?;
    ensure!(f.is_file(), "no calibration is called '{name}'");
    let to = folder().join("Removed").join(f.file_name().unwrap_or_default());
    std::fs::create_dir_all(folder().join("Removed"))?;
    if std::fs::symlink_metadata(&to).is_ok() {
        sys::rename_new(&to, &pn_engine::job::free_path(&to))?
    }
    sys::rename_new(&f, &to)?;
    Ok(())
}
/// What was read is kept as it is, out of the list: in the folder Removed.
pub fn aside(k: &Kept) -> Result<()> {
    let d = folder().join("Removed");
    std::fs::create_dir_all(&d)?;
    pn_base::output::write_own(&d.join(format!("{}.{EXT}", k.name)), &serde_json::to_vec(k)?, pn_base::output::Taken::Number)?;
    Ok(())
}
/// One that goes on.
#[derive(Clone, Debug)]
pub struct Now {
    pub kept: Kept,
    /// Where its colours are shown, and how much of the picture they fill (from 0 to 1).
    pub surface: String,
    pub area: f64,
    /// The LUT is being looked at; else the display is being measured.
    pub check: bool,
    pub at: usize,
    /// Its colours, and which of them were read.
    pub patches: Arc<Vec<Patch>>,
    pub read: Vec<bool>,
}
impl Now {
    pub fn new(kept: Kept, surface: &str, area: f64) -> Now {
        let check = !kept.lut.is_empty();
        let mut n = Now { kept, surface: surface.into(), area, check, at: 0, patches: Arc::default(), read: vec![] };
        n.begin(check);
        n
    }
    /// The display is measured, or the LUT is looked at: from the first colour that was not read.
    pub fn begin(&mut self, check: bool) {
        (self.check, self.at, self.patches) = (check, 0, Arc::new(self.kept.patches(check)));
        self.read = vec![false; self.patches.len()];
        let all = if check { self.kept.checked.clone() } else { self.kept.readings.clone() };
        all.iter().for_each(|r| self.mark(r));
        self.next()
    }
    /// A reading is of the colour that is the nearest to it.
    fn mark(&mut self, r: &Reading) {
        let d = |p: &Patch| (0..3).map(|i| (p.code[i] - r.code[i]).abs()).fold(0.0, f64::max);
        let i = (0..self.patches.len()).min_by(|a, b| d(&self.patches[*a]).total_cmp(&d(&self.patches[*b])));
        if let Some(i) = i.filter(|i| d(&self.patches[*i]) <= cal::NEAR) {
            self.read[i] = true
        }
    }
    pub fn left(&self) -> usize {
        self.read.iter().filter(|r| !**r).count()
    }
    /// The next one that was not read, behind this one or from the beginning; this one when all were.
    pub fn next(&mut self) {
        let n = self.read.len().max(1);
        if let Some(i) = (0..n).map(|k| (self.at + k) % n).find(|i| self.read.get(*i) == Some(&false)) {
            self.at = i
        }
    }
    pub fn put(&mut self, r: Reading) {
        let v = if self.check { &mut self.kept.checked } else { &mut self.kept.readings };
        v.retain(|x| !cal::near(x.code, r.code, 1e-6));
        v.push(r);
        self.mark(&r)
    }
}
/// What a display shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub code: [f64; 3],
    pub space: String,
    pub area: f64,
    /// The LUT that is looked at.
    pub lut: Option<String>,
}
#[derive(Default)]
pub struct Calibrations {
    now: Mutex<Option<Now>>,
    /// A probe that stands in for one (tests): nothing is looked for at this Mac.
    probe: Mutex<Option<Box<dyn Probe>>>,
    told: RwLock<Vec<Box<dyn Fn() + Send + Sync>>>,
}
impl Calibrations {
    pub fn now(&self) -> Option<Now> {
        self.now.lock().clone()
    }
    pub fn set(&self, n: Option<Now>) {
        *self.now.lock() = n;
        self.told.read().iter().for_each(|f| f())
    }
    /// What a surface shows in place of its picture.
    pub fn shown(&self, surface: &str) -> Option<Shown> {
        let g = self.now.lock();
        let n = g.as_ref().filter(|n| n.surface == surface)?;
        Some(Shown { code: n.patches.get(n.at)?.code, space: n.kept.space.clone(), area: n.area, lut: n.check.then(|| n.kept.lut.clone()) })
    }
    /// Whoever shows it is told when it is another.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        self.told.write().push(Box::new(f))
    }
    pub fn stand_in(&self, p: Box<dyn Probe>) {
        *self.probe.lock() = Some(p)
    }
    /// The probe that readings come from by themselves, where there is one.
    pub(crate) fn with_probe<R>(&self, f: impl FnOnce(&mut dyn Probe) -> Result<R>) -> Result<R> {
        match self.probe.lock().as_mut() {
            Some(p) => f(p.as_mut()),
            None => bail!("no probe is read by Pounce itself: each speaks the language of its maker. Type what yours says of the colour that is shown (action=read, xyz), or read the file of its program (action=read, readings)"),
        }
    }
}
pub(crate) fn fresh(name: &str, space: &str, set: &str) -> Kept {
    let begun = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    Kept { pounce_calibration: MARK, name: name.trim().into(), space: space.into(), set: set.into(), begun, ..Default::default() }
}
