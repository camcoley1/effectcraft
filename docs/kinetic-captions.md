# Kinetic captions from audio

Builds with the `sidecar` feature only (off by default). It needs the craft-ai helper from
craft-suite (`sidecar/run.sh`) with its `transcribe` job.

Select a footage or precomp layer with speech and choose **Effect ▸ Kinetic Captions from Audio**,
or send `ai.captions` over the control channel or MCP:

```json
{"cmd": "ai.captions", "params": {"layer": 3, "style": "karaoke", "position": "bottom", "wait": true}}
```

EffectCraft reads the part of the layer's source that the layer shows, at 16 kHz mono, and sends it
to the helper as a WAV file in a new job folder. The helper returns the words with their times. The
words become caption text layers named `Caption 1`, `Caption 2` and so on, a few words each, with a
comment "Kinetic Captions". The job runs in the background (Window ▸ Progress, `jobs.list`,
`jobs.cancel`). The result is one undo step.

## Styles

| `style` | what the spoken word does | how it is built |
|---|---|---|
| `karaoke` (default) | every word up to the spoken one takes the highlight colour | a Fill Color animator |
| `pop` | the spoken word grows (`popScale`, default 125 %) | a Scale animator, Anchor Point Grouping: Word |
| `boxed` | a filled box (`boxColor`) sits behind the spoken word | a shape layer `Caption n Box`, parented to the caption |

The animators' Range Selector counts words (Units: Index, Based On: Words), and its Start and End
have hold keys at the words' times. You can edit them like any other text animation. A text
animator cannot draw a box, so `boxed` keys a rectangle's size and position from the caption's
own layout. The captions use the bundled Inter Bold, so they lay out the same on every machine.
In `pop` the words are separated by en spaces, so a growing word mostly stays clear of its
neighbours; a long word can still touch them (lower `popScale` then).

## Placement

Captions sit inside a safe area at `position` (`bottom`, `middle` or `top`). On a portrait comp
(taller than wide, such as 1080 × 1920), or with `safeArea: "vertical"`, the safe area keeps
12 % of the height clear at the top, 22 % at the bottom and 10 % of the width at each side. Short
video apps lay their buttons and text over those parts. Otherwise (or with `safeArea: "standard"`)
it is title safe, 10 % on every side. A caption too wide for the safe area is set smaller.
`size` sets the font size in pixels (default 4.5 % of the comp height).

A new caption starts after a pause (`gapSeconds`, default 0.6), after a sentence ends, when the
words need more than `maxLines` lines (default 2) of `maxChars` characters (default 18), or when
it would last longer than `maxSeconds` (default 3). A caption stays up to half a second after its
last word, never past the next caption.

## Layer timing

| the audio layer is | what happens |
|---|---|
| trimmed | only the part it shows is transcribed; a word across the in or out point is cut there |
| moved (any start time, also before 0) | the words move with it |
| time-stretched (positive) | the words stretch with it |
| time-reversed (negative stretch), or has the Backwards audio effect, or is a precomp with such a layer inside | refused: reversed speech cannot be transcribed |
| time-remapped | refused: EffectCraft plays a remapped layer's sound at its layer time, so captions cannot follow both the picture and the sound. Turn Time Remapping off, or precompose the layer and caption the precomp |

Words are placed on the nearest frame. Words spoken faster than the frame rate share a frame.

## Limits and refusals

- At most one hour of audio per job, 20 000 words, 2 000 captions and a 16 MiB transcript; the
  reply says `truncated` when words were left out.
- Nothing changes when: the job is cancelled (also while the audio is read), the audio layer or the
  comp changed while the job ran, the project was replaced, the helper failed or returned a bad
  result, or no words were found. The job folder is always removed.
- The reply (with `wait`) is `{captions, words, layers, dropped, truncated, style}`; `dropped`
  counts words outside the layer's visible span.
