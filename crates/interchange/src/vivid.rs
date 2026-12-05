//! The XML file of the dynamic metadata of HDR Vivid of every frame. No exchange file is published with T/UWA 005.1-2022 or 005.2-1-2022, so this one
//! has the names of their syntax (Table 10): an element for every run of frames that are alike, with the fields as attributes of `dynamic_metadata`,
//! `tone_mapping` (one or two), `base_curve`, `cubic_spline` (its fields without "3Spline_", which no name of XML may begin with) and `color_saturation`.
use crate::xml::{self, Element};
use pn_base::*;
use pn_model::dynamic_hdr::{Kind, runs, vivid};

fn int(e: &Element, name: &str) -> Result<u32> {
    let v = e.get(name).with_context(|| format!("<{}> has no {name}", e.name))?;
    v.trim().parse::<u32>().with_context(|| format!("<{}>: {name}=\"{v}\" is not a whole number", e.name))
}
fn small<T: TryFrom<u32>>(e: &Element, name: &str) -> Result<T> {
    let v = int(e, name)?;
    T::try_from(v).map_err(|_| anyhow!("<{}>: {name}={v} is too large", e.name))
}

fn element(m: &vivid::Metadata) -> Element {
    let mut d = Element::new("dynamic_metadata")
        .attr("terminal_provide_oriented_code", m.oriented)
        .attr("system_start_code", m.system_start_code)
        .attr("minimum_maxrgb_pq", m.minimum_maxrgb_pq)
        .attr("average_maxrgb_pq", m.average_maxrgb_pq)
        .attr("variance_maxrgb_pq", m.variance_maxrgb_pq)
        .attr("maximum_maxrgb_pq", m.maximum_maxrgb_pq);
    for t in m.tone.iter().flatten() {
        let mut e = Element::new("tone_mapping").attr("targeted_system_display_maximum_luminance_pq", t.target_max_pq);
        if let Some(b) = &t.base {
            e.push(
                Element::new("base_curve")
                    .attr("base_param_m_p", b.m_p)
                    .attr("base_param_m_m", b.m_m)
                    .attr("base_param_m_a", b.m_a)
                    .attr("base_param_m_b", b.m_b)
                    .attr("base_param_m_n", b.m_n)
                    .attr("base_param_K1", b.k1)
                    .attr("base_param_K2", b.k2)
                    .attr("base_param_K3", b.k3)
                    .attr("base_param_Delta_enable_mode", b.delta_mode)
                    .attr("base_param_enable_Delta", b.delta),
            )
        }
        for x in t.splines.iter().flatten() {
            let mut s = Element::new("cubic_spline").attr("TH_enable_mode", x.th_mode);
            if let Some(mb) = x.th_mb {
                s.set("TH_enable_MB", mb)
            }
            e.push(s.attr("TH_enable", x.th).attr("TH_enable_Delta1", x.th_delta1).attr("TH_enable_Delta2", x.th_delta2).attr("enable_Strength", x.strength))
        }
        d.push(e)
    }
    if let Some(g) = &m.saturation {
        d.push(Element::new("color_saturation").attr("color_saturation_enable_gain", g.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ")))
    }
    d
}
fn metadata(d: &Element) -> Result<vivid::Metadata> {
    let mut m = vivid::Metadata {
        oriented: small(d, "terminal_provide_oriented_code")?,
        system_start_code: small(d, "system_start_code")?,
        minimum_maxrgb_pq: small(d, "minimum_maxrgb_pq")?,
        average_maxrgb_pq: small(d, "average_maxrgb_pq")?,
        variance_maxrgb_pq: small(d, "variance_maxrgb_pq")?,
        maximum_maxrgb_pq: small(d, "maximum_maxrgb_pq")?,
        ..Default::default()
    };
    let tones: Vec<&Element> = d.all("tone_mapping").collect();
    if !tones.is_empty() {
        let mut v = vec![];
        for t in tones {
            let base = match t.child("base_curve") {
                Some(b) => Some(vivid::Base {
                    m_p: small(b, "base_param_m_p")?,
                    m_m: small(b, "base_param_m_m")?,
                    m_a: small(b, "base_param_m_a")?,
                    m_b: small(b, "base_param_m_b")?,
                    m_n: small(b, "base_param_m_n")?,
                    k1: small(b, "base_param_K1")?,
                    k2: small(b, "base_param_K2")?,
                    k3: small(b, "base_param_K3")?,
                    delta_mode: small(b, "base_param_Delta_enable_mode")?,
                    delta: small(b, "base_param_enable_Delta")?,
                }),
                None => None,
            };
            let mut splines = vec![];
            for s in t.all("cubic_spline") {
                let th_mb = if s.get("TH_enable_MB").is_some() { Some(small(s, "TH_enable_MB")?) } else { None };
                splines.push(vivid::Spline { th_mode: small(s, "TH_enable_mode")?, th_mb, th: small(s, "TH_enable")?, th_delta1: small(s, "TH_enable_Delta1")?, th_delta2: small(s, "TH_enable_Delta2")?, strength: small(s, "enable_Strength")? })
            }
            v.push(vivid::Tone { target_max_pq: small(t, "targeted_system_display_maximum_luminance_pq")?, base, splines: (!splines.is_empty()).then_some(splines) })
        }
        m.tone = Some(v)
    }
    if let Some(c) = d.child("color_saturation") {
        let g = c.get("color_saturation_enable_gain").unwrap_or("");
        m.saturation = Some(g.split_whitespace().map(|x| x.parse::<u8>().with_context(|| format!("a gain of colour saturation \"{x}\""))).collect::<Result<_>>()?)
    }
    Ok(m)
}

/// The file of the payloads of HDR Vivid of every frame (empty where a frame has none).
pub fn vivid_to_xml(frames: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut root = Element::new("HDRVividDynamicMetadata").attr("standard", "T/UWA 005.1-2022").attr("frames", frames.len());
    for r in runs(frames.iter().map(|p| if p.is_empty() { vec![] } else { vec![p.clone()] })) {
        let m = vivid::Metadata::parse(&r.payloads[0]).with_context(|| format!("frame {}", r.from))?;
        root.push(Element::new("frames").attr("first", r.from).attr("count", r.count).with(element(&m)))
    }
    Ok(xml::write(&root, None).0)
}
/// The payloads of every frame of such a file; frames that it says nothing of have none.
pub fn vivid_from_xml(bytes: &[u8]) -> Result<Vec<Vec<u8>>> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "HDRVividDynamicMetadata", "<{}>: not a file of the dynamic metadata of HDR Vivid", root.name);
    let total: usize = small(&root, "frames")?;
    ensure!(total <= 50_000_000, "{total} frames");
    let mut out = vec![vec![]; total];
    for r in root.all("frames") {
        let (first, count): (usize, usize) = (small(r, "first")?, small(r, "count")?);
        ensure!(first.checked_add(count).is_some_and(|e| e <= total), "frames {first} to {} of {total}", first + count);
        let d = r.child("dynamic_metadata").with_context(|| format!("frames from {first}: no <dynamic_metadata>"))?;
        let p = metadata(d).and_then(|m| m.write()).with_context(|| format!("frames from {first}"))?;
        debug_assert_eq!(Kind::of(&p), Some(Kind::Vivid));
        for f in &mut out[first..first + count] {
            ensure!(f.is_empty(), "frames from {first}: a frame is said twice");
            *f = p.clone();
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// cm-hdrvivid: what is written is read again, frame by frame; what is wrong is said with its frames.
    #[test]
    fn the_xml_file_comes_back() {
        let a = vivid::Metadata {
            oriented: 5,
            system_start_code: 1,
            minimum_maxrgb_pq: 1,
            average_maxrgb_pq: 1800,
            variance_maxrgb_pq: 200,
            maximum_maxrgb_pq: 3500,
            tone: Some(vec![
                vivid::Tone {
                    target_max_pq: 2080,
                    base: Some(vivid::Base { m_p: 9000, m_m: 24, m_a: 900, m_b: 3, m_n: 10, k1: 1, k2: 1, k3: 2, delta_mode: 2, delta: 40 }),
                    splines: Some(vec![vivid::Spline { th_mode: 2, th_mb: Some(77), th: 1000, th_delta1: 12, th_delta2: 13, strength: 140 }, vivid::Spline { th_mode: 3, th_mb: None, th: 2000, th_delta1: 1, th_delta2: 2, strength: 3 }]),
                },
                vivid::Tone { target_max_pq: 2700, base: None, splines: None },
            ]),
            saturation: Some(vec![128, 100]),
        };
        let b = vivid::Metadata { maximum_maxrgb_pq: 2000, tone: None, saturation: None, ..a.clone() };
        let frames: Vec<Vec<u8>> = [Some(&a), Some(&a), None, Some(&b), Some(&b), Some(&a)].iter().map(|m| m.map_or(vec![], |m| m.write().unwrap())).collect();
        let x = vivid_to_xml(&frames).unwrap();
        let text = String::from_utf8_lossy(&x);
        assert_eq!(text.matches("<frames ").count(), 3, "{text}");
        assert!(text.contains("TH_enable_MB=\"77\""), "{text}");
        assert_eq!(vivid_from_xml(&x).unwrap(), frames);
        let bad = text.replace("maximum_maxrgb_pq=\"2000\"", "maximum_maxrgb_pq=\"5000\"");
        let e = format!("{:#}", vivid_from_xml(bad.as_bytes()).unwrap_err());
        assert!(e.contains("frames from 3") && e.contains("maximum_maxrgb_pq"), "{e}");
    }
}
