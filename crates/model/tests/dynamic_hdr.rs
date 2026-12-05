//! cm-hdr10plus, cm-hdrvivid: the metadata of every frame, as its payload of T.35 and as the files in which it is exchanged.
use pn_model::dynamic_hdr::*;
use serde_json::json;

fn a_frame(peak: u32, curve: bool) -> st2094_40::Metadata {
    st2094_40::Metadata {
        version: 1,
        target_max: if curve { 400 } else { 0 },
        light: vec![st2094_40::Light {
            maxscl: [peak, peak * 9 / 10, peak / 2],
            average_maxrgb: peak / 8,
            distribution: st2094_40::PERCENTAGES[1].iter().map(|p| (*p, peak * *p as u32 / 100)).collect(),
            fraction_bright_pixels: 0,
        }],
        tone: vec![curve.then(|| st2094_40::Bezier { knee: [1234, 2345], anchors: vec![100, 300, 500, 700, 800, 900, 950, 1000, 1023] })],
        ..Default::default()
    }
}
fn a_vivid(k: u16) -> vivid::Metadata {
    vivid::Metadata {
        oriented: vivid::VERSION_1,
        system_start_code: 1,
        minimum_maxrgb_pq: 12 + k,
        average_maxrgb_pq: 1500 + k,
        variance_maxrgb_pq: 300,
        maximum_maxrgb_pq: 3000 + k,
        tone: Some(vec![
            vivid::Tone {
                target_max_pq: 2080,
                base: Some(vivid::Base { m_p: 16383, m_m: 24, m_a: 1023, m_b: 7, m_n: 10, k1: 1, k2: 1, k3: 2, delta_mode: 6, delta: 127 }),
                splines: Some(vec![
                    vivid::Spline { th_mode: 0, th_mb: Some(0xA5), th: 4095, th_delta1: 1023, th_delta2: 1, strength: 128 },
                    vivid::Spline { th_mode: 1, th_mb: None, th: 2, th_delta1: 3, th_delta2: 4, strength: 255 },
                ]),
            },
            vivid::Tone { target_max_pq: 3079, base: None, splines: None },
        ]),
        saturation: Some(vec![128, 255, 0, 64, 1, 2, 3]),
    }
}

/// Every field goes into its bits and comes back; what does not fit is refused with its name.
#[test]
fn every_field_comes_back() {
    for m in [a_frame(10_000, false), a_frame(40_000, true)] {
        let p = m.write().unwrap();
        assert_eq!(Kind::of(&p), Some(Kind::St2094_40));
        assert_eq!(st2094_40::Metadata::parse(&p).unwrap(), m);
    }
    assert_eq!((a_frame(1, false).profile(), a_frame(1, true).profile()), ("A", "B"));
    let mut three = a_frame(9, true);
    three.light = vec![three.light[0].clone(); 3];
    three.tone = vec![None, three.tone[0].clone(), None];
    three.ellipses = vec![st2094_40::Ellipse { corners: [1, 2, 3, 4], center: [5, 6], rotation: 7, axes: [8, 9, 10], overlap: true }, st2094_40::Ellipse { corners: [11, 12, 13, 14], center: [15, 16], rotation: 17, axes: [18, 19, 20], overlap: false }];
    three.target_actual = Some(st2094_40::Grid { rows: 2, cols: 3, values: vec![1, 2, 3, 4, 5, 15] });
    three.mastering_actual = Some(st2094_40::Grid { rows: 1, cols: 1, values: vec![9] });
    three.saturation = Some(33);
    assert_eq!(st2094_40::Metadata::parse(&three.write().unwrap()).unwrap(), three);
    let mut big = a_frame(1, false);
    big.light[0].maxscl[1] = 1 << 17;
    assert!(big.write().unwrap_err().to_string().contains("maxscl"));

    for k in [0, 1] {
        let v = a_vivid(k);
        let p = v.write().unwrap();
        assert_eq!(Kind::of(&p), Some(Kind::Vivid));
        assert_eq!(vivid::Metadata::parse(&p).unwrap(), v);
    }
    // the bits of T/UWA 005.1-2022 Table 10, counted: 8 + 4 × 12 + 1, of a set 1 + 12 + 1 + 62 + 1 + 1 + (2 + 8 + 40) + (2 + 40), of the
    // second 12 + 1 + 1, colour 1 + 3 + 7 × 8
    let bits = 8 + 48 + 1 + 1 + (12 + 1 + 62 + 1 + 1 + 50 + 42) + (12 + 1 + 1) + 1 + 3 + 56;
    assert_eq!(a_vivid(0).write().unwrap().len(), 5 + (bits as usize).div_ceil(8));
    let mut v = a_vivid(0);
    v.tone.as_mut().unwrap()[0].splines.as_mut().unwrap()[1].th_mb = Some(1);
    assert!(v.write().unwrap_err().to_string().contains("modes 0 and 2"));
    let mut v = a_vivid(0);
    v.maximum_maxrgb_pq = 4096;
    assert!(v.write().unwrap_err().to_string().contains("maximum_maxrgb_pq"));
}

/// The JSON file of every frame: what is read is written again as it was (scenes where the metadata changes), the payloads are those of the frames.
#[test]
fn a_json_file_comes_back_equal() {
    let frames: Vec<Vec<u8>> = [(1000, true), (1000, true), (2000, true), (2000, true), (2000, true), (500, true)].iter().map(|(p, c)| a_frame(*p, *c).write().unwrap()).collect();
    let file = st2094_40::to_json(&frames, "Pounce", "1").unwrap();
    assert_eq!(file["SceneInfoSummary"], json!({"SceneFirstFrameIndex": [0, 2, 5], "SceneFrameNumbers": [2, 3, 1]}));
    assert_eq!(file["JSONInfo"], json!({"HDR10plusProfile": "B", "Version": "1.0"}));
    assert_eq!(file["SceneInfo"][3]["SceneFrameIndex"], 1);
    assert_eq!(file["SceneInfo"][3]["BezierCurveData"]["KneePointX"], 1234);
    let text = serde_json::to_string_pretty(&file).unwrap();
    let back = st2094_40::from_json(&text).unwrap();
    assert_eq!(back, frames);
    assert_eq!(st2094_40::to_json(&back, "Pounce", "1").unwrap(), file);
    // frames in another order in the file are put in their places
    let mut v = file.clone();
    v["SceneInfo"].as_array_mut().unwrap().reverse();
    assert_eq!(st2094_40::from_json(&v.to_string()).unwrap(), frames);
    // what is wrong is said with its frame
    let mut w = file.clone();
    w["SceneInfo"][4]["LuminanceParameters"]["MaxScl"] = json!([1, 2]);
    assert!(st2094_40::from_json(&w.to_string()).unwrap_err().to_string().contains("SceneInfo[4]"));
    w["SceneInfo"][4]["NumberOfWindows"] = json!(2);
    assert!(st2094_40::from_json(&w.to_string()).unwrap_err().to_string().contains("windows"));
}

/// Payloads in a SEI of HEVC: what is written is read back, and each frame keeps its own.
#[test]
fn runs_of_frames_are_their_payloads() {
    let f: Vec<Vec<Vec<u8>>> = (0..9).map(|n| if n == 4 { vec![] } else { vec![a_frame(100 + (n / 3) as u32, false).write().unwrap(), a_vivid((n / 2) as u16).write().unwrap()] }).collect();
    let r = runs(f.clone());
    for (n, p) in f.iter().enumerate() {
        assert_eq!(at(&r, n as i64), p.as_slice());
        if !p.is_empty() {
            assert_eq!(&t35_of_nal(&sei_nal(p)), p);
        }
    }
}
