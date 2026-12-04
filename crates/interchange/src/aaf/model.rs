//! The built-in model of AAF (model.txt) as the dictionary that a file carries of it, and the names and numbers that reading and writing need.
use super::cfb::Guid;
use super::store::{Obj, Path, Prop, auid, words};
use std::collections::HashMap;
use std::sync::OnceLock;

const TEXT: &str = include_str!("model.txt");
pub(crate) struct Model {
    /// Number of a property to its name, and whether it is the key of its class.
    names: HashMap<u16, &'static str>,
    /// Number of a set to the number of the property that is the key of what it holds.
    keys: HashMap<u16, u16>,
}
pub(crate) const CLASSES: Path = &[0x0001, 0x0003];
pub(crate) const TYPES: Path = &[0x0001, 0x0004];
fn rows() -> impl Iterator<Item = Vec<&'static str>> {
    TEXT.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split(' ').collect())
}
pub(crate) fn model() -> &'static Model {
    static M: OnceLock<Model> = OnceLock::new();
    M.get_or_init(|| {
        let mut m = Model { names: HashMap::new(), keys: HashMap::new() };
        for r in rows().filter(|r| r[0] == "P") {
            m.names.insert(u16::from_str_radix(r[3], 16).unwrap_or(0), r[1]);
        }
        m.names.extend([(0x0001, "MetaDictionary"), (0x0002, "Header"), (0x0003, "ClassDefinitions"), (0x0004, "TypeDefinitions"), (0x0009, "Properties"), (0x001c, "MemberTypes")]);
        // packages and essence by the id of the package, classes, types and properties by their own, definitions by theirs, plug-in locators by no other
        m.keys.extend([(0x1901, 0x4401), (0x1902, 0x2701), (0x0003, 0x0005), (0x0004, 0x0005), (0x0009, 0x0005)]);
        m
    })
}
impl Model {
    pub fn name(&self, pid: u16) -> String {
        self.names.get(&pid).map_or_else(|| "Property".to_string(), |n| n.to_string())
    }
    pub fn key(&self, pid: u16) -> u16 {
        self.keys.get(&pid).copied().unwrap_or(0x1b01)
    }
}
fn class(id: &str) -> Prop {
    Prop::Weak(CLASSES, auid(id).to_vec())
}
fn typed(id: &str) -> Prop {
    Prop::Weak(TYPES, auid(id).to_vec())
}
/// The MetaDictionary of a file: every class and every type of the model.
pub(crate) fn dictionary() -> Obj {
    let mut classes: Vec<(Vec<u8>, Obj)> = vec![];
    let mut types: Vec<(Vec<u8>, Obj)> = vec![];
    let class_def = |name: &str, id: &str, parent: &str, concrete: bool| {
        let mut o = Obj::new(auid("0d010101-0201-0000-060e-2b3402060101"));
        o.put_text(0x0006, name).put(0x0005, auid(id)).put(0x000a, vec![concrete as u8]);
        // (a class that stands by itself names itself)
        o.put_prop(0x0008, class(if parent == "-" { id } else { parent }));
        (auid(id).to_vec(), o)
    };
    let property = |r: &[&str]| {
        let mut o = Obj::new(auid("0d010101-0202-0000-060e-2b3402060101"));
        o.put_text(0x0006, r[1]).put(0x0005, auid(r[2])).put(0x000d, u16::from_str_radix(r[3], 16).unwrap_or(0).to_le_bytes());
        o.put(0x000b, auid(r[4])).put(0x000c, vec![(r[5] == "1") as u8]).put(0x000e, vec![(r[6] == "1") as u8]);
        (auid(r[2]).to_vec(), o)
    };
    let mut open: Vec<(Vec<u8>, Obj)> = vec![];
    let close = |open: &mut Vec<(Vec<u8>, Obj)>, classes: &mut Vec<(Vec<u8>, Obj)>| {
        if let Some(c) = classes.last_mut().filter(|_| !open.is_empty()) {
            c.1.put_prop(0x0009, Prop::Set(std::mem::take(open)));
        }
    };
    let mut all: Vec<Vec<&str>> = rows().collect();
    // the root and what it holds
    all.push("C Root b3b398a5-1c90-11d4-8053-080036210804 - 1".split(' ').collect());
    all.push("P Header 0d010301-0102-0100-060e-2b3401010102 0002 05022800-0000-0000-060e-2b3401040101 0 0".split(' ').collect());
    all.push("P MetaDictionary 0d010301-0101-0100-060e-2b3401010102 0001 05022700-0000-0000-060e-2b3401040101 0 0".split(' ').collect());
    all.push("T strong HeaderStrongReference 05022800-0000-0000-060e-2b3401040101 0d010101-0101-2f00-060e-2b3402060101".split(' ').collect());
    all.push("T strong MetaDictionaryStrongReference 05022700-0000-0000-060e-2b3401040101 0d010101-0225-0000-060e-2b3402060101".split(' ').collect());
    for r in &all {
        match r[0] {
            "C" => {
                close(&mut open, &mut classes);
                classes.push(class_def(r[1], r[2], r[3], r[4] == "1"))
            }
            "P" => open.push(property(r)),
            _ => {
                let def = |id: &str| Obj::new(auid(id));
                let pairs = |v: &[&str]| -> Vec<(String, String)> { v.iter().filter_map(|x| x.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string())).collect() };
                let texts = |v: &[String]| -> Vec<u8> { v.iter().flat_map(|s| words(s)).collect() };
                let (kind, name, id, rest) = (r[1], r[2], r[3], &r[4..]);
                let mut o = match kind {
                    "int" => {
                        let mut o = def("0d010101-0204-0000-060e-2b3402060101");
                        o.put(0x000f, vec![rest[0].parse().unwrap_or(1u8)]).put(0x0010, vec![(rest[1] == "1") as u8]);
                        o
                    }
                    "strong" => {
                        let mut o = def("0d010101-0205-0000-060e-2b3402060101");
                        o.put_prop(0x0011, class(rest[0]));
                        o
                    }
                    "weak" => {
                        let mut o = def("0d010101-0206-0000-060e-2b3402060101");
                        o.put_prop(0x0012, class(rest[0]));
                        o.put(0x0013, rest[1..].iter().flat_map(|x| auid(x)).collect::<Vec<u8>>());
                        o
                    }
                    "enum" => {
                        let mut o = def("0d010101-0207-0000-060e-2b3402060101");
                        let v = pairs(&rest[1..]);
                        o.put_prop(0x0014, typed(rest[0]));
                        o.put(0x0015, texts(&v.iter().map(|x| x.1.clone()).collect::<Vec<_>>()));
                        o.put(0x0016, v.iter().flat_map(|x| x.0.parse::<i64>().unwrap_or(0).to_le_bytes()).collect::<Vec<u8>>());
                        o
                    }
                    "fixed" => {
                        let mut o = def("0d010101-0208-0000-060e-2b3402060101");
                        o.put_prop(0x0017, typed(rest[0]));
                        o.put(0x0018, rest[1].parse::<u32>().unwrap_or(0).to_le_bytes());
                        o
                    }
                    "array" => {
                        let mut o = def("0d010101-0209-0000-060e-2b3402060101");
                        o.put_prop(0x0019, typed(rest[0]));
                        o
                    }
                    "set" => {
                        let mut o = def("0d010101-020a-0000-060e-2b3402060101");
                        o.put_prop(0x001a, typed(rest[0]));
                        o
                    }
                    "string" => {
                        let mut o = def("0d010101-020b-0000-060e-2b3402060101");
                        o.put_prop(0x001b, typed(rest[0]));
                        o
                    }
                    "record" => {
                        let mut o = def("0d010101-020d-0000-060e-2b3402060101");
                        let v = pairs(rest);
                        o.put_prop(0x001c, Prop::WeakList(TYPES, v.iter().map(|x| auid(&x.1).to_vec()).collect()));
                        o.put(0x001d, texts(&v.iter().map(|x| x.0.clone()).collect::<Vec<_>>()));
                        o
                    }
                    "rename" => {
                        let mut o = def("0d010101-020e-0000-060e-2b3402060101");
                        o.put_prop(0x001e, typed(rest[0]));
                        o
                    }
                    "extenum" => {
                        let mut o = def("0d010101-0220-0000-060e-2b3402060101");
                        let v = pairs(rest);
                        o.put(0x001f, texts(&v.iter().map(|x| x.1.clone()).collect::<Vec<_>>()));
                        o.put(0x0020, v.iter().flat_map(|x| auid(&x.0)).collect::<Vec<u8>>());
                        o
                    }
                    "stream" => def("0d010101-020c-0000-060e-2b3402060101"),
                    "indirect" => def("0d010101-0221-0000-060e-2b3402060101"),
                    "opaque" => def("0d010101-0222-0000-060e-2b3402060101"),
                    "char" => def("0d010101-0223-0000-060e-2b3402060101"),
                    // (a character of another size is written by its number, which is given out anew in every file)
                    _ => continue,
                };
                o.put_text(0x0006, name).put(0x0005, auid(id));
                types.push((auid(id).to_vec(), o))
            }
        }
    }
    close(&mut open, &mut classes);
    let mut d = Obj::new(auid("0d010101-0225-0000-060e-2b3402060101"));
    d.put_prop(0x0003, Prop::Set(classes));
    d.put_prop(0x0004, Prop::Set(types));
    d
}
/// The id of a class by its name.
pub(crate) fn class_id(name: &str) -> Guid {
    static M: OnceLock<HashMap<&'static str, Guid>> = OnceLock::new();
    M.get_or_init(|| rows().filter(|r| r[0] == "C").map(|r| (r[1], auid(r[2]))).collect()).get(name).copied().unwrap_or([0; 16])
}
/// The id of a type by its name.
pub(crate) fn type_id(name: &str) -> Guid {
    static M: OnceLock<HashMap<&'static str, Guid>> = OnceLock::new();
    M.get_or_init(|| rows().filter(|r| r[0] == "T").map(|r| (r[2], auid(r[3]))).collect()).get(name).copied().unwrap_or([0; 16])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_model_is_whole() {
        let d = dictionary();
        let (c, t) = (d.set(0x0003), d.set(0x0004));
        assert!(c.len() > 100 && t.len() > 150, "{} {}", c.len(), t.len());
        // every class, and every type that a property is of, is there
        let has = |v: &[(Vec<u8>, Obj)], id: &[u8]| v.iter().any(|x| x.0 == id);
        let mut missing = vec![];
        for (_, o) in c {
            assert!(has(c, &o.weak(0x0008).unwrap()), "{:?}", o.text(0x0006));
            for (_, p) in o.set(0x0009) {
                if !has(t, &p.guid(0x000b).unwrap()) {
                    missing.push(format!("{:?}.{:?}", o.text(0x0006), p.text(0x0006)))
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        for n in ["Component", "TimelineMobSlot", "SourceClip", "Transition", "OperationGroup", "CompositionMob", "MasterMob", "SourceMob", "EssenceData", "PCMDescriptor", "NetworkLocator"] {
            assert_ne!(class_id(n), [0; 16], "{n}");
        }
        assert_eq!((model().name(0x4401), model().key(0x1901), model().key(0x2605)), ("MobID".into(), 0x4401, 0x1b01));
    }
}
