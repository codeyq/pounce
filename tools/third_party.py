#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.md: the licences of the crates that Pounce is linked of, as their own packages give them.

    tools/third_party.py            writes the file
    tools/third_party.py --check    1 when it is not what would be written

A crate that has no licence file in its package is listed with the MIT text, with the authors that its package names (they offer it under MIT as one of their licences).
"""
import glob, json, os, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-LICENSES.md"
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

# publications that numbers of colour and tables of codecs came from or were checked against: name, where, for what, the file of its licence in assets/licenses
COLOUR = [
    ("colour-science", "https://github.com/colour-science/colour", "curves, gamuts and patches of charts, checked", "colour-science.txt"),
    ("OpenColorIO and its ACES configurations", "https://github.com/AcademySoftwareFoundation/OpenColorIO", "tonescale of ACES 2 and its test values, parameters of curves, transforms and built-in styles of configurations, the grading transforms and readers of files, test files and values; the configurations it has built in are part of Pounce", "opencolorio.txt"),
    ("ACES", "https://github.com/aces-aswf", "tonescale, output presets, gamut compression, camera spaces, names of transforms, schema and examples of AMF (tests)", "aces-apache-2.0.txt"),
    ("ACES 1.3", "https://github.com/ampas/aces-dev", "camera matrices, gamut compression", "aces-dev-1.3.txt"),
    ("dlogm-dctl", "https://github.com/jens-krause/dlogm-dctl", "measurements of D-Log M", "dlogm-dctl.txt"),
    ("utility-dctls", "https://github.com/thatcherfreeman/utility-dctls", "curves, checked", "utility-dctls.txt"),
    ("MediaInfoLib", "https://github.com/MediaArea/MediaInfoLib", "names of the metadata that Sony cameras write", "mediainfo.txt"),
    ("pyaaf2", "https://github.com/markreidvfx/pyaaf2", "the model of AAF: classes, properties, types and their numbers", "pyaaf2.txt"),
    ("telemetry-parser", "https://github.com/AdrianEddy/telemetry-parser", "names and numbers of the motion that cameras record, and how they are scaled", "telemetry-parser.txt"),
    ("gpmf-parser", "https://github.com/gopro/gpmf-parser", "the GPMF documentation of GoPro", "gpmf-parser.txt"),
    ("CLDR, Unihan and the Universal Declaration of Human Rights in Unicode", "https://www.unicode.org", "how frequent characters are in Chinese, Korean and Japanese", "unicode-3.0.txt"),
    ("The Unicode Character Database 15.1", "https://www.unicode.org/ucd", "canonical decompositions, the compositions that are left out and the combining classes, by which letters and their marks are composed on paper", "unicode-3.0.txt"),
    ("minimp3", "https://github.com/lieff/minimp3", "code tables, bands and window of MP3", "minimp3.txt"),
    ("Alembic", "https://github.com/alembic/alembic", "the layout of Ogawa archives and what their schemas mean", "alembic.txt"),
    ("OpenUSD", "https://github.com/PixarAnimationStudios/OpenUSD", "the layout of binary USD files and what its schemas mean", "openusd.txt"),
    ("ufbx", "https://github.com/ufbx/ufbx", "what the numbers of keys, cameras, scales that are handed down, shapes and skins of dual quaternions of FBX files mean", "ufbx.txt"),
    ("gomcu", "https://github.com/chabad360/gomcu", "buttons, lamps and displays of Mackie Control", "gomcu.txt"),
    ("libMackieControl", "https://github.com/Do-sth-sharp/libMackieControl", "knobs and wheel of Mackie Control", "libmackiecontrol.txt"),
    ("swift-midi-controlsurfaces", "https://github.com/orchetect/swift-midi-controlsurfaces", "zones, ports and displays of HUI", "swift-midi-controlsurfaces.txt"),
    ("OpenEXR and its sample images", "https://github.com/AcademySoftwareFoundation/openexr", "how the samples of a deep tile are laid out; the deep sample images that reading and compositing deep files are checked against", "openexr.txt"),
    ("OpenJPH 0.26.0", "https://github.com/aous72/OpenJPH", "how its block coder of HTJ2K decodes, read; the VLC tables of ITU-T T.814 Annex C compared with its own; the CAP marker as it writes it", "openjph.txt"),
    ("OpenJPEG 2.5.4", "https://github.com/uclouvain/openjpeg", "the limits of the cinema and IMF profiles of JPEG 2000 as it checks them, and how it reads HT packet headers, read", "openjpeg.txt"),
    ("CineForm SDK", "https://github.com/gopro/cineform-sdk", "the codebooks of CineForm (Common/table9.inc, table17.inc, table18.inc), copied; what its decoder does, read and written again in Rust", "cineform-sdk.txt"),
    ("Codestreams of ITU-T T.803 | ISO/IEC 15444-4", "https://github.com/uclouvain/openjpeg-data", "conformance codestreams of JPEG 2000 that the tests of pn-j2k decode", "jpeg2000-conformance.txt"),
    ("asdcplib 2.13.3", "https://github.com/cinecert/asdcplib", "the two labels of MXF Interop (OP-Atom and SubDescriptors of their earlier versions) and how a reader tells MXF Interop from SMPTE; labels, encrypted triplets and the derivation of the integrity key of SMPTE ST 429-6, read", "asdcplib.txt"),
    ("ClairMeta 1.6.3", "https://github.com/Ymagis/ClairMeta", "how the sealed block of a key delivery message (SMPTE ST 430-1) is laid out, read", "clairmeta.txt"),
    ("c2pa-rs 0.92.5", "https://github.com/contentauth/c2pa-rs", "what a checker of content credentials (C2PA) asks of the parts of a manifest, read", "c2pa-rs.txt"),
]

# interfaces that Pounce speaks with programs of others, written after the headers that declare them: name, where, for what, the file of its licence in assets/licenses
INTERFACES = [
    ("sony-camera-ptp 0.2.0", "https://crates.io/crates/sony-camera-ptp", "the codes and the order of questions of Sony's Camera Control PTP, read", "sony-camera-ptp.txt"),
    ("image-capture 0.1.0", "https://crates.io/crates/image-capture", "what the two parts of an answer of ImageCaptureCore to a PTP command are, read", "image-capture.txt"),
    ("VST 3 SDK 3.8.1", "https://github.com/steinbergmedia/vst3sdk", "the interfaces of VST3 plug-ins (tables of methods, ids, structures and constants of pluginterfaces) and the format of .vstpreset files", "vst3-sdk.txt"),
    ("OpenFX", "https://github.com/AcademySoftwareFoundation/openfx", "the binary interface of OpenFX 1.5 that plug-ins are hosted by (its headers, written again in Rust and in the C of the plug-ins of the tests; the tests build its examples, which are part of the source and not of the program) and the names of the colourspaces of its native configuration", "openfx.txt"),
]

# programs in C that are compiled into Pounce from a package that holds their source, and nothing else: package, its name, version, licence, where, for what, files of the package
COMPILED = [
    ("hwcodec-dav1d-src", "dav1d", "1.5.4", "BSD-2-Clause", "https://code.videolan.org/videolan/dav1d", "decodes AV1", ["COPYING", "doc/PATENTS"]),
    ("hwcodec-svt-av1-src", "SVT-AV1", "4.2.0", "BSD-3-Clause-Clear", "https://gitlab.com/AOMediaCodec/SVT-AV1", "writes AV1", ["LICENSE.md", "LICENSE-BSD2.md", "PATENTS.md", "third_party/fastfeat/LICENSE"]),
    ("hwcodec-libvpx-src", "libvpx", "1.15.2", "BSD-3-Clause", "https://chromium.googlesource.com/webm/libvpx", "writes VP9", ["LICENSE", "PATENTS"]),
]


def metadata():
    return json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=ROOT, capture_output=True, text=True, check=True).stdout)


def linked():
    m = metadata()
    packages, nodes = {p["id"]: p for p in m["packages"]}, {n["id"]: n for n in m["resolve"]["nodes"]}
    root = next(p["id"] for p in m["packages"] if p["name"] == "pounce")
    seen, todo = set(), [root]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] in (None, "normal") for k in d["dep_kinds"])]
    return sorted((packages[i] for i in seen if packages[i].get("source")), key=lambda p: (p["name"], p["version"]))


def texts(p):
    d = os.path.dirname(p["manifest_path"])
    out = []
    for f in sorted(glob.glob(d + "/*")):
        if os.path.basename(f).upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")) and os.path.isfile(f):
            out.append((os.path.basename(f), open(f, encoding="utf-8", errors="replace").read().strip()))
    return out


def main():
    crates = linked()
    same = {}
    for p in crates:
        for name, t in texts(p):
            same.setdefault(" ".join(t.split()), [name, t, []])[2].append(f"{p['name']} {p['version']}")
    lines = [
        "# Third-party licences",
        "",
        "Pounce itself is under the license in [LICENSE](LICENSE). It is linked of the crates below, each under its own licence (where several are offered, Pounce uses it under the first that is named MIT, Apache-2.0, Zlib or BSD). This file is made by `tools/third_party.py`.",
        "",
        "| Crate | Version | License | Source |",
        "|---|---|---|---|",
    ]
    for p in crates:
        lines.append(f"| {p['name']} | {p['version']} | {p['license']} | {p.get('repository') or ''} |")
    lines += ["", "## Texts", ""]
    for name, t, who in sorted(same.values(), key=lambda x: x[2][0]):
        lines += [f"### {', '.join(who)} ({name})", "", "```text", t, "```", ""]
    bare = [p for p in crates if not texts(p)]
    if bare:
        authors = sorted({re.sub(r"\s*<[^>]*>", "", a) for p in bare for a in p["authors"]})
        lines += ["### Crates without a licence file in their package", "", ", ".join(f"{p['name']} {p['version']}" for p in bare) + ".", ""]
        lines += ["Copyright (c) " + ("; ".join(authors) if authors else "the authors named in the repository above"), "", "```text", MIT, "```", ""]
    where = {p["name"]: pathlib.Path(p["manifest_path"]).parent / "upstream" for p in metadata()["packages"]}
    lines += ["## Compiled in", "", "These are compiled into Pounce from the source that they are published as.", "", "| Name | Version | License | Source |", "|---|---|---|---|"]
    lines += [f"| {name} | {version} | {licence} | {url} |" for _, name, version, licence, url, _, _ in COMPILED]
    lines.append("")
    for package, name, version, _, _, what, files in COMPILED:
        for f in files:
            lines += [f"### {name} {version} ({what}): {f}", "", "```text", (where[package] / f).read_text(encoding="utf-8").strip(), "```", ""]
    d = ROOT / "crates/dnx"
    read = lambda f: f.read_text(encoding="utf-8").strip()
    lines += ["## A part of Pounce under another licence", "", "The DNxHD and DNxHR decoder (`crates/dnx`, in the source of this version of Pounce) is under the GNU Lesser General Public License, version 2.1 or later.", ""]
    notice = read(d / "NOTICE.md").split("\n", 1)[1].replace("[LICENSE](LICENSE)", "the text below").replace("[DEVELOPING](../../docs/DEVELOPING.md)", "docs/DEVELOPING.md")
    lines += [notice.strip(), "", "```text", read(d / "LICENSE"), "```", ""]
    lines += ["## Interfaces", "", "Pounce hosts plug-ins of other makers through these interfaces; what it says of them is written after their headers. No code of these packages is linked.", ""]
    for name, url, what, f in INTERFACES:
        lines += [f"### {name}", "", f"{url} ({what})", "", "```text", read(ROOT / "assets/licenses" / f), "```", ""]
    lines += ["VST is a registered trademark of Steinberg Media Technologies GmbH.", ""]
    lines += ["## Numbers and methods", "", "Numbers of colour spaces and cameras, how they are rendered, tables of codecs and of control surfaces were taken from or checked against these publications. The code of Pounce is its own.", ""]
    for name, url, what, f in COLOUR:
        lines += [f"### {name}", "", f"{url} ({what})", "", "```text", read(ROOT / "assets/licenses" / f), "```", ""]
    text = "\n".join(lines).rstrip() + "\n"
    if "--check" in sys.argv:
        ok = OUT.exists() and OUT.read_text(encoding="utf-8") == text
        print("in sync" if ok else "THIRD-PARTY-LICENSES.md is out of date (run tools/third_party.py)")
        return 0 if ok else 1
    OUT.write_text(text, encoding="utf-8")
    print(f"{len(crates)} crates, {len(same)} texts, {len(bare)} without a file; {len(text)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
