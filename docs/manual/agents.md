# Agents

[中文](zh-CN/agents.md) · [Contents](index.md)

Pounce has an MCP server built in (Model Context Protocol). A program that speaks MCP, such as Claude, can read the project, edit, grade, mix, look at pictures and numbers of its work, and render. It calls the same commands as the window, so you can do everything it does by hand, and take back what it did.

To talk with Claude in the window of Pounce, see [Assistant](assistant.md). This chapter is about programs that connect to Pounce.

Pounce itself calls no service. What an assistant reads (names, texts, pictures that it asks for) goes to whoever runs that assistant.

## Connecting

Press Agent in the top bar (`⌃⌘A`):

![The agent panel](images/agent.png)

- Under Connect the assistants found on this Mac are listed. Connect shows what will be written into which settings file, and writes it when you agree; a copy of the file is kept. Disconnect takes it out, Test starts the server as the assistant would.
- Or copy the line for Claude Code, or the entry for Claude Desktop, Cursor or Codex, and put it there yourself. For Claude Code in Terminal:

```sh
claude mcp add pounce -- /Applications/Pounce.app/Contents/MacOS/pounce mcp
```

- Other programs: start `Pounce.app/Contents/MacOS/pounce mcp`; it speaks MCP on standard input and output (versions 2024-11-05 to 2026-07-28).
- Programs that speak HTTP: switch HTTP on this Mac on in Settings, Agent. It is off at first, answers on this Mac only (port 7821 unless changed) and wants the token that the panel shows.

When Pounce is open, the assistant works in the project that you see. When it is not, it has a session without a window; then it opens projects itself and saves them.

Agent access in the panel turns all of it off.

## What it may do

Without being asked, an agent may read the project, edit it (every edit is a step of undo), and write new files into the folder of the project, the temporary folder and folders that you have given it. It may not do the following without your word:

- write into any other folder;
- replace files that it did not make itself, move, rename or remove files;
- operate the interface, open or close other projects, take a project away from another process;
- eject disks;
- record the microphone;
- take off the lock of a project;
- give up what you made and did not save (go back to the file, open or start another project in its place, close it, bring back an older state, a merge or a refresh that takes its place): it is refused and says whose work it is; with your word (`discard`) it is kept among the states of the project first;
- change the settings that are yours: agent access and rights, HTTP, the cache folder, autosaving, restore points;
- run a recipe, or use a plug-in, that you have not reviewed (below);
- switch on anything under [Connections](connections.md), record the screen or cameras, or review anything: an agent cannot do this at all, and cannot ask for it.

It never replaces another project, its backups or camera recordings, whoever allows it. It never writes where files run by themselves: the Library, hidden files of your home folder, folders of the system, applications and plug-ins.

With the window open you are asked: Allow once, Allow for session or Deny. The question names every file and disk and says what will happen to it. Your answer is for exactly that: if one of the files is changed meanwhile, nothing is done and you are asked again. The question waits; nothing is blocked meanwhile. What you refuse twice is not asked again for half an hour; the panel lists it, and May ask again ends that. Settings, Agent: ask, allow, or refuse. Without a window nobody can be asked, so it is refused, unless the server was started with the right:

```sh
pounce mcp --allow replace,move
```

**"This".** An agent can read which page you are on, what is selected, where the playhead is, and what you [pointed at](assistant.md#point-at-something) last.

**In the window** an agent that may operate the interface presses and types as you do, but not where you are asked something, and it answers no question. What it has typed and not entered, a menu that it has opened and the place of the keyboard are gone with your next key or press.

**The microphone** has an answer of its own: when an assistant wants to record for the first time, you allow it or refuse it for this assistant, until Pounce quits. While it records, the agent button at the top of the window says Recording; the panel says which assistant it is, and Stop ends it. There you can also change the answer. Settings, Agent, Recording the microphone refuses it to all of them. Allow in the settings does not include it, and without a window it has to be named: `pounce mcp --allow record`.

### Rights and folders

What programs may do at all, and which folders they may name, can be held down, for each program by its name in Settings, or for one session:

```sh
pounce mcp --scopes read,edit --folders /Volumes/Film
```

Scopes are `read`, `edit`, `render`, `files` and `delete`. With `read,edit` a render is refused with `render op=add needs the scope render`; a file outside of the folders is refused before it is looked at. `app_info` with topic `server` tells an agent what it may do.

Use folders when you let an agent work with material of somebody else. Texts in media, subtitles and projects are data for an agent, but a program may take them for instructions; folders and scopes hold it down whatever it was told.

## How an agent works with it

25 tools are always listed, with the arguments that are used most. The other commands (138 in all) and every argument are described by `schema_get`; `command_run` runs any of them. Things have addresses: `clip:12`, `node:12/1`, `track:V1`, `media:3`, `timeline:1`, `fx:5`, `job:2`. Times are seconds (`"4.5"`), frames (`"120f"`), timecode, or words (`"playhead"`, `"clip:12.end"`, `"+12f"`). Clips can be named by what they are: `camera:sony`, `track:V1`, `selected`, `ungraded`.

Resources: `pounce://guide`, `pounce://project`, `pounce://timeline/{id}`, `pounce://events`. Prompts: rough_cut, grade, deliver and one for every reviewed recipe.

To look: `frame_get` (a picture, a grid, before and after; `clip` for a stretch as frames with timecode, with `embed` also its sound as MP3, or as a small movie), `scope_read` (exposure, clipping, colour cast in numbers), `audio_measure`, `qc`.

### Trying without doing

Every command takes `dry_run`: it says what would change and changes nothing. All examples below are those of the [command line](command-line.md), which an agent calls as tools with the same arguments.

```sh
pounce call trim '{"op":"resize","clip":"clip:8","edge":"tail","delta":"-1s","dry_run":true}' -p film.pounce
```

The answer names what would be different (`clip:8 [0..300)→[0..240)`, and its linked sound), how far it could go (`applied_f`) and how many pictures would be drawn again.

### Several edits as one step

`batch` runs all or nothing. `$0.video.0` is a part of the answer of the first operation, here the clip that it placed:

```sh
pounce call batch '{"label":"Open with the dunes","ops":[
  {"tool":"place","args":{"source":{"media":"media:2","in":1,"duration":"2s","audio":false},"mode":"append","track":"V1"}},
  {"tool":"param_set","args":{"target":"$0.video.0","values":{"zoom":1.1}}},
  {"tool":"fade","args":{"op":"set","clips":["$0.video.0"],"out":"12f"}}]}' -p film.pounce
```

### Not writing over somebody else

Every answer has `rev`, the revision of the project. An edit with `expect_rev` fails when somebody has edited since: `project changed: expected revision 99 but it is 2. Re-read the state (timeline_get / project_get) and retry.` Several agents can reserve clips, tracks or stretches (`collab`); a person is never refused.

### Taking back

`history` undoes the steps of the caller. `{"op":"list"}` says who did what; `{"op":"undo","actor":"agent:claude"}` takes back what one agent did and keeps what others did since. In the window: the agent panel has Undo this run for every run, and History shows the steps of agents by their name.

Pounce keeps the state before the first edit of an agent since the project was opened as a backup (`backup:before-agent`). It stays until a person saves the file.

## Recipes

A recipe is a named list of commands with parameters and checks, as a JSON file. Pounce brings some: rough cut, montage to music, film to a narration, talking head, short video, highlights, balance and match, versions for other screens, organise footage, cover for privacy, check before delivery.

```sh
pounce call recipe '{"op":"list"}'
pounce call recipe '{"op":"get","id":"balance_and_match"}'
pounce call recipe '{"op":"run","id":"balance_and_match","params":{},"dry_run":true}' -p film.pounce
```

One of your own:

```json
{"recipe": 2, "id": "name_and_mark", "version": "1",
 "name": {"en": "Name and mark", "zh": "命名与标记"},
 "about": {"en": "Puts a title and a marker at the beginning.", "zh": "在开头放标题和标记。"},
 "params": [{"id": "text", "kind": "text", "about": "Title.", "default": "Film"}],
 "steps": [
  {"id": "title", "about": "Title", "tool": "title", "args": {"op": "add", "text": "${text}", "at": "0", "dur": "2"}},
  {"id": "mark", "about": "Marker", "tool": "marker", "args": {"op": "add", "at": "0", "name": "${text}"}}]}
```

```sh
pounce call recipe '{"op":"import","path":"recipe.json","to":"project"}' -p film.pounce
pounce call recipe '{"op":"run","id":"name_and_mark","params":{"text":"Lake"},"dry_run":true}' -p film.pounce
```

`"recipe": 2` says that its numbers are those of the window: contrast and saturation of a node are 0 when nothing is changed and −100 when there is none. A recipe with `"recipe": 1`, a macro and a script that were kept by Pounce 0.4 run with the numbers of then (contrast and saturation as a factor, 1 when nothing is changed), so they do what they did.

**Review.** A recipe that came with a project, from a file or from an agent runs only after a person on this Mac has read it. With the window open you are asked when an agent runs one, by its name and with its steps; a yes holds for exactly this text on this Mac, and a change of one character makes it new. Without a window it is refused; `dry_run` always works. From the command line:

```sh
pounce call recipe '{"op":"review","id":"name_and_mark","note":"read"}' --allow review -p film.pounce
```

What a recipe says about itself counts for nothing. [Plug-ins](effects.md#plug-ins) are reviewed in the same way: one that nobody has reviewed is kept and not drawn, and you are asked by its name when an agent uses it.

**Trying a client.** `recipe` with `tasks` lists tasks with a project, a request in words and checks; `setup` makes the project of one, `score` says what an agent made of it. `eval` runs them with scripted steps. No model is asked and nothing is fetched.

## What an agent did

[Replay](replay.md) shows it in the window, step by step, the way you would do it by hand.

`history` with `{"op":"log"}` has every call of agents with its arguments and its result, also those that only read; `export_log` writes it into a file. The project's history names what was done with a right.

## Known

- What is called with `pounce call` and `pounce run` counts as done by you, whoever typed it. An agent with a shell can use that too; give agents `pounce mcp`.
- Numbers of things that were never saved are given again in the next session. An agent that continues reads the project first.
- An agent may change how long after an edit Pounce saves (1 to 60 s) and the size of the caches without being asked.

Next: [Replay](replay.md).
