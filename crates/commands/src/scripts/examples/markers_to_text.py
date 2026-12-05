# Prints the markers of the active timeline as lines: timecode, name, note.
for m in pounce.marker.list()["markers"]:
    print(m["at"]["tc"], m["name"], m["note"])
