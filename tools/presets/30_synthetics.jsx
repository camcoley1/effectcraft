// Preset pack: Synthetics (generated into synthetics.json). Light, energy and texture made
// entirely from EffectCraft's generator, noise and simulation effects: no footage needed.
(function () {
  var F = "synthetics", CAT = "Synthetics";
  function bg(color) { return fx("ec.generate.fill", { color: C(color) }); }
  function syn(name, desc, effects, thumb) { add(F, { name: name, category: CAT, description: desc, effects: effects, thumb: thumb }); }
  var BEAM = "ec.generate.beam", LIGHTNING = "ec.generate.advancedlightning", FLARE = "ec.generate.lensflare", WAVES = "ec.generate.radiowaves",
      RAYS = "ec.generate.cclightrays", SWEEP = "ec.generate.cclightsweep", BURST = "ec.generate.cclightburst";
  function tint(a, b) { return fx("ec.color.tint", { black: C(a), white: C(b) }); }

  // Beams.
  syn("Laser Sweep", "A thin red beam swings across the frame from one corner to the other.",
    [bg("ink"), fx(BEAM, { startPoint: [0.1, 0.9], length: 100, startThickness: 24, endThickness: 24, softness: 60, insideColor: [1, 0.9, 0.9, 1], outsideColor: C("coral"), compositeOnOriginal: true }, null,
      { endPoint: "[thisComp.width*(0.5 + 0.45*Math.cos(time*0.8)), thisComp.height*(0.1 + 0.3*(0.5 + 0.5*Math.sin(time*0.8)))]" })]);
  syn("Horizon Beam", "A long bright bar rests on the horizon with a soft blue halo.",
    [bg("navy"), fx(BEAM, { startPoint: [0.05, 0.62], endPoint: [0.95, 0.62], length: 100, startThickness: 60, endThickness: 60, softness: 120, insideColor: C("snow"), outsideColor: C("sky"), compositeOnOriginal: true })]);
  syn("Pulse Beam", "A beam throbs from hairline to heavy.",
    [bg("plum"), fx(BEAM, { startPoint: [0.1, 0.5], endPoint: [0.9, 0.5], length: 100, softness: 50, insideColor: C("snow"), outsideColor: C("magenta"), compositeOnOriginal: true }, null,
      { startThickness: "20 + 120*Math.abs(Math.sin(time*3))", endThickness: "20 + 120*Math.abs(Math.sin(time*3))" })]);
  syn("Crossing Beams", "Two beams cross in the middle in warm and cool light.",
    [bg("ink"), fx(BEAM, { startPoint: [0.05, 0.15], endPoint: [0.95, 0.85], length: 100, startThickness: 36, endThickness: 36, softness: 80, insideColor: C("snow"), outsideColor: C("amber"), compositeOnOriginal: true }),
      fx(BEAM, { startPoint: [0.05, 0.85], endPoint: [0.95, 0.15], length: 100, startThickness: 36, endThickness: 36, softness: 80, insideColor: C("snow"), outsideColor: C("sky"), compositeOnOriginal: true })]);
  syn("Shooting Streak", "A short bright streak flies across and loops.",
    [bg("ink"), fx(BEAM, { startThickness: 8, endThickness: 50, softness: 60, insideColor: C("snow"), outsideColor: C("sky"), compositeOnOriginal: true }, null,
      { startPoint: "[thisComp.width*(((time*0.5) % 1.4) - 0.3), thisComp.height*(0.2 + ((time*0.5) % 1.4)*0.4)]", endPoint: "[thisComp.width*(((time*0.5) % 1.4) + 0.15), thisComp.height*(0.2 + ((time*0.5) % 1.4)*0.4 + 0.08)]" })]);

  // Lightning.
  syn("Storm Strike", "A white bolt with a blue glow strikes from the top of the frame.",
    [bg("ink"), fx(LIGHTNING, { lightningType: 1, origin: [0.5, 0.0], direction: [0.5, 0.95], "glowSettings/glowColor": C("sky"), "glowSettings/glowRadius": 60, "coreSettings/coreRadius": 4, forking: 30 }, null, { conductivityState: "time*2" })]);
  syn("Side Bolt", "A bolt crackles from the left edge to the right.",
    [bg("navy"), fx(LIGHTNING, { lightningType: 0, origin: [0.02, 0.5], direction: [0.98, 0.5], "glowSettings/glowColor": C("indigo"), "glowSettings/glowRadius": 50, "coreSettings/coreRadius": 3, turbulence: 1.4 }, null, { conductivityState: "time*3" })]);
  syn("Violet Arc", "A looping violet arc jumps between two points.",
    [bg("ink"), fx(LIGHTNING, { lightningType: 3, origin: [0.3, 0.7], direction: [0.7, 0.3], "glowSettings/glowColor": C("violet"), "glowSettings/glowRadius": 70, "coreSettings/coreColor": [1, 0.95, 1, 1], "coreSettings/coreRadius": 4 }, null, { conductivityState: "time*4" })]);
  syn("Forking Crackle", "A heavily branching bolt spreads in many small forks.",
    [bg("slate"), fx(LIGHTNING, { lightningType: 4, origin: [0.5, 0.5], "glowSettings/glowColor": C("mint"), "glowSettings/glowRadius": 40, "coreSettings/coreRadius": 2, forking: 60, decay: 0.5 }, null, { conductivityState: "time*2" })]);
  syn("Flicker Bolt", "A vertical bolt that flickers on and off at random.",
    [bg("ink"), fx(LIGHTNING, { lightningType: 6, origin: [0.5, 0.0], direction: [0.5, 1.0], "glowSettings/glowColor": C("lemon"), "glowSettings/glowRadius": 60, "coreSettings/coreRadius": 4 }, null,
      { conductivityState: "time*5", "glowSettings/glowOpacity": "seedRandom(Math.floor(time*10), true); random() < 0.3 ? 10 : 80" })]);

  // Flares and light.
  syn("Midday Flare", "A bright white flare slides across the upper part of the frame.",
    [bg("navy"), fx(FLARE, { flareBrightness: 120, lensType: 0 }, null, { flareCenter: "[thisComp.width*(0.15 + 0.7*(0.5 + 0.5*Math.sin(time*0.6))), thisComp.height*0.25]" })]);
  syn("Prime Flare", "A tight flare with long spikes sits in the corner.",
    [bg("ink"), fx(FLARE, { flareCenter: [0.78, 0.22], flareBrightness: 130, lensType: 1, spikeLength: 160 })]);
  syn("Warm Flare", "A slow amber flare drifts across a dark wall.",
    [bg("plum"), fx(FLARE, { flareBrightness: 110, lensType: 2, flareColor: C("amber"), spikeColor: C("peach") }, null, { flareCenter: "[thisComp.width*(0.2 + 0.6*(time/6 % 1)), thisComp.height*0.4]" })]);
  syn("Window Rays", "Soft shafts of light fan out from the top-left of the frame.",
    [bg("navy"), fx("ec.generate.fourcolor", { "positionsColors/color1": C("sky"), "positionsColors/color2": C("indigo"), "positionsColors/color3": C("navy"), "positionsColors/color4": C("ink"), blend: 100 }),
      fx(RAYS, { center: [0.1, 0.0], colorFromSource: true, intensity: 140, radius: 60 }, null, { radius: "50 + 15*Math.sin(time*0.8)" })]);
  syn("Sunburst", "Bright rays burst from the centre.",
    [bg("coral"), fx("ec.generate.circle", { radius: 160, "feather/feather": 120, color: C("snow"), blendingMode: 1 }), fx(BURST, { center: [0.5, 0.5], intensity: 140, rayLength: 70, setColor: true, color: C("lemon") }, null, { rayLength: "45 + 15*Math.sin(time*2)" })]);
  syn("Shine Pass", "A diagonal band of white light passes over the layer once a second.",
    [bg("indigo"), fx(SWEEP, { direction: -30, width: 60, sweepIntensity: 70, edgeIntensity: 100, lightColor: C("snow") }, null, { center: "[thisComp.width*((time % 2)/2*1.6 - 0.3), thisComp.height*0.5]" })]);
  syn("Slow Shine", "A wide, gentle band of light travels left to right.",
    [bg("forest"), fx(SWEEP, { direction: 10, width: 140, sweepIntensity: 55, edgeIntensity: 20, lightColor: C("lime") }, null, { center: "[thisComp.width*((time % 6)/6*1.8 - 0.4), thisComp.height*0.5]" })], { at: 3 });

  // Waves.
  syn("Sonar Pulse", "Round waves leave the centre and fade out.",
    [bg("navy"), fx(WAVES, { "polygon/sides": 64, "waveMotion/frequency": 1, "waveMotion/expansion": 700, "waveMotion/lifespan": 3, "waveStroke/color": C("mint"), "waveStroke/startWidth": 24, "waveStroke/endWidth": 6, "waveStroke/fadeOutTime": 1.2 })], { at: 2.2 });
  syn("Square Ripples", "Square waves grow outward from the centre.",
    [bg("ink"), fx(WAVES, { "polygon/sides": 4, "waveMotion/frequency": 1.2, "waveMotion/expansion": 800, "waveMotion/lifespan": 3, "waveStroke/color": C("amber"), "waveStroke/startWidth": 26, "waveStroke/endWidth": 8, "waveStroke/fadeOutTime": 1 })], { at: 2.2 });
  syn("Starburst Waves", "Star-shaped waves ring outward.",
    [bg("plum"), fx(WAVES, { "polygon/sides": 10, "polygon/star": true, "waveMotion/frequency": 1, "waveMotion/expansion": 700, "waveMotion/lifespan": 3, "waveStroke/color": C("peach"), "waveStroke/startWidth": 24, "waveStroke/endWidth": 7, "waveStroke/fadeOutTime": 1 })], { at: 2.2 });
  syn("Hex Ripples", "Hexagonal waves widen and spin slowly.",
    [bg("forest"), fx(WAVES, { "polygon/sides": 6, "waveMotion/frequency": 1, "waveMotion/expansion": 700, "waveMotion/spin": 25, "waveMotion/lifespan": 3, "waveStroke/color": C("lime"), "waveStroke/startWidth": 22, "waveStroke/endWidth": 6, "waveStroke/fadeOutTime": 1 })], { at: 2.2 });

  // Textures and particles.
  syn("Static Snow", "Grainy television static in black and white.",
    [bg("ink"), fx("ec.noise.noise", { amount: 100, color: false })]);
  syn("Oil Slick", "Slow swirls of teal, violet and pink, like oil on water.",
    [fx("ec.noise.turbulent", { fractalType: 1, contrast: 120, "transform/scale": 160, blendingMode: 1 }, null, { evolution: "time*30" }),
      fx("ec.color.tritone", { highlights: C("peach"), midtones: C("violet"), shadows: C("teal") })]);
  syn("Molten Sheet", "Rolling orange and black lava.",
    [fx("ec.noise.fractal", { fractalType: 3, contrast: 150, "transform/scale": 120, complexity: 5 }, null, { evolution: "time*50" }),
      fx("ec.color.tritone", { highlights: C("lemon"), midtones: C("coral"), shadows: C("ink") })]);
  syn("Drifting Dust", "Fine pale specks float slowly across a dark room.",
    [bg("ink"), fx("ec.sim.ccsnowfall", { flakes: 6000, size: 6, speed: 15, wind: 60, opacity: 70 })]);  syn("Soft Snowfall", "Large soft flakes fall slowly through the dark.",
    [bg("navy"), fx("ec.sim.ccsnowfall", { flakes: 3000, size: 12, speed: 60 })]);
  syn("Night Rain", "Thin diagonal rain on a dark street.",
    [bg("slate"), fx("ec.sim.ccrainfall", { drops: 3500, size: 3, wind: 30, opacity: 85, color: [0.8, 0.9, 1, 1] })]);
  syn("Rising Bubbles", "Round bubbles float upward through blue water.",
    [bg("teal"), fx("ec.sim.ccbubbles", { bubbleAmount: 80, bubbleSize: 1.4, bubbleSpeed: 0.4 })]);
  syn("Vignette Dusk", "A deep vignette closes in on a warm gradient.",
    [fx("ec.generate.gradientramp", { start: [0.5, 0.0], startColor: C("peach"), end: [0.5, 1.0], endColor: C("plum") }), fx("ec.stylize.ccvignette", { amount: 70 })]);
})();
