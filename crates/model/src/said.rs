//! By what a value is known: a number of what it holds, made of the value itself, without a text or values of it. The order of fields is no part of it (a difference that is applied puts a
//! new one at the end), and what `==` of two things of one kind calls the same has the same number: 0 and -0 too.
use pn_base::hash64;
use serde::ser::{self, Serialize, Serializer};
use std::fmt;

pub fn of<T: Serialize + ?Sized>(x: &T) -> Result<u64, Fault> {
    x.serialize(Said { but: &[] })
}
/// The same of an object without these of its fields.
pub fn of_but<T: Serialize + ?Sized>(x: &T, but: &[&str]) -> Result<u64, Fault> {
    x.serialize(Said { but })
}
/// Several in their order.
pub fn together(all: impl IntoIterator<Item = u64>) -> u64 {
    all.into_iter().fold(0, |h, x| two(SEQ, h, x))
}
/// Why something cannot be said.
#[derive(Debug)]
pub struct Fault(String);
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fault {}
impl ser::Error for Fault {
    fn custom<T: fmt::Display>(m: T) -> Fault {
        Fault(m.to_string())
    }
}
// What a number is of.
const NULL: u64 = 11;
const YES: u64 = 12;
const WHOLE: u64 = 13;
const BELOW: u64 = 14;
const REAL: u64 = 15;
const TEXT: u64 = 16;
const SEQ: u64 = 17;
const LIST: u64 = 18;
const FIELD: u64 = 19;
const OBJECT: u64 = 20;
fn two(what: u64, a: u64, b: u64) -> u64 {
    let mut x = [0; 16];
    x[..8].copy_from_slice(&a.to_le_bytes());
    x[8..].copy_from_slice(&b.to_le_bytes());
    hash64(&x, what)
}
fn text(s: &str) -> u64 {
    hash64(s.as_bytes(), TEXT)
}
fn whole(n: u64) -> u64 {
    hash64(&n.to_le_bytes(), WHOLE)
}
#[derive(Copy, Clone)]
struct Said<'a> {
    but: &'a [&'a str],
}
const ALL: Said = Said { but: &[] };
/// A list, or what a variant of that name has.
struct List {
    h: u64,
    n: u64,
    of: Option<&'static str>,
}
/// An object: the sum of its fields, which is the same in every order.
struct Fields<'a> {
    sum: u64,
    n: u64,
    but: &'a [&'a str],
    key: Option<u64>,
    of: Option<&'static str>,
}
fn object(sum: u64, n: u64) -> u64 {
    two(OBJECT, sum, n)
}
/// A variant that has something is an object with that one field.
fn variant(of: Option<&'static str>, h: u64) -> u64 {
    of.map_or(h, |v| object(two(FIELD, text(v), h), 1))
}
impl List {
    fn new(of: Option<&'static str>) -> List {
        List { h: 0, n: 0, of }
    }
    fn add<T: Serialize + ?Sized>(&mut self, x: &T) -> Result<(), Fault> {
        (self.h, self.n) = (two(SEQ, self.h, x.serialize(ALL)?), self.n + 1);
        Ok(())
    }
    fn done(self) -> Result<u64, Fault> {
        Ok(variant(self.of, two(LIST, self.h, self.n)))
    }
}
impl Fields<'_> {
    fn add<T: Serialize + ?Sized>(&mut self, key: u64, x: &T) -> Result<(), Fault> {
        (self.sum, self.n) = (self.sum.wrapping_add(two(FIELD, key, x.serialize(ALL)?)), self.n + 1);
        Ok(())
    }
    fn named<T: Serialize + ?Sized>(&mut self, key: &str, x: &T) -> Result<(), Fault> {
        if self.but.contains(&key) { Ok(()) } else { self.add(text(key), x) }
    }
    fn done(self) -> Result<u64, Fault> {
        Ok(variant(self.of, object(self.sum, self.n)))
    }
}
impl<'a> Said<'a> {
    fn fields(self, of: Option<&'static str>) -> Fields<'a> {
        Fields { sum: 0, n: 0, but: self.but, key: None, of }
    }
}
macro_rules! numbers {
    ($($f:ident $t:ty),*) => { $(fn $f(self, n: $t) -> Result<u64, Fault> { Ok(whole(n as u64)) })* };
}
macro_rules! signed {
    ($($f:ident $t:ty),*) => { $(fn $f(self, n: $t) -> Result<u64, Fault> { Ok(if n < 0 { hash64(&(n as i64).to_le_bytes(), BELOW) } else { whole(n as u64) }) })* };
}
impl<'a> Serializer for Said<'a> {
    type Ok = u64;
    type Error = Fault;
    type SerializeSeq = List;
    type SerializeTuple = List;
    type SerializeTupleStruct = List;
    type SerializeTupleVariant = List;
    type SerializeMap = Fields<'a>;
    type SerializeStruct = Fields<'a>;
    type SerializeStructVariant = Fields<'a>;
    numbers!(serialize_u8 u8, serialize_u16 u16, serialize_u32 u32, serialize_u64 u64);
    signed!(serialize_i8 i8, serialize_i16 i16, serialize_i32 i32, serialize_i64 i64);
    fn serialize_bool(self, b: bool) -> Result<u64, Fault> {
        Ok(two(YES, b as u64, 0))
    }
    fn serialize_f32(self, x: f32) -> Result<u64, Fault> {
        self.serialize_f64(x as f64)
    }
    fn serialize_f64(self, x: f64) -> Result<u64, Fault> {
        // (no number is nothing, as in a file)
        if !x.is_finite() {
            return self.serialize_unit();
        }
        Ok(hash64(&(if x == 0.0 { 0.0 } else { x }).to_bits().to_le_bytes(), REAL))
    }
    fn serialize_char(self, c: char) -> Result<u64, Fault> {
        Ok(text(c.encode_utf8(&mut [0; 4])))
    }
    fn serialize_str(self, s: &str) -> Result<u64, Fault> {
        Ok(text(s))
    }
    fn serialize_bytes(self, b: &[u8]) -> Result<u64, Fault> {
        b.serialize(self)
    }
    fn serialize_none(self) -> Result<u64, Fault> {
        self.serialize_unit()
    }
    fn serialize_some<T: Serialize + ?Sized>(self, x: &T) -> Result<u64, Fault> {
        x.serialize(self)
    }
    fn serialize_unit(self) -> Result<u64, Fault> {
        Ok(two(NULL, 0, 0))
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<u64, Fault> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, v: &'static str) -> Result<u64, Fault> {
        Ok(text(v))
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, x: &T) -> Result<u64, Fault> {
        x.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, v: &'static str, x: &T) -> Result<u64, Fault> {
        Ok(variant(Some(v), x.serialize(ALL)?))
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<List, Fault> {
        Ok(List::new(None))
    }
    fn serialize_tuple(self, _: usize) -> Result<List, Fault> {
        Ok(List::new(None))
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<List, Fault> {
        Ok(List::new(None))
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, v: &'static str, _: usize) -> Result<List, Fault> {
        Ok(List::new(Some(v)))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Fields<'a>, Fault> {
        Ok(self.fields(None))
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Fields<'a>, Fault> {
        Ok(self.fields(None))
    }
    fn serialize_struct_variant(self, _: &'static str, _: u32, v: &'static str, _: usize) -> Result<Fields<'a>, Fault> {
        Ok(ALL.fields(Some(v)))
    }
}
macro_rules! lists {
    ($($t:ident $f:ident),*) => { $(impl ser::$t for List {
        type Ok = u64;
        type Error = Fault;
        fn $f<T: Serialize + ?Sized>(&mut self, x: &T) -> Result<(), Fault> {
            self.add(x)
        }
        fn end(self) -> Result<u64, Fault> {
            self.done()
        }
    })* };
}
lists!(SerializeSeq serialize_element, SerializeTuple serialize_element, SerializeTupleStruct serialize_field, SerializeTupleVariant serialize_field);
macro_rules! objects {
    ($($t:ident),*) => { $(impl ser::$t for Fields<'_> {
        type Ok = u64;
        type Error = Fault;
        fn serialize_field<T: Serialize + ?Sized>(&mut self, k: &'static str, x: &T) -> Result<(), Fault> {
            self.named(k, x)
        }
        fn end(self) -> Result<u64, Fault> {
            self.done()
        }
    })* };
}
objects!(SerializeStruct, SerializeStructVariant);
impl ser::SerializeMap for Fields<'_> {
    type Ok = u64;
    type Error = Fault;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Result<(), Fault> {
        self.key = Some(k.serialize(ALL)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, x: &T) -> Result<(), Fault> {
        self.key.take().map_or(Ok(()), |k| self.add(k, x))
    }
    fn serialize_entry<K: Serialize + ?Sized, T: Serialize + ?Sized>(&mut self, k: &K, x: &T) -> Result<(), Fault> {
        self.serialize_key(k)?;
        self.serialize_value(x)
    }
    fn end(self) -> Result<u64, Fault> {
        self.done()
    }
}
