# Puts the camera in front of the names of the media that know theirs: one undo step.
ops = []
for m in pounce.media_get(limit=1000)["items"]:
    camera = (m.get("camera") or "").strip()
    if camera and not m["name"].startswith(camera):
        ops.append({"tool": "media_set", "args": {"op": "set", "ids": [m["id"]], "values": {"name": camera + " " + m["name"]}}})
if ops:
    pounce.batch(ops=ops, label="Names by camera")
print(len(ops), "renamed")
