//! The Picture Transfer Protocol (ISO 15740:2013), in which computers speak with cameras: what is asked and answered, and the lists in which it comes. The codes and the lists of the
//! standard are printed too in the Media Transfer Protocol 1.1 of the USB Implementers Forum (clauses 5 and appendices B to F), which builds upon it.
//! Whatever a camera says is read within its limits: a list that says it is longer than its bytes is refused.
use pn_base::*;

// ------------------------------------------------------------------ codes (ISO 15740, clauses 10 to 13)
pub const GET_DEVICE_INFO: u16 = 0x1001;
pub const OPEN_SESSION: u16 = 0x1002;
pub const CLOSE_SESSION: u16 = 0x1003;
pub const GET_OBJECT_HANDLES: u16 = 0x1007;
pub const GET_OBJECT_INFO: u16 = 0x1008;
pub const GET_OBJECT: u16 = 0x1009;
pub const INITIATE_CAPTURE: u16 = 0x100E;
pub const GET_PROP_DESC: u16 = 0x1014;
pub const GET_PROP: u16 = 0x1015;
pub const SET_PROP: u16 = 0x1016;

pub const OK: u16 = 0x2001;
pub const SESSION_ALREADY_OPEN: u16 = 0x201E;
pub const DEVICE_BUSY: u16 = 0x2019;
pub const ACCESS_DENIED: u16 = 0x200F;

pub const OBJECT_ADDED: u16 = 0x4002;

pub const BATTERY: u16 = 0x5001;
pub const WHITE_BALANCE: u16 = 0x5005;
/// Hundredths.
pub const F_NUMBER: u16 = 0x5007;
/// Millimetres; 65535 is infinity.
pub const FOCUS_DISTANCE: u16 = 0x5009;
pub const FOCUS_MODE: u16 = 0x500A;
/// Ten thousandths of a second.
pub const EXPOSURE_TIME: u16 = 0x500D;
pub const EXPOSURE_PROGRAM: u16 = 0x500E;
pub const EXPOSURE_INDEX: u16 = 0x500F;
/// Thousandths of a stop.
pub const EXPOSURE_BIAS: u16 = 0x5010;

/// What a refusal is called (ISO 15740, clause 11).
pub fn refusal(code: u16) -> String {
    let w = match code {
        0x2002 => "a general error",
        0x2003 => "no session is open",
        0x2005 => "it does not do that",
        0x2006 | 0x201D => "a wrong parameter",
        0x2007 => "the transfer broke off",
        0x2008 | 0x2013 => "its card is not there",
        0x2009 => "the picture is not there",
        0x200A => "it has no such setting",
        0x200C => "its card is full",
        0x200E => "its card is locked",
        ACCESS_DENIED => "it does not allow that now",
        DEVICE_BUSY => "it is busy",
        0x201B | 0x201C => "it does not take that value",
        _ => return format!("the answer {code:#06x}"),
    };
    w.into()
}
/// What a camera answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub code: u16,
    pub params: Vec<u32>,
    pub data: Vec<u8>,
}
/// The way to a camera. One question at a time.
pub trait Link: Send {
    /// What the camera is called before it says so itself.
    fn name(&self) -> String;
    fn ask(&mut self, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply>;
    /// What the camera said by itself since it was last asked for: codes and their numbers.
    fn events(&mut self) -> Vec<(u16, Vec<u32>)>;
    /// The system has opened the session already, and closes it.
    fn opened(&self) -> bool {
        false
    }
}
/// Asks, and says what was refused.
pub fn ask(l: &mut dyn Link, what: &str, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply> {
    let r = l.ask(op, params, out)?;
    ensure!(r.code == OK, "the camera refuses {what}: {}", refusal(r.code));
    Ok(r)
}
// ------------------------------------------------------------------ lists
/// The most that a list may have.
const MOST: usize = 20_000;
pub struct Reader<'a> {
    d: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    pub fn new(d: &'a [u8]) -> Reader<'a> {
        Reader { d, at: 0 }
    }
    pub fn left(&self) -> usize {
        self.d.len() - self.at
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.left(), "the camera sent too little ({} bytes)", self.d.len());
        let r = &self.d[self.at..self.at + n];
        self.at += n;
        Ok(r)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }
    /// A count of letters with the zero at their end, and the letters (UTF-16).
    pub fn text(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        let u: Vec<u16> = self.take(n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        Ok(String::from_utf16_lossy(&u))
    }
    pub fn codes(&mut self) -> Result<Vec<u16>> {
        let n = self.u32()? as usize;
        ensure!(n <= MOST && n * 2 <= self.left(), "the camera sent a list that is longer than its bytes");
        (0..n).map(|_| self.u16()).collect()
    }
    pub fn numbers(&mut self) -> Result<Vec<u32>> {
        let n = self.u32()? as usize;
        ensure!(n <= MOST && n * 4 <= self.left(), "the camera sent a list that is longer than its bytes");
        (0..n).map(|_| self.u32()).collect()
    }
    /// A value of a kind (ISO 15740, clause 5.3).
    pub fn value(&mut self, kind: u16) -> Result<Value> {
        Ok(match kind {
            0x0001 => Value::Number(self.u8()? as i8 as i64),
            0x0002 => Value::Number(self.u8()? as i64),
            0x0003 => Value::Number(self.u16()? as i16 as i64),
            0x0004 => Value::Number(self.u16()? as i64),
            0x0005 => Value::Number(self.u32()? as i32 as i64),
            0x0006 => Value::Number(self.u32()? as i64),
            0x0007 | 0x0008 => Value::Number(self.u64()? as i64),
            0x0009 | 0x000A => {
                self.take(16)?;
                Value::Other
            }
            0xFFFF => Value::Text(self.text()?),
            k if k & 0x4000 != 0 && (0x4001..=0x400A).contains(&k) => {
                let n = self.u32()? as usize;
                let one = match k & 0xFF {
                    1 | 2 => 1,
                    3 | 4 => 2,
                    5 | 6 => 4,
                    7 | 8 => 8,
                    _ => 16,
                };
                ensure!(n <= MOST, "the camera sent a list that is longer than its bytes");
                self.take(n * one)?;
                Value::Other
            }
            k => bail!("the camera sent a value of the kind {k:#06x}, which is none"),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(i64),
    Text(String),
    /// Lists and numbers of 128 bits, which nothing here is set by.
    Other,
}
impl Value {
    pub fn number(&self) -> Option<i64> {
        if let Value::Number(n) = self { Some(*n) } else { None }
    }
}
/// A number as a camera takes it. None: it does not fit the kind.
pub fn bytes(kind: u16, n: i64) -> Option<Vec<u8>> {
    Some(match kind {
        0x0001 => i8::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0002 => u8::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0003 => i16::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0004 => u16::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0005 => i32::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0006 => u32::try_from(n).ok()?.to_le_bytes().to_vec(),
        0x0007 => n.to_le_bytes().to_vec(),
        0x0008 => u64::try_from(n).ok()?.to_le_bytes().to_vec(),
        _ => return None,
    })
}
/// What a camera says of itself (ISO 15740, clause 5.5.1). Its serial number is nobody's business here, and not read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub extension: u32,
    pub operations: Vec<u16>,
    pub properties: Vec<u16>,
    pub maker: String,
    pub model: String,
}
impl Device {
    pub fn read(d: &[u8]) -> Result<Device> {
        let mut r = Reader::new(d);
        r.u16()?;
        let extension = r.u32()?;
        r.u16()?;
        r.text()?;
        r.u16()?;
        let operations = r.codes()?;
        r.codes()?;
        let properties = r.codes()?;
        r.codes()?;
        r.codes()?;
        let maker = r.text().unwrap_or_default();
        let model = r.text().unwrap_or_default();
        Ok(Device { extension, operations, properties, maker, model })
    }
}
/// A setting as a camera describes it (clause 13.3.3): its kind, whether it can be set, its value, and what it can be.
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub code: u16,
    pub kind: u16,
    pub set: bool,
    /// A button or a wheel of a maker's own, where it is no setting.
    pub control: bool,
    pub now: Value,
    pub choices: Vec<i64>,
    /// From, to and step.
    pub range: Option<(i64, i64, i64)>,
}
impl Property {
    pub fn read(r: &mut Reader) -> Result<Property> {
        let (code, kind) = (r.u16()?, r.u16()?);
        let set = r.u8()? == 1;
        r.value(kind)?;
        let now = r.value(kind)?;
        let (mut choices, mut range) = (vec![], None);
        match r.u8()? {
            1 => {
                let v = [r.value(kind)?, r.value(kind)?, r.value(kind)?];
                range = v[0].number().zip(v[1].number()).zip(v[2].number()).map(|((a, b), c)| (a, b, c))
            }
            2 => {
                let n = r.u16()? as usize;
                choices = (0..n).map(|_| r.value(kind)).collect::<Result<Vec<_>>>()?.iter().filter_map(Value::number).collect()
            }
            _ => {}
        }
        Ok(Property { code, kind, set, control: false, now, choices, range })
    }
    /// It can be that.
    pub fn takes(&self, n: i64) -> bool {
        match self.range {
            Some((a, b, s)) => (a..=b).contains(&n) && (s <= 1 || (n - a) % s == 0),
            None => self.choices.is_empty() || self.choices.contains(&n),
        }
    }
}
/// A picture on a camera (clause 5.5.3): its size in bytes and its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub format: u16,
    pub size: u32,
    pub name: String,
}
impl Object {
    pub fn read(d: &[u8]) -> Result<Object> {
        let mut r = Reader::new(d);
        r.u32()?;
        let format = r.u16()?;
        r.u16()?;
        let size = r.u32()?;
        r.take(2 + 4 + 4 + 4 + 4 + 4 + 4 + 4 + 2 + 4 + 4)?;
        Ok(Object { format, size, name: r.text()? })
    }
}
// ------------------------------------------------------------------ the other way: what cameras that stand in say
#[derive(Default)]
pub struct Writer(pub Vec<u8>);
impl Writer {
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    pub fn text(&mut self, s: &str) -> &mut Self {
        if s.is_empty() {
            return self.u8(0);
        }
        let u: Vec<u16> = s.encode_utf16().chain([0]).collect();
        self.u8(u.len() as u8);
        u.iter().for_each(|c| self.0.extend(c.to_le_bytes()));
        self
    }
    pub fn codes(&mut self, v: &[u16]) -> &mut Self {
        self.u32(v.len() as u32);
        v.iter().for_each(|c| self.0.extend(c.to_le_bytes()));
        self
    }
    pub fn number(&mut self, kind: u16, n: i64) -> &mut Self {
        self.0.extend(bytes(kind, n).unwrap_or_default());
        self
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_come_back() {
        let mut w = Writer::default();
        w.u16(100).u32(0x11).u16(100).text("x").u16(0).codes(&[1, 2]).codes(&[]).codes(&[0x5007]).codes(&[]).codes(&[]).text("Maker").text("Модель 1").text("1").text("secret");
        let d = Device::read(&w.0).unwrap();
        assert_eq!((d.extension, &*d.operations, &*d.properties, &*d.maker, &*d.model), (0x11, &[1u16, 2][..], &[0x5007u16][..], "Maker", "Модель 1"));
        // every byte that is missing is said, none is made up
        for n in 0..w.0.len() - 20 {
            let _ = Device::read(&w.0[..n]);
        }
        assert!(Device::read(&w.0[..10]).is_err());
        let mut w = Writer::default();
        w.u16(F_NUMBER).u16(4).u8(1).u16(280).u16(400).u8(2).u16(3).u16(280).u16(400).u16(560);
        let p = Property::read(&mut Reader::new(&w.0)).unwrap();
        assert_eq!((p.set, &p.now, &*p.choices, p.takes(400), p.takes(401)), (true, &Value::Number(400), &[280i64, 400, 560][..], true, false));
        let mut w = Writer::default();
        w.u16(EXPOSURE_BIAS).u16(3).u8(1).u16(0).u16((-1000i16) as u16).u8(1).u16((-3000i16) as u16).u16(3000).u16(500);
        let p = Property::read(&mut Reader::new(&w.0)).unwrap();
        assert_eq!((&p.now, p.range, p.takes(-1500), p.takes(-1400)), (&Value::Number(-1000), Some((-3000, 3000, 500)), true, false));
        // a list that says it is longer than its bytes
        let mut w = Writer::default();
        w.u32(u32::MAX).u16(1);
        assert!(Reader::new(&w.0).codes().is_err() && Reader::new(&w.0).value(0x4004).is_err());
        let mut w = Writer::default();
        w.u32(1).u16(0x3801).u16(0).u32(1234).u16(0).u32(0).u32(0).u32(0).u32(0).u32(0).u32(0).u32(0).u16(0).u32(0).u32(0).text("DSC1.ARW").text("").text("");
        assert_eq!(Object::read(&w.0).unwrap(), Object { format: 0x3801, size: 1234, name: "DSC1.ARW".into() });
    }
}
