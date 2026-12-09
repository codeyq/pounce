# Command line

[中文](zh-CN/command-line.md) · [Contents](index.md)

The program in the bundle is also a command. To call it by its name:

```sh
alias pounce=/Applications/Pounce.app/Contents/MacOS/pounce
```

`pounce help` lists everything below. No window is opened except by `pounce` and `pounce files…`.

| Command | What it does |
|---|---|
| `pounce [files]` | Opens the application, with projects or media |
| `pounce call TOOL '{json}' -p film.pounce` | Runs one command |
| `pounce run -p film.pounce < steps` | Runs many commands in one session, one JSON object on each line |
| `pounce render -p film.pounce …` | Renders without a window |
| `pounce shot OUT.png -p film.pounce …` | A picture of the interface without a window |
| `pounce probe FILE` | What a media file holds |
| `pounce tools [NAME]` | All commands, or one with its arguments |
| `pounce mcp` | The server for agents ([Agents](agents.md)) |

What is done here counts as done by you: files are replaced with `overwrite`, and nothing is asked. With `-p` the project is opened before and saved after when something was changed.

## Finding a command

```sh
pounce tools                                    # 138 names with what each can do
pounce tools trim                               # the description and the arguments
pounce call schema_get '{"kind":"effects"}'     # effects; also effect, transitions, spaces, presets, params
```

`schema_get` also knows `errors`, `blend_modes` and the parameters of clips, nodes, titles and tracks (`"kind":"params","id":"node"`).

## Making a film

`steps.jsonl`:

```json
{"tool":"media_import","args":{"paths":["lake.mp4","dunes.mov","voice.wav"]}}
{"tool":"timeline","args":{"op":"from_media","media":["media:1","media:2"],"name":"Cut 1"}}
{"tool":"title","args":{"op":"add","text":"Two places","at":"0.5","dur":"2"}}
```

```sh
pounce run -p film.pounce --new < steps.jsonl
pounce call timeline_get '{}' -p film.pounce
```

`--new` makes the project; without it a name that does not exist is an error, so that a typing error makes no file. Each line that worked is reported with its time; when one fails the exit code is not 0, the others are saved, and the answer says where what could not be saved is kept.

A changed value, a marker, a look:

```sh
pounce call param_set '{"target":"node:8/1","values":{"exposure":0.3}}' -p film.pounce
pounce call marker '{"op":"add","at":"1","name":"Look here"}' -p film.pounce
pounce call frame_save '{"op":"frame","at":"2","path":"frame.png"}' -p film.pounce
pounce call scope_read '{"at":["2"],"format":"compact"}' -p film.pounce
```

The last one answers with a line such as `luma p5 0.22 median 0.378 p95 0.731 | clipped 0/0.453 % | cast cb +0.029 cr -0.018`.

In a project that the window has open too, the command line can read, and change it only under another name, or after `project` with `take_over`.

## Rendering

```sh
pounce render -p film.pounce --preset png16 --out frames/f.png --from 2 --to 2.2
pounce render -p film.pounce --out still.png --settings '{"kind":"still"}' --from 2
pounce render -p film.pounce --preset youtube_4k --out film.mp4
pounce render -p film.pounce --queue --json
```

`--preset` takes the names of `pounce call render_preset '{"op":"list"}'`; `--settings` and `--values` change single settings. `--queue` renders the jobs that wait in the project. `--timeline` chooses one, `--overwrite` replaces a file. With `--json` every change of state is a line: `{"event":"progress","job":"job:15","frame":3,"frames":5,"percent":60.0,"fps":2.2,"eta_s":0.9,…}`.

Without `--from` and `--to` the whole timeline (or in to out) is rendered: a picture sequence of a film of 4K is many gigabytes.

Exit codes: 0 everything is there; 1 nothing was begun; 2 a render failed or was cancelled. Control-C, or the signal TERM, cancels it cleanly; finished pictures of a sequence stay. The project is not written.

## Pictures of the interface

```sh
pounce shot color.png -p film.pounce --page color --lang en --size 1728x1117
pounce shot pages -p film.pounce --lang zh --size 1440x900
pounce shot edit.png -p film.pounce --page edit --theme light
```

The second form, with a folder, makes one picture of each page. `--scale` sets the pixels of a point, `--script FILE` does steps first, one on each line: `click PATH`, `drag PATH dx dy`, `key cmd+right`, `type text`, `wait 2`. Nothing is saved into the project.

## What a file holds

`pounce probe clip.mov` prints container, streams, sizes, rate, depth, colour tags, timecode and the metadata that cameras write, as JSON. It opens no project.

## A folder of its own

```sh
export POUNCE_HOME=/tmp/pounce-trial
```

Settings, LUTs, recent projects, unsaved work and caches are then kept there, so a script leaves your own library alone.

Next: [Keyboard](keys.md).
