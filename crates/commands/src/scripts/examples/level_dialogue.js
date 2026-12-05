// Sets the faders of the audio tracks whose name begins with the word in args.name (default: Dialogue) to args.db (default: -3): one undo step.
const word = (args.name || "Dialogue").toLowerCase();
const db = args.db === undefined ? -3 : args.db;
const tracks = pounce.timeline_get().tracks.filter((t) => t.track.startsWith("A") && (t.name || "").toLowerCase().startsWith(word));
if (tracks.length) {
  pounce.batch({ ops: tracks.map((t) => ({ tool: "param_set", args: { target: "track:" + t.track, values: { volume: db } } })), label: "Level of " + word });
}
tracks.length;
