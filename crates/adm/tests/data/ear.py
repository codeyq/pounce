"""What ear-render makes of the file of tests/ear.rs: python -I ear.py FILE SCRATCH_FOLDER > ear.json (ear 2.1.0, BSD-3-Clause-Clear, in an environment of its own)."""
import json
import subprocess
import sys
from pathlib import Path

from ear.core import bs2051
from ear.fileio import openBw64, openBw64Adm

SLICE = 4800
file, scratch = Path(sys.argv[1]), Path(sys.argv[2])
render = Path(sys.executable).with_name("ear-render")

with openBw64Adm(str(file)) as f:
    adm = f.adm
    blocks = {o.audioObjectName: o.audioPackFormats[0].audioChannelFormats[0].audioBlockFormats for o in adm.audioObjects}
    bed = [c.audioBlockFormats[0].speakerLabel[0].split(":")[-1] for c in adm.audioObjects[0].audioPackFormats[0].audioChannelFormats]

out = {}
layouts = {n: bs2051.get_layout(n).channel_names for n in bs2051.layout_names}
for name in ("0+2+0", "0+5+0", "4+5+0", "4+7+0"):
    wav = scratch / f"ear-{name}.wav"
    subprocess.run([render, "-s", name, str(file), str(wav)], check=True)
    with openBw64(str(wav)) as f:
        out[name] = f.read(len(f))

def gains(at):
    """Of the loudspeakers of every layout; the sound has half of full scale."""
    return {n: [round(float(v) * 2, 5) + 0.0 for v in o[at]] for n, o in out.items()}

rows = {"bed": [], "places": [], "moving": []}
for n, speaker in enumerate(bed):
    rows["bed"].append({"speaker": speaker, **gains(n * SLICE + SLICE // 2)})
places = [b for k, b in blocks.items() if k.startswith("Place")]
for n, (b,) in enumerate(places):
    p = b.position
    place = {"azimuth": p.azimuth, "elevation": p.elevation, "distance": p.distance, "gain": b.gain, "width": b.width}
    rows["places"].append({**place, **gains((len(bed) + n) * SLICE + SLICE // 2)})
start = (len(bed) + len(places)) * SLICE
for part in (0.5, 1.0, 1.25, 1.5, 1.75):
    rows["moving"].append({"blocks": part, **gains(start + int(part * SLICE))})

print("{")
print('"tool": "EBU ADM Renderer (ear) 2.1.0, ITU-R BS.2127, BSD-3-Clause-Clear: ear-render -s LAYOUT",')
print('"moving": "one block at azimuth 30, then one at -110, interpolated: `blocks` is the time in blocks from the start",')
print('"layouts": ' + json.dumps(layouts) + ",")
names = list(rows)
for k in names:
    key = k if k != "moving" else "moved"
    print(f'"{key}": [\n' + ",\n".join(json.dumps(r) for r in rows[k]) + "\n]" + ("," if k != names[-1] else ""))
print("}")
