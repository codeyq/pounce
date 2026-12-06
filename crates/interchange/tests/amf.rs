//! ACES Metadata Files (cm-aces): what is written holds to the schema of the ACES project, and its examples are read.
use pn_interchange::amf::{self, Amf, Clip, Look, Recording, Transform};
use pn_interchange::cdl::Cdl;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/amf")
}
fn example(name: &str) -> Amf {
    amf::read(&std::fs::read(dir().join(name)).unwrap()).unwrap_or_else(|e| panic!("{name}: {e:#}"))
}
/// What the system's own checker says of a file by the schema; "" = it holds to it.
fn against_schema(name: &str, bytes: &[u8]) -> String {
    let f = std::env::temp_dir().join(format!("pounce-amf-{name}-{}.amf", std::process::id()));
    std::fs::write(&f, bytes).unwrap();
    let o = Command::new("/usr/bin/xmllint").args(["--nonet", "--noout", "--schema"]).arg(dir().join("acesMetadataFile.xsd")).arg(&f).output().unwrap();
    std::fs::remove_file(&f).unwrap();
    if o.status.success() { String::new() } else { String::from_utf8_lossy(&o.stderr).into_owned() }
}
fn urn(s: &str) -> String {
    format!("urn:ampas:aces:transformId:v2.0:{s}")
}
fn id(s: &str) -> Transform {
    Transform { id: urn(s), ..Default::default() }
}
fn whole() -> Amf {
    Amf {
        description: "A <day> & \"more\"".into(),
        created: "2026-12-01T08:00:00Z".into(),
        uuid: "urn:uuid:00000000-0000-4000-8000-000000000001".into(),
        version: [2, 0, 0],
        clip: Some(Clip { name: "A001C002".into(), is: Recording::File("A 001 & 第二.mov".into()) }),
        input: Some(Transform { description: "Sony".into(), ..id("CSC.Sony.SLog3_SGamut3Cine_to_ACES.a2.v1") }),
        looks: vec![
            Look { is: id("Look.Academy.ReferenceGamutCompress.a2.v1"), ..Default::default() },
            Look {
                is: Transform { description: "grade".into(), ..Default::default() },
                cdl: Some(Cdl { slope: [1.1, 0.9, 1.0 / 3.0], offset: [-0.0123456789, 0.0000001, 0.02], power: [1.2, 1.0, 0.8], sat: 0.95 }),
                into: urn("CSC.Academy.ACES_to_ACEScct.a2.v1"),
                back: urn("CSC.Academy.ACEScct_to_ACES.a2.v1"),
                ..Default::default()
            },
            Look { is: Transform { file: "show look.clf".into(), sha256: "795f72887c5c72cfc8185451d5".repeat(2) + "0056b4b7510156", ..Default::default() }, ..Default::default() },
        ],
        work: Some(1),
        output: Some(Transform { applied: false, ..id("Output.Academy.Rec709-D65_100nit_in_Rec709-D65_BT1886.a2.v1") }),
        archived: 0,
    }
}
#[test]
fn there_and_back_and_by_the_schema() {
    let a = whole();
    let b = amf::write(&a);
    assert_eq!(amf::read(&b).unwrap(), a);
    assert_eq!(against_schema("whole", &b), "", "{}", String::from_utf8_lossy(&b));
    // (names of files are parts of a URI)
    assert!(String::from_utf8_lossy(&b).contains("<aces:file>A%20001%20%26%20%E7%AC%AC%E4%BA%8C.mov</aces:file>"), "{}", String::from_utf8_lossy(&b));
    // each part that may be missing, and the other kinds of recordings
    let few: [(&str, Amf); 7] = [
        ("display", Amf { input: Some(id("InvOutput.Academy.Rec709-D65_100nit_in_Rec709-D65_BT1886.a2.v1")), ..whole() }),
        ("input", Amf { input: None, work: None, ..whole() }),
        ("output", Amf { output: None, work: Some(3), ..whole() }),
        ("looks", Amf { looks: vec![], work: Some(0), description: String::new(), ..whole() }),
        ("pictures", Amf { clip: Some(Clip { name: "B".into(), is: Recording::Pictures("b_####.exr".into(), 1, 240) }), ..whole() }),
        ("uuid", Amf { clip: Some(Clip { name: "B".into(), is: Recording::Uuid("urn:uuid:797c7cd8-4eb1-4f67-afce-af2b0a1d0285".into()) }), uuid: String::new(), ..whole() }),
        ("file", Amf { clip: None, input: Some(Transform { file: "N-Log.clf".into(), ..Default::default() }), ..whole() }),
    ];
    for (name, a) in few {
        let b = amf::write(&a);
        assert_eq!(against_schema(name, &b), "", "{name}: {}", String::from_utf8_lossy(&b));
        let back = amf::read(&b).unwrap();
        assert_eq!(Amf { uuid: a.uuid.clone(), ..back.clone() }, a, "{name}");
        assert_eq!(b, amf::write(&a), "{name}: the same every time");
        assert!(back.uuid.starts_with("urn:uuid:"));
    }
    // (the checker does see what is wrong)
    let text = String::from_utf8(amf::write(&whole())).unwrap();
    assert!(against_schema("bad", text.replace(".a2.v1</aces:transformId>", "</aces:transformId>").as_bytes()).contains("pattern"));
    let text = String::from_utf8(amf::write(&Amf { uuid: String::new(), clip: None, ..whole() })).unwrap();
    assert!(text != String::from_utf8(amf::write(&Amf { uuid: String::new(), ..whole() })).unwrap());
}
/// Every example and sample of the ACES project is read, and what it says is there.
#[test]
fn the_examples_are_read() {
    let mut n = 0;
    for f in std::fs::read_dir(dir()).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "amf")) {
        let bytes = std::fs::read(&f).unwrap();
        let a = amf::read(&bytes).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
        let text = String::from_utf8(bytes).unwrap();
        let line = &text[..text.find("<aces:archivedPipeline>").unwrap_or(text.len())];
        assert_eq!(a.looks.len(), line.matches("<aces:lookTransform").count(), "{}", f.display());
        assert_eq!((a.input.is_some(), a.output.is_some()), (line.contains("<aces:inputTransform"), line.contains("<aces:outputTransform")), "{}", f.display());
        assert_eq!(a.looks.iter().filter(|l| l.cdl.is_some() || !l.correction.is_empty()).count(), line.matches("<aces:cdlWorkingSpace>").count(), "{}", f.display());
        assert!(a.version[0] >= 1 && a.input.iter().chain(&a.output).all(|t| t.said() != "without a name"), "{}: {a:?}", f.display());
        n += 1
    }
    assert!(n >= 22, "{n}");
    let a = example("example3.amf");
    assert_eq!((a.version, a.archived, a.looks[0].is.applied, a.looks[1].is.applied), ([1, 3, 0], 1, true, false));
    assert_eq!(a.looks[0].cdl, Some(Cdl { slope: [2.0; 3], offset: [0.1; 3], power: [1.0; 3], sat: 1.0 }));
    assert_eq!((a.looks[0].into.as_str(), a.looks[0].back.as_str()), ("", "urn:ampas:aces:transformId:v1.5:ACEScsc.Academy.ACEScct_to_ACES.a1.0.3"));
    assert!(a.output.unwrap().id.ends_with("ODT.Academy.P3D60_48nits.a1.0.3") && matches!(a.clip.unwrap().is, Recording::Uuid(_)));
    // the other names of a correction's parts, pictures by number, a display taken back, a look in a file
    let a = example("example6.amf");
    assert_eq!(a.looks[0].cdl.unwrap().slope, [2.0; 3]);
    assert_eq!(a.clip.unwrap().is, Recording::Pictures("A001_C012_AE0306_###.exr".into(), 1, 240));
    assert!(a.input.unwrap().id.ends_with("InvODT.Academy.Rec709_100nits_dim.a1.0.3") && a.work == Some(0));
    assert_eq!((a.looks[1].is.file.as_str(), &a.looks[1].is.sha256[..8], a.looks[1].is.sha256.len()), ("showLook.clf", "795f7288", 64));
    let a = example("30_cdl_reference_from_ccc.amf");
    assert_eq!((a.looks[0].is.file.as_str(), a.looks[0].correction.is_empty()), ("show_cdls.ccc", false));
    assert!(example("13_url_encoded_filenames.amf").looks.iter().any(|l| l.is.file == "Master Look Bright O-Rec709.clf"));
}
/// A file of version 1.0, whose elements have no prefix; files that are none.
#[test]
fn older_files_are_read_and_others_refused() {
    let text = br#"<?xml version="1.0" encoding="UTF-8"?>
<acesMetadataFile xmlns="urn:ampas:aces:amf:v1.0" xmlns:cdl="urn:ASC:CDL:v1.01" version="1.0">
  <amfInfo><description>x</description><dateTime><creationDateTime>2020-11-10T13:20:00Z</creationDateTime></dateTime><uuid>urn:uuid:a</uuid></amfInfo>
  <pipeline>
    <pipelineInfo><uuid>urn:uuid:b</uuid><systemVersion><majorVersion>1</majorVersion><minorVersion>3</minorVersion><patchVersion>0</patchVersion></systemVersion></pipelineInfo>
    <inputTransform applied="true"><transformId>urn:ampas:aces:transformId:v1.5:IDT.ARRI.Alexa-v3-logC-EI800.a1.v2</transformId></inputTransform>
    <lookTransform applied="false"><cdlWorkingSpace><toCdlWorkingSpace><transformId>urn:ampas:aces:transformId:v1.5:ACEScsc.Academy.ACES_to_ACEScct.a1.0.3</transformId></toCdlWorkingSpace></cdlWorkingSpace>
      <cdl:SOPNode><cdl:Slope>1 1 1.5</cdl:Slope><cdl:Offset>0 0 -0.1</cdl:Offset><cdl:Power>1 1 1</cdl:Power></cdl:SOPNode></lookTransform>
    <outputTransform><transformId>urn:ampas:aces:transformId:v1.5:RRTODT.Academy.Rec2020_1000nits_15nits_ST2084.a1.1.0</transformId></outputTransform>
  </pipeline>
</acesMetadataFile>"#;
    let a = amf::read(text).unwrap();
    assert!(a.version == [1, 3, 0] && a.input.as_ref().unwrap().applied && a.looks.len() == 1 && a.clip.is_none() && a.work.is_none());
    assert_eq!(a.looks[0].cdl, Some(Cdl { slope: [1.0, 1.0, 1.5], offset: [0.0, 0.0, -0.1], ..Default::default() }));
    for (bad, why) in [
        (&b"<x/>"[..], "no ACES metadata file"),
        (b"<acesMetadataFile/>", "no pipeline"),
        (b"<acesMetadataFile><pipeline><lookTransform><SOPNode><Slope>1 1</Slope></SOPNode></lookTransform></pipeline></acesMetadataFile>", "three numbers"),
        (b"<acesMetadataFile><pipeline><lookTransform><SOPNode><Slope>1 1 -1</Slope></SOPNode></lookTransform></pipeline></acesMetadataFile>", "at least 0"),
        (b"<acesMetadataFile><pipeline><lookTransform><SatNode><Saturation>-1</Saturation></SatNode></lookTransform></pipeline></acesMetadataFile>", "at least 0"),
    ] {
        assert!(format!("{:#}", amf::read(bad).unwrap_err()).contains(why), "{why}");
    }
}
