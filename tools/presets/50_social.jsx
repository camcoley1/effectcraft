// Preset pack: the 9:16 social pack (generated into social.json): hooks, lower thirds, call-outs,
// follow cards, progress bars and caption styles for vertical video.
//
// These presets add motion, not placement. Expressions build on each property's own value
// (`value`), so the layer stays where the artist put it; entrances run from the layer's in point
// and exits against its out point, so trimming the layer sets when they play. Where an effect is
// used (shadow, glow, wipe), its strength is in pixels of a 1080 by 1920 frame.
(function () {
  var F = "social", ASPECT = "9:16";
  var IN = "var t = time - inPoint; ";
  var OUT = "var t = outPoint - time; ";
  function s(name, cat, desc, o) {
    o = o || {};
    add(F, { name: name, category: cat, description: desc, target: o.target || "shape", aspect: ASPECT, effects: o.effects, layer: o.layer, thumb: o.thumb });
  }
  function shadow(dist, soft, opacity, color) {
    return fx("ec.perspective.dropshadow", { color: color || [0, 0, 0, 1], opacity: opacity === undefined ? 55 : opacity, direction: 135, distance: dist, softness: soft });
  }
  function glow(radius, intensity, thr) {
    return fx("ec.stylize.glow", { threshold: thr === undefined ? 60 : thr, radius: radius, intensity: intensity });
  }
  function wipeIn(angle, feather, secs) {
    return fx("ec.transition.linearwipe", { angle: angle, feather: feather }, null, { completion: IN + "ease(t, 0, " + secs + ", 100, 0)" });
  }
  function wipeOut(angle, feather, secs) {
    return fx("ec.transition.linearwipe", { angle: angle, feather: feather }, null, { completion: OUT + "ease(t, 0, " + secs + ", 100, 0)" });
  }
  function pos(expr) { return { expr: { "transform/position": expr } }; }
  function lay(exprs) { return { expr: exprs }; }

  // ---------------------------------------------------------------- Hooks (first seconds of a clip)
  var H = "Social Hooks";
  s("Hook Slam Down", H, "The layer slams in from far too big, hits full size and rebounds once.", { target: "text", thumb: { at: 0.3 },
    layer: { keys: { "transform/scale": [[0, [320, 320]], [0.2, [100, 100]], [0.28, [110, 110]], [0.4, [100, 100]]], "transform/opacity": [[0, 0], [0.08, 100]] }, ease: true }, effects: [shadow(14, 12, 60)] });
  s("Hook Zoom Punch", H, "A quick punch in and out of scale draws the eye to the first words.", { target: "text", thumb: { at: 0.18 },
    layer: { keys: { "transform/scale": [[0, [100, 100]], [0.14, [122, 122]], [0.4, [100, 100]]] }, ease: true }, effects: [glow(40, 1.2, 40)] });
  s("Hook Whip In from Left", H, "The layer whips in from the left edge with a horizontal blur that clears as it lands.", { target: "text", thumb: { at: 0.2 },
    effects: [fx("ec.blur.gaussian", { dimensions: 1 }, null, { blurriness: IN + "ease(t, 0, 0.4, 90, 0)" })],
    layer: lay({ "transform/position": IN + "var e = ease(t, 0, 0.4, 0, 1); value + [-(value[0] + 700) * (1 - e), 0]" }) });
  s("Hook Whip In from Right", H, "The layer whips in from the right edge with a horizontal blur that clears as it lands.", { target: "text", thumb: { at: 0.2 },
    effects: [fx("ec.blur.gaussian", { dimensions: 1 }, null, { blurriness: IN + "ease(t, 0, 0.4, 90, 0)" })],
    layer: lay({ "transform/position": IN + "var e = ease(t, 0, 0.4, 0, 1); value + [(thisComp.width - value[0] + 700) * (1 - e), 0]" }) });
  s("Hook Drop and Bounce", H, "The layer drops in from above and bounces to a stop.", { target: "text", thumb: { at: 0.35 },
    layer: lay({ "transform/position": IN + "var d = t < 0 ? 0 : Math.exp(-4.5 * t) * Math.abs(Math.cos(7 * t)); value + [0, -(value[1] + 300) * d]" }) });
  s("Hook Glitch In", H, "The layer jumps sideways and flickers for half a second before it locks in.", { target: "text", thumb: { at: 0.2 },
    layer: lay({ "transform/position": IN + "seedRandom(Math.floor(t * 24), true); t < 0.5 ? value + [random(-60, 60), random(-8, 8)] : value",
      "transform/opacity": IN + "seedRandom(Math.floor(t * 20) + 7, true); (t < 0.5 && random() < 0.4) ? 25 : value" }) });
  s("Hook Type On", H, "A crisp edge uncovers the layer from left to right in a quarter of a second.", { target: "text", thumb: { at: 0.15 }, effects: [wipeIn(270, 0, 0.3)] });
  s("Hook Spring Pop", H, "The layer springs up from nothing, overshoots and settles, with a small twist.", { target: "text", thumb: { at: 0.25 },
    layer: { keys: { "transform/scale": [[0, [0, 0]], [0.18, [122, 122]], [0.3, [94, 94]], [0.42, [100, 100]]], "transform/rotation": [[0, -10], [0.3, 3], [0.42, 0]], "transform/opacity": [[0, 0], [0.06, 100]] }, ease: true } });
  s("Hook Lens Reveal", H, "The layer grows out of a stretched circle at the centre.", { target: "text", thumb: { at: 0.3 },
    effects: [fx("ec.transition.ccradialscalewipe", { reverse: true }, null, { completion: IN + "ease(t, 0, 0.6, 100, 0)" })] });
  s("Hook Rubber Stamp", H, "The layer is stamped down, slightly tilted, with a short shake.", { target: "text", thumb: { at: 0.22 },
    layer: { keys: { "transform/scale": [[0, [240, 240]], [0.15, [100, 100]], [0.22, [106, 106]], [0.32, [100, 100]]], "transform/rotation": [[0, -14], [0.15, -6]], "transform/opacity": [[0, 0], [0.06, 100]] }, ease: true }, effects: [shadow(10, 6, 70)] });

  // ---------------------------------------------------------------- Lower thirds (shape layers)
  var L = "Social Lower Thirds";
  var LT = { pos: [0.5, 0.74], at: 0.25 };
  s("Lower Third Slide In", L, "The bar slides in from the left edge and stops where it was placed.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": IN + "var e = ease(t, 0, 0.5, 0, 1); value + [-(value[0] + thisComp.width * 0.6) * (1 - e), 0]" }) });
  s("Lower Third Slide Out", L, "The bar slides off to the right in the last half second of the layer.", { thumb: { pos: [0.5, 0.74], at: 7.75 }, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": OUT + "var e = ease(t, 0, 0.5, 1, 0); value + [(thisComp.width - value[0] + thisComp.width * 0.6) * e, 0]" }) });
  s("Lower Third Slide In and Out", L, "The bar slides in from the left at the start and out to the left at the end.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": "var t = Math.min(time - inPoint, outPoint - time); var e = ease(t, 0, 0.5, 0, 1); value + [-(value[0] + thisComp.width * 0.6) * (1 - e), 0]" }) });
  s("Lower Third Wipe Reveal", L, "A soft edge uncovers the bar from left to right.", { thumb: LT, effects: [wipeIn(270, 30, 0.6), shadow(10, 12, 40)] });
  s("Lower Third Wipe Away", L, "A soft edge takes the bar away from left to right at the end of the layer.", { thumb: { pos: [0.5, 0.74], at: 7.75 }, effects: [wipeOut(270, 30, 0.6), shadow(10, 12, 40)] });
  s("Lower Third Rise Up", L, "The bar rises from below and fades in.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": IN + "var e = ease(t, 0, 0.5, 0, 1); value + [0, 260 * (1 - e)]", "transform/opacity": IN + "ease(t, 0, 0.35, 0, 100)" }) });
  s("Lower Third Pop Open", L, "The bar opens from its centre outward, wide and thin first.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/scale": IN + "[ease(t, 0, 0.45, 0, 100), ease(t, 0.15, 0.5, 20, 100)]" }) });
  s("Lower Third Split Open", L, "Two halves of the bar part from the middle like doors.", { thumb: LT,
    effects: [fx("ec.transition.venetian", { direction: 0, width: 4000, feather: 0 }, null, { completion: IN + "ease(t, 0, 0.6, 100, 0)" }), shadow(10, 12, 40)] });
  s("Lower Third Glow Settle", L, "The bar fades in inside a bright glow that settles.", { thumb: LT,
    effects: [glow(60, 2.4, 30)].concat([fx("ec.color.exposure", {}, null, { "master/exposure": IN + "ease(t, 0, 0.8, 1.5, 0)" })]),
    layer: lay({ "transform/opacity": IN + "ease(t, 0, 0.4, 0, 100)" }) });
  s("Lower Third Underline Draw", L, "A thin rule draws itself from left to right, then holds.", { thumb: { pos: [0.5, 0.74], size: [0.7, 0.012], at: 0.3 }, effects: [wipeIn(270, 0, 0.5)] });
  s("Lower Third Rise In and Out", L, "The bar rises in at the start and sinks away at the end.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": "var t = Math.min(time - inPoint, outPoint - time); var e = ease(t, 0, 0.5, 0, 1); value + [0, 260 * (1 - e)]", "transform/opacity": "var t = Math.min(time - inPoint, outPoint - time); ease(t, 0, 0.35, 0, 100)" }) });
  s("Lower Third Step In", L, "The bar steps in from the left in three quick jumps.", { thumb: LT, effects: [shadow(12, 14, 45)],
    layer: lay({ "transform/position": IN + "var e = t < 0 ? 0 : Math.min(3, Math.floor(t / 0.1) + 1) / 3; value + [-(value[0] + thisComp.width * 0.6) * (1 - e), 0]" }) });

  // ---------------------------------------------------------------- Call-outs
  var K = "Social Call-outs";
  var KT = { pos: [0.5, 0.45], size: [0.5, 0.1], at: 0.3 };
  s("Call-out Pop", K, "The call-out pops up with a small overshoot.", { thumb: KT, effects: [shadow(10, 10, 50)],
    layer: { keys: { "transform/scale": [[0, [0, 0]], [0.2, [115, 115]], [0.32, [100, 100]]] }, ease: true } });
  s("Call-out Pulse", K, "The call-out swells and settles every second to keep the eye on it.", { thumb: { pos: [0.5, 0.45], size: [0.5, 0.1], at: 0.12 }, effects: [shadow(10, 10, 50)],
    layer: lay({ "transform/scale": "var p = Math.pow(Math.abs(Math.sin(time * Math.PI)), 6); value * (1 + 0.1 * p)" }) });
  s("Call-out Wobble", K, "The call-out shakes side to side for a moment, then rests, every two seconds.", { thumb: { pos: [0.5, 0.45], size: [0.5, 0.1], at: 0.15 }, effects: [shadow(10, 10, 50)],
    layer: lay({ "transform/rotation": "var c = time % 2; c < 0.6 ? value + 7 * Math.sin(c * 30) * (1 - c / 0.6) : value" }) });
  s("Call-out Ping Ring", K, "A ring swells from the layer and fades, over and over. Use it on a circle.", { thumb: { kind: "ellipse", pos: [0.5, 0.45], size: [0.22, 0.12], at: 0.5 },
    layer: lay({ "transform/scale": "var p = (time % 1.2) / 1.2; value * (0.6 + 1.2 * p)", "transform/opacity": "var p = (time % 1.2) / 1.2; value * (1 - p)" }) });
  s("Call-out Underline Sweep", K, "A thin rule sweeps in under the words and stays.", { thumb: { pos: [0.5, 0.45], size: [0.6, 0.012], at: 0.3 }, effects: [wipeIn(270, 0, 0.45)] });
  s("Call-out Marker Swipe", K, "A highlighter swipe crosses the words with a slightly soft edge.", { thumb: { pos: [0.5, 0.45], size: [0.6, 0.06], at: 0.35 }, effects: [wipeIn(270, 24, 0.6)],
    layer: lay({ "transform/opacity": "value * 0.85" }) });
  s("Call-out Arrow Nudge", K, "The call-out nudges back and forth to point at something to its right.", { thumb: { pos: [0.5, 0.45], size: [0.3, 0.06], at: 0.2 },
    layer: lay({ "transform/position": "value + [26 * Math.abs(Math.sin(time * 4)), 0]" }) });
  s("Call-out Spin Reveal", K, "The call-out spins up from nothing and lands upright.", { thumb: KT, effects: [shadow(10, 10, 50)],
    layer: { keys: { "transform/scale": [[0, [0, 0]], [0.5, [100, 100]]], "transform/rotation": [[0, 180], [0.5, 0]], "transform/opacity": [[0, 0], [0.12, 100]] }, ease: true } });

  // ---------------------------------------------------------------- Follow cards
  var C2 = "Social Follow Cards";
  var CT = { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.3 };
  s("Follow Card Slide Up", C2, "The card slides up from the bottom edge and settles.", { thumb: CT, effects: [shadow(16, 20, 50)],
    layer: lay({ "transform/position": IN + "var e = ease(t, 0, 0.55, 0, 1); value + [0, (thisComp.height - value[1] + 200) * (1 - e)]" }) });
  s("Follow Card Drop Bounce", C2, "The card drops from the top of the frame and bounces to rest.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.35 }, effects: [shadow(16, 20, 50)],
    layer: lay({ "transform/position": IN + "var d = t < 0 ? 0 : Math.exp(-4 * t) * Math.abs(Math.cos(6 * t)); value + [0, -(value[1] + 300) * d]" }) });
  s("Follow Card Flip In", C2, "The card turns over like a coin: it narrows to an edge and opens again.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.3 }, effects: [shadow(16, 20, 50)],
    layer: lay({ "transform/scale": IN + "[value[0] * ease(t, 0, 0.6, 0, 1), value[1]]", "transform/opacity": IN + "ease(t, 0, 0.2, 0, 100)" }) });
  s("Follow Card Swing In", C2, "The card swings in like a hanging sign and slowly comes to rest.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.4 }, effects: [shadow(16, 20, 50)],
    layer: lay({ "transform/rotation": IN + "t < 0 ? 0 : value + 24 * Math.exp(-3 * t) * Math.cos(9 * t)", "transform/opacity": IN + "ease(t, 0, 0.2, 0, 100)" }) });
  s("Follow Card Glow Pop", C2, "The card pops up in a halo of light that fades to a soft glow.", { thumb: CT, effects: [glow(50, 1.6, 40)],
    layer: { keys: { "transform/scale": [[0, [70, 70]], [0.25, [108, 108]], [0.4, [100, 100]]], "transform/opacity": [[0, 0], [0.15, 100]] }, ease: true } });
  s("Follow Card Shine", C2, "A band of light crosses the card every two seconds.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.5 },
    effects: [fx("ec.generate.cclightsweep", { direction: -25, width: 40, sweepIntensity: 60, edgeIntensity: 80, lightColor: C("snow"), lightReceptionMode: 0 }, null, { center: "[((time % 2) / 2) * 1.6 - 0.3, 0.5]" }), shadow(16, 20, 50)] });
  s("Follow Card Float", C2, "The card bobs gently, as if it hovers over the video.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.5 }, effects: [shadow(22, 26, 45)],
    layer: lay({ "transform/position": "value + [0, 14 * Math.sin(time * 2.2)]", "transform/rotation": "value + 1.5 * Math.sin(time * 1.4)" }) });
  s("Follow Card Heartbeat", C2, "The card gives two quick beats every two seconds.", { thumb: { pos: [0.5, 0.5], size: [0.78, 0.16], at: 0.15 }, effects: [shadow(16, 20, 50)],
    layer: lay({ "transform/scale": "var c = time % 2; var b = Math.pow(Math.max(0, Math.sin(c * Math.PI * 4)), 4) * (c < 0.5 ? 1 : 0); value * (1 + 0.08 * b)" }) });

  // ---------------------------------------------------------------- Progress bars
  var P = "Social Progress Bars";
  var PT = { pos: [0.5, 0.94], size: [0.88, 0.014], at: 1.2 };
  var FILL = IN + "var p = linear(time, inPoint, outPoint, 0, 1); ";
  function progress(name, desc, angle, feather, extraEffects, thumb) {
    s(name, P, desc, { thumb: thumb || PT, effects: [fx("ec.transition.linearwipe", { angle: angle, feather: feather }, null, { completion: FILL + "100 - p * 100" })].concat(extraEffects || []) });
  }
  progress("Progress Fill Left to Right", "The bar fills from the left over the whole length of the layer.", 270, 0);
  progress("Progress Fill Soft Edge", "The bar fills from the left with a soft leading edge.", 270, 40);
  progress("Progress Drain Left to Right", "The bar empties from the left over the whole length of the layer.", 90, 0);
  progress("Progress Fill Right to Left", "The bar fills from the right, for right-to-left languages.", 90, 0);
  progress("Progress Fill Upward", "A tall bar fills from the bottom to the top.", 180, 0, null, { pos: [0.06, 0.5], size: [0.016, 0.7], at: 1.2 });
  progress("Progress Fill Glow", "The bar fills with a glow that follows its bright edge.", 270, 10, [glow(36, 1.8, 30)]);
  s("Progress Steps Of Eight", P, "The bar fills in eight equal steps.", { thumb: PT, effects: [fx("ec.transition.linearwipe", { angle: 270, feather: 0 }, null,
    { completion: FILL + "100 - Math.ceil(p * 8) / 8 * 100" })] });
  s("Progress Segments", P, "The bar is cut into segments that light up one after another.", { thumb: PT, effects: [fx("ec.transition.linearwipe", { angle: 270, feather: 0 }, null,
    { completion: FILL + "100 - p * 100" }), fx("ec.transition.venetian", { direction: 0, width: 60, feather: 0, completion: 40 })] });
  s("Progress Pulse Finish", P, "The bar fills, then pulses brightly when it is full.", { thumb: PT, effects: [fx("ec.transition.linearwipe", { angle: 270, feather: 0 }, null,
    { completion: FILL + "100 - p * 100" })], layer: lay({ "transform/opacity": "var f = linear(time, inPoint, outPoint, 0, 1); f > 0.97 ? 60 + 40 * Math.abs(Math.sin(time * 8)) : value" }) });

  // ---------------------------------------------------------------- Caption styles (text layers)
  var T = "Social Captions";
  var TT = { pos: [0.5, 0.72], at: 0.4, text: "Watch this" };
  function cap(name, desc, o) { o.thumb = o.thumb || TT; s(name, T, desc, { target: "text", effects: o.effects, layer: o.layer, thumb: o.thumb }); }
  cap("Caption Hard Shadow", "A crisp black drop shadow keeps the words readable on busy video.", { effects: [shadow(10, 0, 100)] });
  cap("Caption Soft Shadow", "A wide soft shadow lifts the words off the picture.", { effects: [shadow(8, 30, 80)] });
  cap("Caption Neon Glow", "A cool glow wraps the words like a neon sign.", { effects: [glow(40, 2, 35), shadow(0, 40, 90, C("sky"))] });
  cap("Caption Warm Glow", "A warm amber glow with a soft shadow.", { effects: [glow(34, 1.7, 40), shadow(0, 36, 85, C("amber"))] });
  cap("Caption Pop In", "The caption pops in with a small overshoot.", { layer: { keys: { "transform/scale": [[0, [70, 70]], [0.12, [112, 112]], [0.22, [100, 100]]], "transform/opacity": [[0, 0], [0.08, 100]] }, ease: true }, effects: [shadow(8, 8, 85)], thumb: { pos: [0.5, 0.72], at: 0.12, text: "Watch this" } });
  cap("Caption Rise In", "The caption rises a little and fades in.", { effects: [shadow(8, 8, 85)], thumb: { pos: [0.5, 0.72], at: 0.15, text: "Watch this" },
    layer: lay({ "transform/position": IN + "value + [0, 50 * (1 - ease(t, 0, 0.3, 0, 1))]", "transform/opacity": IN + "ease(t, 0, 0.3, 0, 100)" }) });
  cap("Caption Slam", "The caption slams in at double size and settles.", { effects: [shadow(10, 4, 90)], thumb: { pos: [0.5, 0.72], at: 0.1, text: "Watch this" },
    layer: { keys: { "transform/scale": [[0, [200, 200]], [0.14, [100, 100]]], "transform/opacity": [[0, 0], [0.06, 100]] }, ease: true } });
  cap("Caption Beat Pulse", "The caption gives a small pulse every half second, on the beat of a 120 BPM track.", { effects: [shadow(8, 8, 85)], thumb: { pos: [0.5, 0.72], at: 0.05, text: "Watch this" },
    layer: lay({ "transform/scale": "var c = (time % 0.5) / 0.5; value * (1 + 0.08 * Math.exp(-6 * c))" }) });
  cap("Caption Float", "The caption drifts up and down slowly.", { effects: [shadow(8, 12, 80)], layer: lay({ "transform/position": "value + [0, 10 * Math.sin(time * 2)]" }) });
  cap("Caption Shake Emphasis", "A short sharp shake in the first half second stresses the words.", { effects: [shadow(8, 4, 90)], thumb: { pos: [0.5, 0.72], at: 0.2, text: "Watch this" },
    layer: lay({ "transform/position": IN + "seedRandom(Math.floor(t * 30), true); t < 0.5 ? value + [random(-14, 14), random(-14, 14)] * (1 - t / 0.5) : value" }) });
  cap("Caption Fade In and Out", "The caption fades in at the start and out at the end of the layer.", { effects: [shadow(8, 8, 85)], thumb: { pos: [0.5, 0.72], at: 0.12, text: "Watch this" },
    layer: lay({ "transform/opacity": "var t = Math.min(time - inPoint, outPoint - time); ease(t, 0, 0.25, 0, 100)" }) });
  cap("Caption Jelly Settle", "The caption wobbles like jelly for a moment, then holds still.", { thumb: { pos: [0.5, 0.72], at: 0.2, text: "Watch this" },
    effects: [fx("ec.distort.wavewarp", { waveType: 0, width: 140, direction: 0, speed: 3 }, null, { height: IN + "t < 0 ? 0 : 18 * Math.exp(-5 * t)" }), shadow(8, 6, 80)] });
})();
