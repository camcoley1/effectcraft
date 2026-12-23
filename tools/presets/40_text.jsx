// Preset pack: more Text animator presets (generated into text_animators_more.json). They add
// animators with range and wiggly selectors to a text layer through layer.applyTextPreset.
(function () {
  var F = "text_animators_more";
  var CHARS = 0, CHARS_NO_SPACE = 1, WORDS = 2, LINES = 3;

  // An entrance that sweeps a range selector over the text: the animator's properties are the
  // hidden state, and the selector moves from "everything selected" to "nothing selected".
  function sweep(name, desc, props, o) {
    o = o || {};
    var set = { "advanced/basedOn": o.basedOn === undefined ? CHARS : o.basedOn, "advanced/shape": o.shape === undefined ? 1 : o.shape };
    if (o.easeHigh) set["advanced/easeHigh"] = o.easeHigh;
    if (o.easeLow) set["advanced/easeLow"] = o.easeLow;
    if (o.smoothness !== undefined) set["advanced/smoothness"] = o.smoothness;
    if (o.randomize) set["advanced/randomize"] = true;
    var dur = o.dur || 1.4;
    var keys = o.exit ? [[0, 100], [dur, -100]] : [[0, -100], [dur, 100]];
    var animators = [{ name: name, properties: props, selectors: [{ kind: "range", set: set, keys: { offset: keys }, ease: o.ease !== false }] }];
    if (o.extra) animators = animators.concat(o.extra);
    addText(F, { name: name, description: desc, animators: animators });
  }

  // Entrances.
  sweep("Rise and Fade Words", "Words float up into place while fading in, one after another.", { position: [0, 60, 0], opacity: 0 }, { basedOn: WORDS, easeHigh: 40 });
  sweep("Slide In from Left", "Characters slide in from the left edge and fade up.", { position: [-220, 0, 0], opacity: 0 }, { easeHigh: 50, dur: 1.2 });
  sweep("Slide In from Right", "Characters slide in from the right and fade up.", { position: [220, 0, 0], opacity: 0 }, { easeHigh: 50, dur: 1.2 });
  sweep("Drop and Settle", "Characters fall from above with a small tilt and settle on the line.", { position: [0, -120, 0], rotation: -14, opacity: 0 }, { easeHigh: 70, dur: 1.5 });
  sweep("Pop Letters", "Letters pop from nothing to full size, left to right.", { scale: [0, 0, 100], opacity: 0 }, { shape: 1, dur: 1.1 });
  sweep("Grow from the Baseline", "Letters stretch up from a flat line to full height.", { scale: [100, 0, 100], opacity: 0 }, { dur: 1.2, easeHigh: 60 });
  sweep("Spin In Letters", "Letters spin a quarter turn into place as they appear.", { rotation: 90, opacity: 0 }, { dur: 1.3, easeHigh: 50 });
  sweep("Slant Slide", "Characters lean hard to one side and straighten as they slide in.", { skew: 45, position: [-80, 0, 0], opacity: 0 }, { dur: 1.2 });
  sweep("Line Rise", "Whole lines rise and fade in, top line first.", { position: [0, 80, 0], opacity: 0 }, { basedOn: LINES, dur: 1.4, easeHigh: 60 });
  sweep("Random Pop In", "Letters appear in a random order, each popping slightly large.", { scale: [150, 150, 100], opacity: 0 }, { basedOn: CHARS_NO_SPACE, randomize: true, shape: 0, smoothness: 0, dur: 1.4 });
  sweep("Focus Pull Words", "Words start blurry and large, then sharpen into place.", { blur: [60, 60], scale: [160, 160, 100], opacity: 0 }, { basedOn: WORDS, dur: 1.5, easeLow: 40 });
  sweep("Wave Rise", "A wave of upward motion passes through the letters as they appear.", { position: [0, 90, 0], opacity: 0 }, { shape: 3, dur: 1.6, easeHigh: 40 });

  // Tracking entrances use the animator's own keys.
  function tracking(name, desc, from, secs) {
    addText(F, { name: name, description: desc, animators: [{ name: name, properties: { tracking: 0, opacity: 100 },
      keys: { tracking: [[0, from], [secs, 0]], opacity: [[0, 0], [secs * 0.5, 100]] }, ease: true, selectors: [] }] });
  }
  tracking("Tracking Out Reveal", "Letters start squeezed together and spread to their normal spacing while fading in.", -30, 1.4);
  tracking("Wide Open Reveal", "Letters start spread far apart and gather up while fading in.", 90, 1.8);

  // Exits.
  sweep("Typewriter Out", "Characters vanish one at a time, left to right.", { opacity: 0 }, { exit: true, shape: 0, smoothness: 0, dur: 1.6, ease: false });
  sweep("Fall Away", "Characters drop away and fade out, left to right.", { position: [0, 140, 0], opacity: 0 }, { exit: true, easeLow: 40, dur: 1.3 });
  sweep("Blow Away", "Words blur and slide off to the right as they fade.", { position: [320, -30, 0], blur: [40, 4], opacity: 0 }, { exit: true, basedOn: WORDS, dur: 1.3 });
  sweep("Shrink Out", "Letters shrink to nothing in sequence.", { scale: [0, 0, 100], opacity: 0 }, { exit: true, dur: 1.1 });
  addText(F, { name: "Tracking Apart", description: "Letters drift apart and fade out.", animators: [{ name: "Tracking Apart", properties: { tracking: 0, opacity: 100 },
    keys: { tracking: [[0, 0], [1.4, 80]], opacity: [[0, 100], [1.4, 0]] }, ease: true, selectors: [] }] });

  // Colour moves.
  sweep("Coral Sweep", "A coral colour wipes across the letters from left to right and stays.", { fillColor: C("coral") }, { shape: 0, smoothness: 30, dur: 1.2, ease: false });
  addText(F, { name: "Colour Cycle", description: "The letters step through coral, lemon, mint, sky and magenta, one colour a second.", animators: [{ name: "Colour Cycle", properties: { fillColor: C("coral") },
    keys: { fillColor: [[0, C("coral")], [1, C("lemon")], [2, C("mint")], [3, C("sky")], [4, C("magenta")]] }, selectors: [] }] });
  addText(F, { name: "Double Blink", description: "The letters blink twice, quickly.", animators: [{ name: "Blink", properties: { fillOpacity: 100 },
    keys: { fillOpacity: [[0, 100], [0.1, 15], [0.2, 100], [0.3, 15], [0.4, 100]] }, selectors: [] }] });
  sweep("Word Highlight", "Each word lights up in lemon in turn and stays lit.", { fillColor: C("lemon") }, { basedOn: WORDS, shape: 0, smoothness: 0, dur: 1.8, ease: false });

  // Continuous motion.
  function wiggle(name, desc, props, wps, corr) {
    addText(F, { name: name, description: desc, animators: [{ name: name, properties: props, selectors: [{ kind: "range" }, { kind: "wiggly", set: { wigglesPerSecond: wps, correlation: corr } }] }] });
  }
  wiggle("Gentle Float Letters", "Letters bob slowly up and down, each at its own pace.", { position: [0, 14, 0] }, 1.2, 10);
  wiggle("Tremble", "A fine nervous shake of every letter.", { rotation: 4, position: [3, 3, 0] }, 12, 0);
  wiggle("Shimmer", "Letters fade in and out softly at random.", { opacity: 55 }, 3, 10);
  wiggle("Breathing Letters", "Letters swell and shrink slowly, out of step with each other.", { scale: [118, 118, 100] }, 1.5, 15);
  wiggle("Neon Flicker", "Some letters flicker like a failing neon sign.", { opacity: 15 }, 7, 0);
  wiggle("Drunk Baseline", "Letters wander off the line and lean, slowly.", { position: [0, 22, 0], rotation: 8 }, 1.5, 5);

  // Extras.
  addText(F, { name: "Outline Pulse", description: "A coloured outline grows around the letters and shrinks again.", animators: [{ name: "Outline Pulse",
    properties: { strokeColor: C("magenta"), strokeWidth: 0 }, keys: { strokeWidth: [[0, 0], [0.8, 8], [1.6, 0]] }, ease: true, selectors: [] }] });
  sweep("Character Roll", "Letters flicker through other characters as they arrive.", { characterOffset: 20, opacity: 0 }, { shape: 0, smoothness: 0, dur: 1.4, ease: false,
    extra: [{ name: "Roll Noise", properties: { characterOffset: 8 }, selectors: [{ kind: "range" }, { kind: "wiggly", set: { wigglesPerSecond: 10, correlation: 0 } }] }] });
})();
