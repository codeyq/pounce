// Queues the active timeline in the presets of args.presets, without starting them.
const made = (args.presets || ["h264_1080"]).map((p) => pounce.render.add({ preset: p, start: false }).job);
made;
