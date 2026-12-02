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
    ("OpenColorIO and its ACES configurations", "https://github.com/AcademySoftwareFoundation/OpenColorIO", "tonescale of ACES 2 and its test values, parameters of curves", "opencolorio.txt"),
    ("ACES", "https://github.com/aces-aswf", "tonescale, output presets, gamut compression, camera spaces", "aces-apache-2.0.txt"),
    ("ACES 1.3", "https://github.com/ampas/aces-dev", "camera matrices, gamut compression", "aces-dev-1.3.txt"),
    ("dlogm-dctl", "https://github.com/jens-krause/dlogm-dctl", "measurements of D-Log M", "dlogm-dctl.txt"),
    ("utility-dctls", "https://github.com/thatcherfreeman/utility-dctls", "curves, checked", "utility-dctls.txt"),
    ("MediaInfoLib", "https://github.com/MediaArea/MediaInfoLib", "names of the metadata that Sony cameras write", "mediainfo.txt"),
    ("minimp3", "https://github.com/lieff/minimp3", "code tables, bands and window of MP3", "minimp3.txt"),
]


def linked():
    m = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=ROOT, capture_output=True, text=True, check=True).stdout)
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
    d = ROOT / "crates/dnx"
    read = lambda f: f.read_text(encoding="utf-8").strip()
    lines += ["## A part of Pounce under another licence", "", "The DNxHD and DNxHR decoder (`crates/dnx`, in the source of this version of Pounce) is under the GNU Lesser General Public License, version 2.1 or later.", ""]
    notice = read(d / "NOTICE.md").split("\n", 1)[1].replace("[LICENSE](LICENSE)", "the text below").replace("[DEVELOPING](../../docs/DEVELOPING.md)", "docs/DEVELOPING.md")
    lines += [notice.strip(), "", "```text", read(d / "LICENSE"), "```", ""]
    lines += ["## Numbers and methods", "", "Numbers of colour spaces and cameras, how they are rendered, and tables of codecs were taken from or checked against these publications. The code of Pounce is its own.", ""]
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
