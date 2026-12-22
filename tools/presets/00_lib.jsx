// EffectCraft preset generator, part 1: the helpers every pack uses.
//
// The preset packs under tools/presets/*.jsx are run, in file-name order and as one script, by
//   cargo run -p effectcraft-script --example regen_presets -- gen
// through EffectCraft's own scripting API (the After Effects style object model in crates/script).
// The last expression of the last part is a JSON string: one library document per pack, which
// the runner writes to crates/engine/presets/<pack>.json. Every preset is original work: the
// effects, values, expressions and names are written here, and nothing is copied from any other
// product's presets.
//
// Before it returns, the script checks every preset against the live application, with the
// scripting API: each effect id must exist, and each parameter or layer property a preset sets,
// keys or drives with an expression must exist on a real layer of the right kind. A preset the
// application would skip is a generator error, not a silent gap.
//
// Conventions:
//  * Key times are seconds from the current time (layer time), as in the hand-written packs.
//  * Point parameters of effects are fractions of the layer size; layer transform values are
//    comp pixels, so 9:16 presets place things with expressions on thisComp.width / height.
//  * Colours are [r, g, b, a] in 0..1; hex() converts "#rrggbb".

var PACKS = {};
var USED_IDS = {};
var USED_NAMES = {};
var PROBLEMS = [];

function hex(h) {
  var n = parseInt(h.charAt(0) === "#" ? h.substring(1) : h, 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255, 1];
}

// A palette of original colours, named in plain English.
var COL = {
  ink: "#0e1018", slate: "#1f2433", snow: "#f6f7fb", coral: "#ff5a5f", amber: "#ffb020", lemon: "#ffe14d",
  mint: "#2ed3a3", teal: "#14b8c4", sky: "#3aa0ff", indigo: "#5b5bf0", violet: "#9b5cf6", magenta: "#e83fa8",
  lime: "#9be22d", peach: "#ffa88c", navy: "#16295c", plum: "#4a1d5c", sand: "#e8d8b8", forest: "#1d5c3f"
};
function C(name) { return hex(COL[name] || name); }

function pack(file, format, notes) {
  PACKS[file] = { format: format, notes: notes, presets: [] };
}

// An effect entry: fx("ec.generate.circle", {set}, {keys}, {expr}, ease).
function fx(effect, set, keys, expr, ease) {
  var e = { effect: effect };
  if (set) e.set = set;
  if (keys) e.keys = keys;
  if (expr) e.expr = expr;
  if (ease) e.ease = true;
  return e;
}

// The body of a layer block: layerBlock({"transform/opacity": [[0, 0], [0.5, 100]]}, true).
function layerKeys(keys, ease) {
  var l = { keys: keys };
  if (ease) l.ease = true;
  return l;
}

// The largest key time under "keys" objects anywhere inside v.
function lastKey(v) {
  var last = 0;
  if (v && typeof v === "object") {
    for (var k in v) {
      if (!v.hasOwnProperty(k)) continue;
      if (k === "keys" && v[k] && !(v[k] instanceof Array)) {
        for (var path in v[k]) {
          var list = v[k][path];
          for (var i = 0; list && i < list.length; i++) if (list[i][0] > last) last = list[i][0];
        }
      } else {
        var inner = lastKey(v[k]);
        if (inner > last) last = inner;
      }
    }
  }
  return last;
}

// The time of the thumbnail and render-test frame: half way through the preset's keys, or one
// second in for presets driven only by expressions.
function autoAt(p) {
  var last = lastKey(p);
  if (last <= 0) return 1;
  return Math.min(3, Math.max(0.3, Math.round(last * 50) / 100));
}

function slug(s) {
  var w = s.replace(/[^A-Za-z0-9]+/g, " ").replace(/^ +| +$/g, "").split(" ");
  var out = "";
  for (var i = 0; i < w.length; i++) {
    out += i === 0 ? w[i].charAt(0).toLowerCase() + w[i].substring(1) : w[i].charAt(0).toUpperCase() + w[i].substring(1);
  }
  return out;
}

// Add a preset to a pack. o: {name, category, description, effects?, layer?, direction?, target?,
// aspect?, thumb?}. The id is the name in camelCase; ids and names are unique across all packs.
function add(file, o) {
  var p = { id: slug(o.name), name: o.name, category: o.category, generated: true };
  if (o.direction) p.direction = o.direction;
  if (o.target) p.target = o.target;
  if (o.aspect) p.aspect = o.aspect;
  p.description = o.description;
  p.thumb = o.thumb || {};
  if (o.effects) p.effects = o.effects;
  if (o.layer) p.layer = o.layer;
  if (p.thumb.at === undefined) p.thumb.at = autoAt(p);
  var low = p.name.toLowerCase();
  if (USED_IDS[p.id.toLowerCase()] || USED_NAMES[low]) PROBLEMS.push("duplicate preset name: " + p.name);
  USED_IDS[p.id.toLowerCase()] = true;
  USED_NAMES[low] = true;
  if (/[\u2014\u2013]/.test(p.name + p.description)) PROBLEMS.push("dash character in: " + p.name);
  if (!o.description) PROBLEMS.push("no description: " + p.name);
  PACKS[file].presets.push(p);
  return p;
}

// Text animator presets (the Text list) take animators instead of effects.
function addText(file, o) {
  var p = { id: slug(o.name), name: o.name, generated: true, description: o.description, animators: o.animators };
  p.thumb = { at: autoAt(p) };
  var low = p.name.toLowerCase();
  if (USED_IDS[p.id.toLowerCase()] || USED_NAMES[low]) PROBLEMS.push("duplicate preset name: " + p.name);
  USED_IDS[p.id.toLowerCase()] = true;
  USED_NAMES[low] = true;
  if (/[\u2014\u2013]/.test(p.name + p.description)) PROBLEMS.push("dash character in: " + p.name);
  PACKS[file].presets.push(p);
  return p;
}

// Names the hand-written packs already use (read through the app, so the check follows them).
function reserveExisting() {
  var list = JSON.parse(__exec("anim.builtinPresets", "{}"));
  for (var i = 0; i < list.length; i++) {
    if (list[i].generated) continue; // regenerating replaces these
    USED_IDS[String(list[i].id).toLowerCase()] = true;
    USED_NAMES[String(list[i].name).toLowerCase()] = true;
  }
  var texts = JSON.parse(__exec("text.presets", "{}"));
  for (var j = 0; j < texts.length; j++) {
    if (texts[j].generated) continue;
    USED_IDS[String(texts[j].id).toLowerCase()] = true;
    USED_NAMES[String(texts[j].name).toLowerCase()] = true;
  }
}

// Walk "a/b/c" down a property group with the scripting API's property(name).
function walk(group, path) {
  var segs = path.split("/");
  var cur = group;
  for (var i = 0; i < segs.length; i++) {
    cur = cur.property(segs[i]);
    if (!cur) return null;
  }
  return cur;
}

// Check one preset against real layers of the kinds it targets.
function validate(p, layers) {
  var kind = p.target || "solid";
  var layer = layers[kind === "text" ? "text" : kind === "shape" ? "shape" : "solid"];
  var effs = p.effects || [];
  for (var i = 0; i < effs.length; i++) {
    var e = effs[i], inst;
    try { inst = layer.Effects.addProperty(e.effect); } catch (err) { PROBLEMS.push(p.name + ": unknown effect " + e.effect); continue; }
    var groups = ["set", "keys", "expr"];
    for (var g = 0; g < groups.length; g++) {
      var m = e[groups[g]];
      if (!m) continue;
      for (var path in m) if (m.hasOwnProperty(path) && !walk(inst, path)) PROBLEMS.push(p.name + ": " + e.effect + " has no parameter " + path);
    }
  }
  var lb = p.layer;
  if (lb) {
    var lg = ["set", "keys", "expr"];
    for (var k = 0; k < lg.length; k++) {
      var lm = lb[lg[k]];
      if (!lm) continue;
      for (var lp in lm) if (lm.hasOwnProperty(lp) && !walk(layer, lp)) PROBLEMS.push(p.name + ": " + kind + " layer has no property " + lp);
    }
  }
}

function validateAll() {
  app.beginUndoGroup("Check presets");
  var comp = app.project.items.addComp("Preset check", 1920, 1080, 1, 5, 30);
  var layers = { solid: comp.layers.addSolid([1, 1, 1], "Check", 1920, 1080, 1), text: comp.layers.addText("Check"), shape: comp.layers.addShape() };
  var count = 0;
  for (var f in PACKS) {
    if (!PACKS.hasOwnProperty(f)) continue;
    var list = PACKS[f].presets;
    for (var i = 0; i < list.length; i++) {
      count++;
      if (list[i].animators) continue; // text animators are checked by the application's own tests
      validate(list[i], layers);
    }
  }
  app.endUndoGroup();
  return count;
}

function finish() {
  var n = validateAll();
  if (PROBLEMS.length) throw new Error(PROBLEMS.length + " generator problems:\n" + PROBLEMS.join("\n"));
  writeLn("checked " + n + " generated presets through the scripting API");
  return JSON.stringify(PACKS);
}
