use super::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// FIPS 180-4's examples (and the million of 'a' of FIPS 180-2 Appendix A.3), in pieces of every size.
#[test]
fn sha1_is_that_of_the_standard() {
    let cases: [(&[u8], &str); 3] = [
        (b"abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
        (b"", "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
        (b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "84983e441c3bd26ebaae4aa1f95129e5e54670f1"),
    ];
    for (m, want) in cases {
        assert_eq!(hex(&sha1::sha1(m)), want);
    }
    let a = vec![b'a'; 1_000_000];
    for piece in [1usize, 63, 64, 65, 1000, 1 << 20] {
        let mut s = sha1::Sha1::default();
        for c in a.chunks(piece) {
            s.update(c);
        }
        assert_eq!(hex(&s.finish()), "34aa973cd4c4daa4f61eeb2bdbad27316534016f", "pieces of {piece}");
    }
}
/// RFC 4648 10.
#[test]
fn base64_is_that_of_rfc_4648() {
    for (m, want) in
        [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")]
    {
        assert_eq!(base64(m.as_bytes()), want);
        assert_eq!(unbase64(want).unwrap(), m.as_bytes());
    }
    assert!(unbase64("Zm9").is_none());
}
#[test]
fn ids_are_of_version_4_and_read_back() {
    let mut ids = Ids::new([7; 16]);
    let a = ids.fresh();
    let b = ids.fresh();
    assert_ne!(a, b);
    assert_eq!((a.0[6] >> 4, a.0[8] >> 6), (4, 2));
    assert_eq!(Id::parse(&a.urn()), Some(a));
    assert_eq!(a.urn().len(), 45);
    assert_eq!(Ids::new([7; 16]).fresh(), a, "the same seed, the same ids");
}
#[test]
fn xml_is_written_and_read_back() {
    let mut w = xml::Writer::default();
    w.open("A", &[("xmlns", "urn:x"), ("k", "a\"b")]);
    w.leaf("B", "1 < 2 & 3");
    w.leaf_with("p:C", &[("x", "y")], "");
    w.close();
    let d = xml::parse(&w.finish()).unwrap();
    assert_eq!((d.name.as_str(), d.attr("k")), ("A", Some("a\"b")));
    assert_eq!(d.text_of("B"), "1 < 2 & 3");
    assert_eq!(d.child("C").and_then(|c| c.attr("x")), Some("y"));
    for bad in ["<a><b></a>", "<a>", "<a x=1/>", "<a>&nope;</a>", "<a/><b/>"] {
        assert!(xml::parse(bad).is_err(), "{bad}");
    }
}
#[test]
fn dates_are_civil() {
    assert_eq!(utc(1_796_256_000 + 3661), (2026, 12, 3, 1, 1, 1));
    assert_eq!(date((2026, 12, 3, 1, 1, 1)), "2026-12-03T01:01:01+00:00");
}
