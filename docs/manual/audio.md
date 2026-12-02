# Audio

[中文](zh-CN/audio.md) · [Contents](index.md)

## Clips

- The line across a clip is its volume; drag it, or set Volume, Pan and Pitch in the Inspector. With keyframes a drag on the line makes a new one.
- Fades: the corners at the upper ends. The curves are linear, equal power, S, exponential and logarithmic; drag the curve up or down for another one.
- Normalise (right press) brings clips to a loudness or a peak: LUFS, true peak or peak, one by one or all by the same amount.
- The waveform can be shown as a spectrogram (display menu of the track header).
- **Process** (Inspector of clips of sound, and some of it in the menu of a strip): As dialogue, music, effects or ambience; Match to the last chosen clip (spectrum, loudness and room); Fades at every end; Edges to zero crossings; Repair the marked samples; Part by speaker and Part by shots, which put one track onto two in turn; Warp markers.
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

5.1 and 7.1 are delivered as a WAV file with the sound of the main output; everything else is mono or stereo, made of it. A loudness target is refused in such a job: normalise the main output instead. Object based sound (Dolby Atmos) and ambisonics as an output are not there; ambisonic recordings are heard in stereo.

## Effects

Equaliser, filter; compressor, gate, limiter, de-esser, leveler; reverb, delay, convolution reverb; noise reduction, de-hum, de-click, de-clip, de-reverb, de-plosive, breath control; multiband compressor, soft clip, heard through (telephone, radio, next room, television, megaphone); pitch shift; chorus, flanger, distortion, phaser, tremolo, vibrato; voice enhance, vocal channel, voice isolation; stereo tool.

They go on clips, tracks, buses and the main output: press an empty place of the strip, or drop one from the Browser (Effects). `D` switches one off.

**Audio Units** (versions 2 and 3) of this Mac are in the same list. They run in a process of their own: when one crashes or hangs, it is remembered and the sound goes through unchanged while you play; a render fails instead and says so. Plug-in window opens the plug-in's own window; what you turn there is set in the project. Latency is made up for. VST3 is not there.

## Dialogue

- **Noise reduction** works with a profile: choose a stretch of noise and learn it.
- **Voice isolation** uses Apple's isolation when the Mac has it, else a method of Pounce; Room removal takes reverberation away. Compare with `D`.
- **De-reverb, de-clip, de-plosive, breath control, de-click** each have an amount, and can be heard as what they take away.
- **Voice enhance** and **Vocal channel** are ready chains; the **Leveler** evens out loudness and can work on speech only and take breaths down.
- The command `audio_process` sets a whole clip up: `type_preset` for dialogue, music, effects or ambience, `auto_mix` for all tracks at once. What it sets are ordinary values that you can change.

## Silence, beats and length

- **Cut out silence** (`audio_process` with `remove_silence`): the threshold is found from the recording, between its noise and what is said, and told in the answer; look at it when the noise is loud. `preview` only lists, `mark` sets markers, `delete` closes the gaps, `lift` leaves them. Clips that run backwards, stand still, or have a ramp or a warp marker are refused.
- **Beats** sets markers on the beats of music. **Fit music** re-cuts a song to a length with its beginning and end kept.
- Remove fillers and Shorten pauses need a transcript ([Editing in depth](editing.md)).

```sh
pounce call audio_process '{"op":"remove_silence","clips":["track:A1"],"action":"preview"}' -p film.pounce
```

## Recording

Arm a track with R in its header, set the playhead and press `⌃⌘R`. It counts in, records, and puts the take on the timeline; earlier takes of the same place are kept. macOS asks once for the microphone. A text to read from can be shown (a prompter). Listening to yourself is refused on loudspeakers.

- Several armed tracks are recorded together, each from its own channel of the input (Input channel in the Inspector).
- **Loop into layers** plays the marked range again and again: every pass becomes a layer of the track, the newest one is on the track. In the menu of a layer: audition it instead of its track, or promote the marked range. Layers go along when their track ripples.

## Loudness

Choose a target in the Loudness panel: EBU R128 −23, ATSC A/85 −24, Streaming −14, Streaming −16, Dialogue −27, or your own. It measures after BS.1770-4: integrated, short-term, momentary, range, true peak. The three dots of the panel have Spectrum and sound field, with the phase correlation.

1. Analyse loudness measures the whole timeline (about a second for each minute).
2. Normalise sets the main fader to the target; when the peaks would pass the limit the main limiter is switched on.
3. A job can normalise as well ([Deliver](deliver.md)).

A main output of one channel is measured as one loudspeaker, which is 3 LU lower than the same sound on two.

Known: a programme with much energy above 20 kHz that is limited hard can end up to 0.6 dB above its true-peak limit.

## Monitoring and devices

Settings, Playback: audio device, output channels, buffer, the delay of the picture behind the sound. Dim, mute (`⌃⇧M`), mono and the other ways to listen change nothing in files. The menu of the main strip has what is listened to (a bus instead of the main output), sets of loudspeakers with trim and delay, a reference level, and test signals (tone, pink and white noise, beeps).

Next: [Deliver](deliver.md).
