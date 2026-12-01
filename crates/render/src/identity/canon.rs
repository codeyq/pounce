//! Any serialisable value as bytes that differ when the value differs: every field of every structure by name, floats by their bits. A field that
//! is added to a structure is in it without anybody having to remember.
use serde::ser::*;

pub(super) struct Canon<'a>(pub &'a mut Vec<u8>);
#[derive(Debug)]
pub(super) struct Failed(String);
impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Failed {}
impl Error for Failed {
    fn custom<T: std::fmt::Display>(m: T) -> Failed {
        Failed(m.to_string())
    }
}
/// What cannot be serialised is written as its error: it still differs from everything else.
pub(super) fn write<T: Serialize + ?Sized>(out: &mut Vec<u8>, v: &T) {
    if let Err(e) = v.serialize(Canon(out)) {
        Canon(out).tag(255).text(&e.0)
    }
}
impl Canon<'_> {
    fn tag(&mut self, t: u8) -> &mut Self {
        self.0.push(t);
        self
    }
    pub fn num(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes())
    }
    pub fn text(&mut self, s: &str) {
        self.num(s.len() as u64);
        self.0.extend_from_slice(s.as_bytes())
    }
    fn sub(&mut self) -> Canon<'_> {
        Canon(self.0)
    }
}
type Done = Result<(), Failed>;
macro_rules! plain {
    ($($f:ident $t:ty, $n:literal;)*) => { $(fn $f(mut self, v: $t) -> Done { self.tag($n).num(v as u64); Ok(()) })* };
}
impl<'a> Serializer for Canon<'a> {
    type Ok = ();
    type Error = Failed;
    type SerializeSeq = Many<'a>;
    type SerializeTuple = Many<'a>;
    type SerializeTupleStruct = Many<'a>;
    type SerializeTupleVariant = Many<'a>;
    type SerializeMap = Many<'a>;
    type SerializeStruct = Many<'a>;
    type SerializeStructVariant = Many<'a>;
    plain! {
        serialize_bool bool, 1; serialize_i8 i8, 2; serialize_i16 i16, 2; serialize_i32 i32, 2; serialize_i64 i64, 2;
        serialize_u8 u8, 3; serialize_u16 u16, 3; serialize_u32 u32, 3; serialize_u64 u64, 3; serialize_char char, 4;
    }
    fn serialize_f32(mut self, v: f32) -> Done {
        self.tag(5).num(v.to_bits() as u64);
        Ok(())
    }
    fn serialize_f64(mut self, v: f64) -> Done {
        self.tag(6).num(v.to_bits());
        Ok(())
    }
    fn serialize_str(mut self, v: &str) -> Done {
        self.tag(7).text(v);
        Ok(())
    }
    fn serialize_bytes(mut self, v: &[u8]) -> Done {
        self.tag(8).num(v.len() as u64);
        self.0.extend_from_slice(v);
        Ok(())
    }
    fn serialize_none(mut self) -> Done {
        self.tag(9);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(mut self, v: &T) -> Done {
        self.tag(10);
        v.serialize(self)
    }
    fn serialize_unit(mut self) -> Done {
        self.tag(11);
        Ok(())
    }
    fn serialize_unit_struct(mut self, n: &'static str) -> Done {
        self.tag(12).text(n);
        Ok(())
    }
    fn serialize_unit_variant(mut self, n: &'static str, _: u32, v: &'static str) -> Done {
        self.tag(13).text(n);
        self.text(v);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> Done {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(mut self, _: &'static str, _: u32, n: &'static str, v: &T) -> Done {
        self.tag(14).text(n);
        v.serialize(self)
    }
    fn serialize_seq(mut self, _: Option<usize>) -> Result<Many<'a>, Failed> {
        self.tag(15);
        Ok(Many(self.0))
    }
    fn serialize_tuple(mut self, _: usize) -> Result<Many<'a>, Failed> {
        self.tag(16);
        Ok(Many(self.0))
    }
    fn serialize_tuple_struct(mut self, n: &'static str, _: usize) -> Result<Many<'a>, Failed> {
        self.tag(17).text(n);
        Ok(Many(self.0))
    }
    fn serialize_tuple_variant(mut self, _: &'static str, _: u32, n: &'static str, _: usize) -> Result<Many<'a>, Failed> {
        self.tag(18).text(n);
        Ok(Many(self.0))
    }
    fn serialize_map(mut self, _: Option<usize>) -> Result<Many<'a>, Failed> {
        self.tag(19);
        Ok(Many(self.0))
    }
    fn serialize_struct(mut self, n: &'static str, _: usize) -> Result<Many<'a>, Failed> {
        self.tag(20).text(n);
        Ok(Many(self.0))
    }
    fn serialize_struct_variant(mut self, _: &'static str, _: u32, n: &'static str, _: usize) -> Result<Many<'a>, Failed> {
        self.tag(21).text(n);
        Ok(Many(self.0))
    }
}
/// Elements, each after a mark; an end mark after the last, so that no list can be read as another.
pub(super) struct Many<'a>(&'a mut Vec<u8>);
impl Many<'_> {
    fn one<T: Serialize + ?Sized>(&mut self, name: &str, v: &T) -> Done {
        let mut c = Canon(self.0);
        c.tag(22).text(name);
        v.serialize(c.sub())
    }
    fn close(self) -> Done {
        self.0.push(23);
        Ok(())
    }
}
macro_rules! lists {
    ($($t:ident $f:ident;)*) => { $(impl $t for Many<'_> {
        type Ok = ();
        type Error = Failed;
        fn $f<T: Serialize + ?Sized>(&mut self, v: &T) -> Done { self.one("", v) }
        fn end(self) -> Done { self.close() }
    })* };
}
lists! { SerializeSeq serialize_element; SerializeTuple serialize_element; SerializeTupleStruct serialize_field; SerializeTupleVariant serialize_field; }
macro_rules! fields {
    ($($t:ident)*) => { $(impl $t for Many<'_> {
        type Ok = ();
        type Error = Failed;
        fn serialize_field<T: Serialize + ?Sized>(&mut self, n: &'static str, v: &T) -> Done { self.one(n, v) }
        fn end(self) -> Done { self.close() }
    })* };
}
fields! { SerializeStruct SerializeStructVariant }
impl SerializeMap for Many<'_> {
    type Ok = ();
    type Error = Failed;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Done {
        self.one("", k)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Done {
        v.serialize(Canon(self.0))
    }
    fn end(self) -> Done {
        self.close()
    }
}
