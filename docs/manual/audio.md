# Audio

[中文](zh-CN/audio.md) · [Contents](index.md)

## Clips

- The line across a clip is its volume; drag it, or set Volume, Pan and Pitch in the Inspector. With keyframes a drag on the line makes a new one.
- Fades: the corners at the upper ends. The curves are linear, equal power, S, exponential and logarithmic; drag the curve up or down for another one.
- Normalise (right press) brings clips to a loudness or a peak: LUFS, true peak or peak, one by one or all by the same amount.
- The waveform can be shown as a spectrogram (display menu of the track header).
- **Process** (Inspector of clips of sound, and some of it in the menu of a strip): As dialogue, music, effects or ambience; Separate dialogue from the rest (the clip plays the dialogue, the rest lies under it, and both together are the sound that was there; it uses the sound isolation of macOS, and you can go on editing while it works); Match to the last chosen clip (spectrum, loudness and room); Fades at every end; Edges to zero crossings; Repair the marked samples; Part by speaker and Part by shots, which put one track onto two in turn; Warp markers.
- Repaired samples belong to the recording: they stay where they are when the clip is trimmed, moved, slipped or played at another speed. Another recording in the place of the clip has none of them.
- A warp marker holds what is heard at a moment and can be put somewhere else (drag its foot on the clip): what lies before and behind it is stretched, the pitch stays. Stretch (Volume) is for voices, for everything else, or chosen by itself.
- Hold `0` over tracks of sound: the upper half chooses a range, the lower half moves clips.
- Sound can be moved by parts of a frame ([Editing in depth](editing.md), Trimming).
- `Listen` plays a sound file of the Pool; Audio scrubbing plays sound while the playhead is dragged.

## The mixer

Each strip has, from the top: the name, how the channels are used (stereo, left, right, mono), effects, a small picture of the equaliser and the dynamics (press it to see them in the Inspector), pan, M S R, the fader with its meter, and the volume. The main output is at the right, with integrated, short-term loudness and true peak, the limiter, dim and mute of the monitoring, and the choice of a downmix to listen to.

- The strip has an equaliser of six bands, a gate, a compressor and a limiter built in, with sidechain for the gate and the compressor.
- **Ducking**: choose the track that ducks (Ducking, Source track) and by how much.
- **Buses**: Add bus in the mixer's menu. A track goes to a bus instead of the main output, or sends a part of itself to it, before or behind the fader. Fader groups move several faders together, and can lie in other groups (Group lies in); Put into its faders writes what the group does into its members, and nothing sounds different. Linked controls in the Inspector make chosen controls of several strips move together.
- A clip at 0 dB and a fader at 0 dB change nothing. The main limiter stands at −1 dBTP when it is on.
- Write automation plus playback records what you move: faders, pan, sends, mute and every parameter of an effect that is one number, in the mode of the strip (read, touch, latch, write, trim). Automation is drawn on lanes under the track, and can follow clips when they are moved.
- Tracks can lie in a folder (menu of the track header); a closed folder shows them as thin lanes.
- Pan follows a tracked window puts a sound where something is in the picture.

### 5.1 and 7.1

The main output and buses can be mono, stereo, 5.1 or 7.1 (in the menu of the main strip or the bus). Pan becomes a field: left to right and front to rear; the Inspector has divergence and the level of the LFE, and a track can be routed to single channels. Loudness counts all channels, and the panel says which channels a stereo or mono downmix would lose.

5.1 and 7.1 are delivered as a WAV file with the sound of the main output; everything else is mono or stereo, made of it. A loudness target is refused in such a job: normalise the main output instead. Sound fields, and beds with objects, are written as below.

### Sound fields

Ambisonic recordings (first to third order; AmbiX, N3D or FuMa, as the file says) are decoded for the loudspeakers of their track: stereo, 5.1 or 7.1. Turn, Tilt and Roll (Inspector, Sound Field) turn the field, also with keyframes. In the menu of the main strip, **Sound fields binaural** plays them around your head on headphones, and **Turn with the head** follows headphones that report their motion; otherwise Head in the same menu says where your head points. Files keep the decoded sound, never the binaural one.

Any other sound can be put into a sound field: switch **Sound Field** on in the Inspector of its clip and set Direction (0° is ahead, 90° to the left, 180° behind), Height and Spread, also with keyframes. It is heard there, as loud as before, on the loudspeakers of its track, and around your head while sound fields are binaural. Spread makes a mono clip wider; for a stereo clip it is the angle between left and right (60° is a pair of loudspeakers). Effects, volume and fades work as before; Pan does nothing, because Direction says where the clip is.

A bus can be a sound field (Inspector, Channel format, **Sound field**): what goes into it is heard all around on the main output, whatever the format of its track; a clip that was put nowhere is ahead. By command: `audio_bus op=add format=ambisonic`.

A file of 4, 9 or 16 channels that does not say what it is (many WAV files of ambisonic microphones) is made a sound field in the Inspector of the medium, Audio, **Sound field**: AmbiX (ACN, SN3D), FuMa (B-format) or N3D (ACN); "As the file says" undoes it.

Audio › **Write sound fields as AmbiX…** mixes the sound fields of the timeline into one field of third order and writes it as a CAF file whose channel layout says it is AmbiX (ACN, SN3D). **Write sound fields for 5.1.4…** and **…for 7.1.4…** decode that field for loudspeakers with height (ITU-R BS.2051 positions) into a WAV file. Each field is in it as it is heard: its volume, fades and effects, its track's volume, turned as its clip says; tracks are taken without pan, width, gate, compressor and limiter. Clips that were put into the field are in it where they are, and so is everything that goes into a bus that is a sound field. Other sound is not in it, and the answer says how many clips were left out. By command: `audio_process op=field_mix`, with `order` 1 to 3.

Audio › **Write bed and objects (ADM)…** writes the timeline as a WAV file with the Audio Definition Model (ITU-R BS.2076): clips that were put into the field are objects, with their place over time, everything else is the bed on the loudspeakers of the main output. What works on the main output is not in it, and what works on buses is not on the objects. To open such a file of others as a timeline, import it, choose it in the media pool and use Audio › **Open bed and objects (ADM)** (by command: `audio_bus op=objects media=media:7`); loudspeakers above the bed come as objects that stay where they are.

Audio › **Write a 7.1.4 bed (ADM)…** and **Write a 22.2 bed (ADM)…** write all of it on those loudspeakers instead, one channel for each, with the objects panned into it. The command takes further layouts: `audio_bus op=objects layout=9.1.4`. Encoders of immersive formats take such files; Pounce has none of them.

## Effects

Equaliser, filter; compressor, gate, limiter, de-esser, leveler; reverb, delay, convolution reverb; noise reduction, de-hum, de-click, de-clip, de-reverb, de-plosive, breath control; multiband compressor, soft clip, heard through (telephone, radio, next room, television, megaphone); pitch shift; pitch correction (to the nearest note of a key and scale, quickly or slowly); harmony (voices a third, a fifth or an octave above or below, in the key; in the chromatic scale a third is four semitones and a fifth seven); voice changer (child, deep voice, robot, monster, cartoon); chorus, flanger, distortion, phaser, tremolo, vibrato; voice enhance, vocal channel, voice isolation; vocal remover (takes out the voice in the middle of a stereo song to sing along, or keeps it alone; bass and drums below the crossover stay; a voice that is not in the middle stays, and of a mono song everything above the crossover goes); stereo tool.

They go on clips, tracks, buses and the main output: press an empty place of the strip, or drop one from the Browser (Effects). `D` switches one off.

**Audio Units** (versions 2 and 3) of this Mac are in the same list. They run in a process of their own: when one crashes or hangs, it is remembered and the sound goes through unchanged while you play; a render fails instead and says so. Plug-in window opens the plug-in's own window; what you turn there is set in the project. Latency is made up for.

A plug-in with a second input (a compressor, for example) can listen to another track: choose it under **Sidechain** among its parameters, on a track or a bus.

**VST3 plug-ins** (effects and instruments) from the VST3 folders of this Mac (`/Library/Audio/Plug-Ins/VST3` and the one in your Library) are under VST3 plug-ins in the same list; Look for plug-ins there searches the folders, the first time and after you installed one; before that no plug-in is opened. Each runs in a process of its own, as Audio Units do: one that crashes, hangs or returns no numbers is blocked and its slot says so; Look at it again (`audio_units op=look again=true`) to let it in. Their programs and the `.vstpreset` files in `Library/Audio/Presets/<maker>/<plug-in>` are their presets. An instrument plays the notes of a MIDI file of the project at the times of the timeline (`audio_units op=notes`); what it plays is added to what the track has. Its window, parameters, automation and latency work as with Audio Units. VST is a registered trademark of Steinberg Media Technologies GmbH.

## Dialogue

- **Noise reduction** works with a profile: choose a stretch of noise and learn it.
- **Voice isolation** uses Apple's isolation when the Mac has it, else a method of Pounce; Room removal takes reverberation away. Compare with `D`.
- **De-reverb, de-clip, de-plosive, breath control, de-click** each have an amount, and can be heard as what they take away.
- **Voice enhance** and **Vocal channel** are ready chains; the **Leveler** evens out loudness and can work on speech only and take breaths down.
- The command `audio_process` sets a whole clip up: `type_preset` for dialogue, music, effects or ambience, `auto_mix` for all tracks at once. What it sets are ordinary values that you can change.

## Voices

Audio › **Speak text…** opens Voices in the Inspector of the application. Write a text, choose a voice and its speed and pitch, and **Say at playhead**: the text is said into a recording of its own, which comes as a clip at the playhead on an audio track that is free there (or a new one), in one step of undo. The voices are those of macOS (System Settings › Accessibility › Spoken Content loads more; Pounce downloads none) and voices that you were given as a package (Networks › Install a network…). The clip's media item keeps the text, the voice and the settings: choose the clip and **Say again**, change what you like in Voices, and **Say again in its place** replaces its recording. By command: `audio_process op=tts`.

**Change voice…** turns the voice of the chosen clips into a voice that you were given (a package of kind voice): each clip then plays a new recording, at the same moments; undo brings the old one back. By command: `audio_process op=convert`.

A voice that is a real person's (the package says whose it is) is used only where the project has their word: who, that they agreed, the day, and what for. **Voice consents…** writes it down; only you can, not an agent. Your last word counts. A no holds in every project on this Mac, in copies, backups and older versions too, until you write down that they agree; a yes is for the project in which you wrote it. Your word is kept on this Mac, and a project takes its records along to other Macs. Undo takes back what you wrote down last; no agent writes, changes or takes back a record. The content credentials of a movie say that speech was made or a voice changed by a model.

## Music

**Timeline > Music** makes music for the film on your Mac, free to use in your films: lo-fi, piano, upbeat, travel, cinematic, ambient or electronic. It is as long as the film and ends with it. It lies on a track of its own, quieter where something else is heard. Choose the style again for another piece, or another style: the one before goes. Undo brings it back.

The files are in the folder Music beside the project. The beats of the music are found like those of any other, so montages can be cut to it.

## Sound effects

**Sounds**, in the Browser, has sound effects that come with Pounce and are free to use in your films: whooshes, hits, pops, bells, a camera shutter, typing, glitches, wind, rain, waves and more. A click plays one. Drag it onto the timeline, or press the button that lays its loudest moment on the playhead. Add folder adds sounds of your own; Look again reads every folder anew. The sounds of a folder whose disk is not connected stay in the list.

**Timeline > Add sounds to transitions and titles** lays them where a transition or a title moves, on the track SFX. Dissolves and fades stay silent.

The sounds that a project uses lie in the folder Sounds beside it.

## Silence, beats and length

- **Cut out silence** (`audio_process` with `remove_silence`): the threshold is found from the recording, between its noise and what is said, and told in the answer; look at it when the noise is loud. `preview` only lists, `mark` sets markers, `delete` closes the gaps, `lift` leaves them. Clips that run backwards, stand still, or have a ramp or a warp marker are refused.
- **Beats** sets markers on the beats of music. **Fit music** re-cuts a song to a length with its beginning and end kept.
- **Find the key** (Process menu of a clip) says the key of music as it is heard, such as G major (a clip that plays faster without keeping its pitch, or has a pitch shift, is in the key it is heard in), and sets it on every pitch correction and harmony of the timeline: of its tracks, clips and buses and of the main output. Keys with the same notes (C minor, E♭ major) are told apart less surely; the answer says how sure it is.
- Remove fillers and Shorten pauses need a transcript ([Editing in depth](editing.md)).

```sh
pounce call audio_process '{"op":"remove_silence","clips":["track:A1"],"action":"preview"}' -p film.pounce
```

## Recording

Arm a track with R in its header, set the playhead and press `⌃⌘R`. It counts in, records, and puts the take on the timeline; earlier takes of the same place are kept. The first time Pounce asks for the microphone, then macOS does, and the recording begins. A text to read from can be shown (a prompter). Listening to yourself is refused on loudspeakers.

- Several armed tracks are recorded together, each from its own channel of the input (Input channel in the Inspector).
- **ADR**: a marker can be a cue (Cue of ADR in its popover, with who speaks it; its note is the line). **Record cue** (Audio) records the cue at the playhead, or the next one, on the armed tracks: three beeps a second apart, a streamer across the picture to the line, the line on the prompter. Takes are rated like any media. **Cues from subtitles** (subtitle menu) makes a cue of every subtitle; "ANNA: line" names who speaks. Cue lists go in and out as marker lists (CSV) with a column Character.
- **Sampler** (Inspector of an armed track) plays sounds from the keys of a MIDI device, for footsteps and other foley. Give a sound of the Pool a key, and a choke group if it should end others of that group; then switch Keys play on. While the timeline plays, every key is laid on the track where it was struck, as loud as it was struck; all of a pass is one step. The device needs Control surfaces ([Connections](connections.md)).
- **Loop into layers** plays the marked range again and again: every pass becomes a layer of the track, the newest one is on the track. In the menu of a layer: audition it instead of its track, or promote the marked range. Layers go along when their track ripples.

## Timecode

**Timecode sync…** (menu Playback):

- **Chase** makes Pounce play along with timecode that comes in: LTC on a channel of an audio input, or MIDI time code of a device. An offset can be set; Freewheel is how many frames it plays on when the code stops.
- **Send MIDI time code** sends the timecode of the timeline, at 23.976 to 60 frames a second.
- The bottom bar says what holds: Held at, Running free, No code. Code of another rate than the timeline is not followed, and that is said.

**LTC Timecode** (Generators) on a sound track sends the timecode of the timeline as LTC wherever the track goes, in playback and in files. MIDI needs Control surfaces ([Connections](connections.md)).

## Loudness

Choose a target in the Loudness panel: EBU R128 −23, ATSC A/85 −24, Streaming −14, Streaming −16, Dialogue −27, or your own. It measures after BS.1770-4: integrated, short-term, momentary, range, true peak. The three dots of the panel have Spectrum and sound field, with the phase correlation.

1. Analyse loudness measures the whole timeline (about a second for each minute).
2. Normalise sets the main fader to the target; when the peaks would pass the limit the main limiter is switched on.
3. A job can normalise as well ([Deliver](deliver.md)).

A main output of one channel is measured as one loudspeaker, which is 3 LU lower than the same sound on two.

Known: a programme with much energy above 20 kHz that is limited hard can end up to 0.6 dB above its true-peak limit.

## Monitoring and devices

Settings, Playback: audio device, output channels, buffer, the delay of the picture behind the sound. Dim, mute (`⌃⇧M`), mono and the other ways to listen change nothing in files. The menu of the main strip has what is listened to (a bus instead of the main output), sets of loudspeakers with trim and delay, a reference level, and test signals (tone, pink and white noise, beeps).

Next: [Photos](photos.md).
