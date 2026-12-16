# Keyboard

[中文](zh-CN/keys.md) · [Contents](index.md)

This page is generated from the table of commands by `tools/gen_manual.py`. It lists all commands and their default keys. Commands without a default key are in the menus and in the command palette (`⌘K`); every command can be given a key.

- `⌘K` opens the command palette: type a name in English or Chinese to find and run any command.
- Hold `⌘/` for the names and shortcuts of everything on screen.
- Keys are changed, searched and saved to a file in Settings, section Shortcuts. There are also sets of keys like those of Premiere Pro, Final Cut Pro and DaVinci Resolve.
- `1` to `9` (Number) cut to an angle of the chosen multicam clip, else they give stars and labels to photos and to items of the Pool. What other keys do on the Photo page is in [Photos](photos.md#keys).
- Signs: `⌘` Command, `⌥` Option, `⌃` Control, `⇧` Shift, `⌫` Backspace, `↩` Return, `⎋` Esc, `⇥` Tab, `↖` Home, `↘` End.

## Keys that do something else while they are held

A tap is the command of the table; held, the key does what stands here until it is let go.

| Key | Command | While held |
|---|---|---|
| `B` | Split | A press splits the clip under the pointer |
| `T` | Ripple trim | Every edge that is dragged ripples |
| `Y` | Slip | Dragging a clip anywhere slips it |
| `U` | Slide | Dragging a clip anywhere slides it |
| `⇧X` | Choose range | Dragging over the tracks chooses a range of time |
| `0` | Focus | Sound: the upper half of a track chooses a range, the lower half moves clips |
| `⇧N` | Linked selection | Links are ignored, also in the middle of a drag |
| `⇧S` | Skimming | Skims as long as it is held |
| `Z` | Zoom to fit | Dragging a rectangle zooms to it |
| `Space` | Play / stop | Dragging moves the view |
| `'` | Pick colour | A press in the viewer picks a colour for the subject |
| `C` | Compare | Compare with the reference while it is held |
| `P` | Bypass everything | The picture without grades and effects while it is held |
| `H` | Show key | The key of the subject while it is held |
| `⌘/` | Keyboard overview | Names and shortcuts of everything on screen |
| `⌥⌘` | Point at something | What is under the pointer is framed and named; a click asks about it |

## Objects and selection

| Keys | Command | Id |
|---|---|---|
| `⌘A` | Select all | `selection.all` |
| `⇧⌘A` | Deselect | `selection.none` |
| `⎋` | Cancel / one level up | `selection.up` |
| `⇧↑` | Extend to previous | `selection.extendPrev` |
| `⇧↓` | Extend to next | `selection.extendNext` |
| `⇧P` | Select nearest edit | `selection.nearestEdit` |
| `⇧D` | Select nearest clip | `selection.nearestClip` |
| `⇧⌘↓` | Select forward on the track | `selection.forward` |
| `⇧⌘↑` | Select backward on the track | `selection.back` |
| `⌥⌘↓` | Select forward on all tracks | `selection.forwardAll` |
| `⌥⌘↑` | Select backward on all tracks | `selection.backAll` |
| `⌥↑` | Selection to the track above | `selection.above` |
| `⌥↓` | Selection to the track below | `selection.below` |
| `⇧H` | Edit: both sides, out or in | `selection.side` |
| `⌥H` | Edit: picture and sound, picture or sound | `selection.av` |
| `⇧R` | Last selection | `selection.restore` |
| `⇥` | Next parameter | `param.next` |
| `⇧⇥` | Previous parameter | `param.prev` |
| `↩` | Rename / edit value | `object.edit` |
| `⌘↩` | Open | `object.open` |
| `⌫` | Remove | `object.remove` |
| `⇧⌫` | Remove and close | `object.removeClose` |
| `D` | Enable / disable | `object.enable` |
| `S` | Solo | `object.solo` |
| `R` | Reset | `object.reset` |
| `⌘X` | Cut | `object.cut` |
| `⌘C` | Copy | `object.copy` |
| `⌘V` | Paste | `object.paste` |
| `⇧⌘V` | Paste insert | `object.pasteInsert` |
| `⌥⌘V` | Paste onto | `object.pasteOnto` |
| `⌥↩` | Move, trim or size by a number | `clip.byNumber` |
| `⌘D` | Duplicate | `object.duplicate` |
| `[` | Nudge back | `object.nudgeBack` |
| `]` | Nudge forward | `object.nudgeForward` |
| `⇧[` | Nudge back, careful | `object.nudgeBackFine` |
| `⇧]` | Nudge forward, careful | `object.nudgeForwardFine` |
| `⌘[` | Nudge back, stepped | `object.nudgeBackStepped` |
| `⌘]` | Nudge forward, stepped | `object.nudgeForwardStepped` |
| `⌃↩` | Menu of the subject | `menu.subject` |
| `⇧⌘/` | Why | `object.why` |
| `⌥⌘C` | Copy address | `object.address` |
| `M` | Add marker | `marker.add` |
| `A` | Set keyframe | `keyframe.set` |
| `⌥K` | Keyframe rows | `keyframe.rows` |

Without a default key: Expression, Switch on or unlock what is in the way, Type again, End solo, Remove attributes, Label colour, Dialogue role, Music role, Effects role, Ambience role, B-roll role, Titles role, No role, Select clips of this role, Solo role, Flag orange, Flag apricot, Flag yellow, Flag lime, Flag olive, Flag green, Flag teal, Flag navy, Flag blue, Flag purple, Flag violet, Flag pink, Flag tan, Flag beige, Flag brown, Flag chocolate, Clear flags, Note, Add clip marker, Draw arrow, Draw line, Draw ellipse, Draw rectangle, Draw freehand, Clear drawing, Stop drawing, Chapter, Picture at the playhead, Copy chapters, Add chapter bar, Separate axes, Show only this parameter, Linear, Hold, Ease in, Ease out, Ease both, Bézier, Free curve, Motion path, Back, Bounce, Elastic, Spring, Reverse keyframes, Keyframes as a table, Loop keyframes, Ping-pong, Repeat onwards.

## Time and playback

| Keys | Command | Id |
|---|---|---|
| `Space` | Play / stop | `play.toggle` |
| `⇧Space` | Play reverse | `play.reverse` |
| `J` | Shuttle back | `play.shuttleBack` |
| `K` | Stop | `play.stop` |
| `⇧K` | Stop and return | `play.return` |
| `⌃J` | Play again | `play.again` |
| `L` | Shuttle forward | `play.shuttleForward` |
| `⇧L` | Half-speed audition | `play.half` |
| `⌃L` | Fast review | `play.review` |
| `←` | Back one frame | `step.back` |
| `→` | Forward one frame | `step.forward` |
| `⇧←` | Back a tenth of a frame | `step.backFine` |
| `⇧→` | Forward a tenth of a frame | `step.forwardFine` |
| `⌘←` | Back one second | `step.backStepped` |
| `⌘→` | Forward one second | `step.forwardStepped` |
| `I` | Mark in | `mark.in` |
| `O` | Mark out | `mark.out` |
| `X` | Mark extent | `mark.extent` |
| `⌥X` | Clear in and out | `mark.clear` |
| `/` | Play around | `play.around` |
| `⇧/` | Play in to out | `play.inOut` |
| `⌘L` | Loop | `play.loop` |

Without a default key: Play slower, Play faster, Mark sound in, Mark sound out, Loop around the edit, Audio scrubbing.

## Going to places

| Keys | Command | Id |
|---|---|---|
| `↑` | Previous | `selection.prev` |
| `↓` | Next | `selection.next` |
| `⌘↑` | First | `selection.first` |
| `⌘↓` | Last | `selection.last` |
| `⌥←` | Go back | `go.back` |
| `⌥→` | Go forward | `go.forward` |
| `F` | Find source | `go.source` |
| `⇧F` | Reveal in pool | `go.reveal` |
| `=` | Go to timecode | `go.timecode` |
| `⇧=` | Forward by timecode | `go.timecodePlus` |
| `-` | Back by timecode | `go.timecodeMinus` |
| `⇧I` | Go to in | `go.in` |
| `⇧O` | Go to out | `go.out` |
| `↖` | Go to start | `go.start` |
| `↘` | Go to end | `go.end` |
| `⇧M` | Next marker | `marker.next` |
| `⌥M` | Previous marker | `marker.prev` |
| `⇧A` | Next keyframe | `keyframe.next` |
| `⌥A` | Previous keyframe | `keyframe.prev` |

Without a default key: Find in timeline, Next use.

## Editing

| Keys | Command | Id |
|---|---|---|
| `B` | Split | `cut.split` |
| `⇧B` | Split all tracks | `cut.splitAll` |
| `⌥B` | Join through edit | `cut.join` |
| `Q` | Trim head to playhead | `trim.head` |
| `W` | Trim tail to playhead | `trim.tail` |
| `⌥Q` | Trim head, leave gap | `trim.headOpen` |
| `⌥W` | Trim tail, leave gap | `trim.tailOpen` |
| `E` | Extend edit | `trim.extend` |
| `⇧E` | Extend edit, ripple | `trim.extendRipple` |
| `⌥E` | Extend edit, leave gap | `trim.extendOpen` |
| `T` | Ripple trim | `trim.ripple` |
| `Y` | Slip | `trim.slip` |
| `U` | Slide | `trim.slide` |
| `⇧X` | Choose range | `range.pick` |
| `0` | Focus | `range.focus` |
| `⌥⌫` | Remove range | `range.remove` |
| `⌥⇧⌫` | Remove range and close | `range.removeClose` |
| `⌘T` | Add transition | `transition.add` |
| `⇧⌘T` | Cut / dissolve / smooth cut | `transition.toggle` |
| `⌥⌘L` | Link / unlink | `clip.link` |
| `⌘R` | Speed | `clip.speed` |
| `⌥F` | Freeze frame | `clip.freeze` |
| `⌃G` | Make compound clip | `clip.compound` |
| `⌃⇧G` | Decompose | `clip.decompose` |
| `1` | Number 1 | `number.1` |
| `2` | Number 2 | `number.2` |
| `3` | Number 3 | `number.3` |
| `4` | Number 4 | `number.4` |
| `5` | Number 5 | `number.5` |
| `6` | Number 6 | `number.6` |
| `7` | Number 7 | `number.7` |
| `8` | Number 8 | `number.8` |
| `9` | Number 9 | `number.9` |
| `⌃1` | Target track V1 | `target.v1` |
| `⌃2` | Target track V2 | `target.v2` |
| `⌃3` | Target track V3 | `target.v3` |
| `⌃4` | Target track V4 | `target.v4` |
| `⌃5` | Target track V5 | `target.v5` |
| `⌃6` | Target track V6 | `target.v6` |
| `⌃7` | Target track V7 | `target.v7` |
| `⌃8` | Target track V8 | `target.v8` |
| `⌃⌥1` | Target track A1 | `target.a1` |
| `⌃⌥2` | Target track A2 | `target.a2` |
| `⌃⌥3` | Target track A3 | `target.a3` |
| `⌃⌥4` | Target track A4 | `target.a4` |
| `⌃⌥5` | Target track A5 | `target.a5` |
| `⌃⌥6` | Target track A6 | `target.a6` |
| `⌃⌥7` | Target track A7 | `target.a7` |
| `⌃⌥8` | Target track A8 | `target.a8` |
| `⌃T` | Add title | `title.add` |

Without a default key: Five frames earlier, Five frames later, Close gap, Close all gaps, Insert gap, Mark gap, Fill gap, Fill gap with speed, Cut out range, Swap with next, Swap with previous, Split at scenes, Split at scenes, handles stand still, Add transition to all edits, Start transition at the cut, Centre transition on the cut, End transition at the cut, Select transitions with too little media, Fit transition to spare media, Trim clips for spare media, Replace all transitions by this one, Wipe by what passes, Make default transition, Reverse, Fill the gap, Slow start, Slow end, Speed up, Flash in, Flash out, Bullet time, Hero, Montage, Speed to the beat, Zoom to the beat, Shake to the beat, Jump cut, Boomerang, Rewind, Push in, Pull out, Pan left, Pan right, Pan up, Pan down, Push in to the left, Push in to the right, Pan and zoom: even, Pan and zoom: ease in, Pan and zoom: ease out, Pan and zoom: ease both, Pan and zoom rectangles, Swap start and end, Remove pan and zoom, Crop to 2.39:1, Crop to 1.85:1, Crop to 4:3, Crop to 1:1, Crop to 9:16, Crop stays in frame, Remove crop, Small at the top left, Small at the top right, Small at the bottom left, Small at the bottom right, Round picture, Collage, Side by side, One above the other, Make compound clip that looks or sounds different, Make multicam clip, Group into multicam clips, Synchronise angles again, Cut by voice, Sound follows angle, Grade replaces the angle's, Flatten multicam, Split multicam at gaps, Make multicam of timeline, Link camera originals…, Show camera originals, Mark for replay, Build replays, All angles at a time, 2 angles at a time, 4 angles at a time, 9 angles at a time, 16 angles at a time, 25 angles at a time, Previous angles, Next angles, Angles on the whole display, Sync external sound, Detach external sound, Align clips, Next take, Previous take, Add as take, Finalise takes, Stabilise, Stabilise by recorded motion, Stabilise film by its perforations, Remove stabilisation, Split layers, Align eyes, Flip horizontally, Flip vertically, Fade in, Fade out, Sound a tenth of a frame later, Sound a tenth of a frame earlier, Slip sound later, Slip sound earlier, Sound begins later, Sound begins earlier, Sound ends later, Sound ends earlier, Sound onto frames, Cut to angle 1, Cut to angle 2, Cut to angle 3, Cut to angle 4, Cut to angle 5, Cut to angle 6, Cut to angle 7, Cut to angle 8, Cut to angle 9, Close-up, Add track, Clips onto the lowest tracks, Bring tracks together, Tracks by kind, Remove empty tracks, Lock / unlock, Position lock, Position lock of the timeline, Ripple markers, Sync lock, Auto-select, Add subtitle, Subtitles from speech, Fix subtitles, Dub subtitles, Split subtitle, Merge subtitles, Snap subtitles to cuts, Snap subtitles to speech, Move subtitles from here earlier, Move subtitles from here later, Link subtitles to clips, Unlink subtitles, Subtitles to titles, Cues from subtitles, Titles to subtitles, Remove fillers, Shorten pauses, Mark found words, Build rough cut, Align script….

## Placing

| Keys | Command | Id |
|---|---|---|
| `,` `F9` | Insert | `place.insert` |
| `⌥,` | Insert at nearest cut | `place.nearest` |
| `.` `F10` | Overwrite | `place.overwrite` |
| `⇧,` | Append | `place.append` |
| `⇧.` `F12` | Place on top | `place.onTop` |
| `⌃,` | Insert picture only | `place.insertPicture` |
| `⌃.` | Overwrite with picture only | `place.overwritePicture` |
| `⌃⇧,` | Append picture only | `place.appendPicture` |
| `⌃⇧.` | Place picture only on top | `place.onTopPicture` |
| `⌃⌥,` | Insert sound only | `place.insertSound` |
| `⌃⌥.` | Overwrite with sound only | `place.overwriteSound` |
| `⌃⌥⇧,` | Append sound only | `place.appendSound` |
| `⌃⌥⇧.` | Place sound only on top | `place.onTopSound` |
| `\` `F11` | Replace | `place.replace` |
| `⇧\` | Fit to fill | `place.fit` |
| `⌥.` | Ripple overwrite | `place.rippleOverwrite` |

Without a default key: Place at timecode, Paint over the timeline, Replace at playheads.

macOS uses `F11` for Show Desktop unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Mission Control.

## Colour

| Keys | Command | Id |
|---|---|---|
| `G` | Grab still | `still.grab` |
| `V` | New version | `version.new` |
| `⇧V` | Next version | `version.next` |
| `⌥V` | Previous version | `version.prev` |
| `⌥N` | Add node | `node.add` |
| `⌥⇧N` | Add node before | `node.addBefore` |
| `⌥P` | Add parallel node | `node.addParallel` |
| `⌥O` | Add outside node | `node.addOutside` |
| `⌥L` | Add layer node | `node.addLayer` |
| `;` | Grade from previous clip | `grade.fromPrev` |
| `⇧;` | Grade from two clips back | `grade.fromPrev2` |
| `'` | Pick colour | `pick.color` |
| `⇧T` | Track forward | `track.forward` |
| `⌥T` | Track backward | `track.backward` |
| `⇧1` | Apply favourite 1 | `favourite.1` |
| `⇧2` | Apply favourite 2 | `favourite.2` |
| `⇧3` | Apply favourite 3 | `favourite.3` |
| `⇧4` | Apply favourite 4 | `favourite.4` |
| `⇧5` | Apply favourite 5 | `favourite.5` |
| `⇧6` | Apply favourite 6 | `favourite.6` |
| `⇧7` | Apply favourite 7 | `favourite.7` |
| `⇧8` | Apply favourite 8 | `favourite.8` |
| `⇧9` | Apply favourite 9 | `favourite.9` |
| `⌥⇧1` | Store grade as favourite 1 | `memory.1` |
| `⌥⇧2` | Store grade as favourite 2 | `memory.2` |
| `⌥⇧3` | Store grade as favourite 3 | `memory.3` |
| `⌥⇧4` | Store grade as favourite 4 | `memory.4` |
| `⌥⇧5` | Store grade as favourite 5 | `memory.5` |
| `⌥⇧6` | Store grade as favourite 6 | `memory.6` |
| `⌥⇧7` | Store grade as favourite 7 | `memory.7` |
| `⌥⇧8` | Store grade as favourite 8 | `memory.8` |
| `⌥⇧9` | Store grade as favourite 9 | `memory.9` |

Without a default key: Share version, Make version the clip's own, Version for new clips, Arrange nodes, Extract node, Make compound node, Decompose compound node, Add node layer, Swap nodes, Share node, Unlink shared node, Lock shared node, Select clips with this node, Keyframe the node, Keyframe the curves, Keyframe the outline, Compare without this node, Track both ways, Stop tracking, Track features, Clear track, Circle, Rectangle, Polygon, Curve, Gradient, Convert to curve, Person outline, Object outline, Depth window (a guess), Sky window, Pick subject, Ellipse outline, Rectangle outline, Face outline, Outline follows the picture, Invert outlines, Remove outlines, Paint over mask, Erase from mask, Clear mask strokes, Make outlines again, Printer light red +, Printer light red −, Printer light green +, Printer light green −, Printer light blue +, Printer light blue −, Printer light all light +, Printer light all light −, Swap red and green, Swap green and blue, Swap red and blue, Pick white, Pick grey, Pick black, Auto grade, Apply suggested exposure, Match reference, Show before and after, Match colour chart, Match colour chart as shown, Ripple change, Ripple change as an offset, Ripple change as a percentage, Append node to other clips, Save as look, Save as LUT, Save as LUT for log monitoring, Save CDL, Import CDL, Save AMF, Import AMF, Add to group, Remove from group, Collapse group, Add effect, Add window.

## Audio

| Keys | Command | Id |
|---|---|---|
| `⌃⌘R` | Record | `audio.record` |
| `⌃⇧M` | Mute monitoring | `audio.monitorMute` |

Without a default key: Record cue, Speak text…, Say again, Change voice…, Voice consents…, Write sound fields as AmbiX…, Write sound fields for 5.1.4…, Write sound fields for 7.1.4…, Write bed and objects (ADM)…, Write a 7.1.4 bed (ADM)…, Write a 22.2 bed (ADM)…, Normalise, Analyse loudness, Reset loudness, Add bus, Arm, Plug-in window.

## View, pages and panels

| Keys | Command | Id |
|---|---|---|
| `⌘W` | Close tab | `tab.close` |
| `⌘F` | Find | `find.open` |
| `⇧G` | Next reference still | `still.next` |
| `⌥G` | Previous reference still | `still.prev` |
| `Z` | Zoom to fit | `view.fit` |
| `⇧Z` | Zoom to subject | `view.subject` |
| `⌥Z` | Actual size | `view.actual` |
| `⌘=` | Zoom in | `view.zoomIn` |
| `⌘-` | Zoom out | `view.zoomOut` |
| `` ` `` | Maximise panel | `view.maximize` |
| `C` | Compare | `viewer.compare` |
| `⇧C` | Cycle wipe style | `viewer.wipe` |
| `⌥C` | Tiles | `viewer.tiles` |
| `⌥⇧C` | Lightbox | `viewer.lightbox` |
| `⌥⇧M` | Map | `viewer.map` |
| `P` | Bypass everything | `viewer.bypass` |
| `H` | Show key | `viewer.key` |
| `⌥1` | Safe areas | `viewer.safe` |
| `⌥2` | Guides | `viewer.guides` |
| `⌥3` | False colour | `viewer.falseColor` |
| `⌥4` | Focus peaking | `viewer.peaking` |
| `⌥5` | Zebra | `viewer.zebra` |
| `⌥6` | Gamut warning | `viewer.gamut` |
| `⌥7` | On-screen controls | `viewer.controls` |
| `⌥8` | Data | `viewer.data` |
| `⌥9` | Beside | `viewer.beside` |
| `⇧⌘F` | Cinema viewer | `viewer.cinema` |
| `N` | Snapping | `toggle.snap` |
| `⇧N` | Linked selection | `toggle.linked` |
| `⇧S` | Skimming | `toggle.skim` |
| `⌥⌘P` | Use proxies | `toggle.proxy` |
| `⇧⌘=` | Taller tracks | `track.taller` |
| `⇧⌘-` | Shorter tracks | `track.shorter` |
| `⌘1` | Media page | `page.media` |
| `⌘2` | Edit page | `page.edit` |
| `⌘3` | Colour page | `page.color` |
| `⌘4` | Audio page | `page.audio` |
| `⌘5` | Deliver page | `page.deliver` |
| `⌘6` | Photo page | `page.photo` |
| `⌘7` | Quick page | `page.cut` |
| `⌘8` | Comp page | `page.compose` |
| `⌘0` | Last page | `page.last` |
| `⌥⌘1` | Browser panel | `panel.browser` |
| `⌥⌘2` | Inspector panel | `panel.inspector` |
| `⌥⌘3` | Timeline panel | `panel.timeline` |
| `⌥⌘4` | Nodes panel | `panel.nodes` |
| `⌥⌘5` | Scopes panel | `panel.scopes` |
| `⌥⌘6` | Keyframes panel | `panel.keyframes` |
| `⌥⌘7` | Mixer panel | `panel.mixer` |
| `⌥⌘8` | Queue panel | `panel.queue` |
| `⌥⌘9` | History panel | `panel.history` |
| `⌥⌘A` | Assistant panel | `panel.assistant` |
| `⌥⌘0` | Reset layout | `layout.reset` |
| `⌃⌘F` | Full screen | `window.fullscreen` |
| `⌃⌘2` | Second display window | `window.second` |
| `⌃⌘A` | Agent | `agent.panel` |
| `⌥⌘=` | Larger interface | `ui.larger` |
| `⌥⌘-` | Smaller interface | `ui.smaller` |
| `⌃P` | Pointer by keys | `pointer.keys` |
| `⌃M` | Menu at the pointer | `pointer.menu` |
| `⌘K` | Command palette | `app.palette` |
| `⌘,` | Settings | `app.settings` |
| `⌘/` | Keyboard overview | `app.shortcuts` |

Without a default key: Show stills, Display, Show lanes, Quick strip, Layout for vertical pictures, Node viewers, Look around, Left eye, Right eye, Both eyes side by side, Both eyes above each other, Anaglyph, Bypass grades, Bypass effects, Bypass compositions, Show RGB, Show red channel, Show green channel, Show blue channel, Show luma, Show alpha, Show saturation, Show the node's output, Text and things in the source, Annotations, Rulers, Own guides, Rulers in percent, Clear guides, Soft proof, Limits warning, Waveform, Parade, Vectorscope, Histogram, CIE, Scopes window, Ripple keeps sync, Gang playheads, Timecode window, Synced angles, Write automation, Auto keyframe, Playback resolution, Test playback, Follow, Clear cache, Cache range, Do not cache range, Cache alone, Do not cache alone, Render in place, Revert to original, Loudness panel, Meters panel, Assemble panel, Ask the assistant…, Point at something, New conversation, Stop the assistant, Undo what the assistant did, Judge the cut, Make a vertical version, Make a square version, Update versions, Cut into shorts, Mark good covers, Make cover, Make cover of this frame, Make upright cover, Film from text…, Finish talking head, Punch in, Add sounds to transitions and titles, Add audio spectrum, Lo-fi music, Piano music, Upbeat music, Travel music, Cinematic music, Ambient music, Electronic music, Automatic smart bins, Reframe, Align left edges, Align centres, Align right edges, Align top edges, Align middles, Align bottom edges, Distribute across, Distribute up and down, Connect to storyline, Straighten lines, Apply lens profile, Save lens profile, Elliptical mask, Rectangular mask, Draw a mask, Save workspace, Layout for fast cutting, Hide this page, Show all pages, Freeze and introduce, Cut out subject, Make sticker, Text behind subject, 3D photo, Zoom in on screen recording, Dolly zoom, Flight data, Cover faces, plates and screens, Pipeline, Open timeline, Picture on another display, Display calibration, Replay what an agent did, Show where agents work, Connections, Timecode sync…, Record screen and camera, Live grade, Learn a control, Record macro, Run macro 1, Run macro 2, Run macro 3, Run macro 4, Run macro 5, Run macro 6, Run macro 7, Run macro 8, Run macro 9, Save settings as preset, Import settings, Save settings to a file, Reset settings, Plug-ins, Install a plug-in, Follow a plug-in, Language, Manual, First steps, Help, Diagnostics, Log file, Notices, New versions, Release page, Skip this version, About Pounce.

## Project, media, render

| Keys | Command | Id |
|---|---|---|
| `⌘N` | New project | `project.new` |
| `⌘O` | Open project | `project.open` |
| `⌘S` | Save | `project.save` |
| `⇧⌘S` | Save a copy | `project.saveCopy` |
| `⇧⌘,` | Project settings | `project.settings` |
| `⇧⌘W` | Close project | `project.close` |
| `⌘I` | Import media | `media.import` |
| `⇧⌘N` | New bin | `bin.new` |
| `⌥⌘N` | New timeline | `timeline.new` |
| `⌘Z` | Undo | `edit.undo` |
| `⇧⌘Z` | Redo | `edit.redo` |
| `⌥⌘G` | Go to folder | `media.folder` |
| `⌘E` | Quick render | `job.quick` |
| `⌥⌘E` | Add to queue | `job.add` |
| `⇧⌘↩` | Render all | `job.renderAll` |
| `⇧⌘E` | Save frame | `frame.save` |
| `⌥⌘R` | Back to the camera's picture | `photo.camera` |
| `⌘P` | Print photos… | `photo.print` |

Without a default key: Open beside, Open read-only, Next open project, Revert to saved, Lock with the keychain, Merge with file, Share with other computers, Bring in changes of others, Keep from others, Files in the cloud, Stack timelines, Gapless storyline, Open in source viewer, Project versions, Archive project, Files that stay behind, Import from photo library…, Import switcher recording…, Import as sequence, Stills as one clip, Relink, Insert picture in title, Attach to picture, Attach without turning, Attach, hidden when covered, Detach from picture, Add watermark, Remove watermark, Palette of the picture, Fonts, Check spelling, Titles from table, Titles from clip names, Update titles from data, Release titles from data, Publish parameter, Save as template, Update to newest template, Save template to a file, Import template, Listen, Transcode, Create proxies, Attach proxies, Remove proxies, Copy and import, Copy card with preset, Ingest presets, Verify copies, Rebuild waveforms, Timecode from LTC, Detect scenes, Subclips of scenes, Timeline of scenes, Judge quality, Find best frames, Find text and things, Open bed and objects (ADM), Compare takes, New album of photos, Pair as both eyes, Transcribe, Tell speakers apart, Save transcript, Import corrected transcript, Allow speech recognition…, Make subclip, Play frame by frame, Lift subclip limits, Rating, New timeline from selection, New timeline by name, New timeline by timecode, New timeline with handles, Timeline settings, Import timeline, Import Dolby Vision metadata…, Save Dolby Vision metadata…, Turn over sound, Shot folder for VFX, Trace grades, Copy traced grades, New SDR target, New HDR target, Show the next target, Reset trim, Remove target, Conform conflicts, Take the chosen recordings, Lock conform, Reconform from folder, Reconform from bin, Compare with movie, Save timeline as, Import bin, Save metadata, Import metadata, Watch folder, Save bin as, Open bin in window, View as one clip, by name, View as one clip, by timecode, View as one clip, by camera, View as one clip, by duration, Import subtitles, Save subtitles, Subtitles of the file, Import LUT, Relink LUT, Convert LUT, Import colour space, Use the library's colour spaces, Keep the project's colour spaces, OpenColorIO configuration, Remove OpenColorIO configuration, OpenColorIO configuration: CG (built in), OpenColorIO configuration: Studio (built in), Eject, Refresh, Show in Finder, Render, Cancel render, Pause, Resume, Check, Copy log, Upload to a platform…, Key for a cinema…, Render on other Macs…, Remove finished, Save as render preset…, Update render preset, Name and icon of render preset…, Remove render preset, Bring render preset back, Import render presets…, Save render preset to a file…, Save Live Photo…, Save contact sheet, Save stills of markers…, Group photos that belong together, Begin with the camera's picture, AI noise reduction, Enlarge to twice the size, Merge photos, Merge to HDR, Merge to panorama, Merge to HDR panorama, Merge focus, Merge to reduce noise, Negative to positive, Merge to star trails, Merge to long exposure, Merge to remove people, Make film of photos, Shoot into an album…, Connect camera, Import from Lightroom…, Where the photos of the catalog are…, Take over Lightroom edits, Render photos…, Save cutout…, Cover faces and plates, ID photo…, Split into nine…, Web gallery…, Collage…, Go to this step.
