//! Set Channels, CC RepeTile and Mirror arrive as EffectCraft's effects of the same name. Each is
//! built into `synthetic.aep` (`fx_inject`) with the definitions a user's After Effects 25.5 project
//! recorded for it (parameter types, valid maxima, `pard` defaults, item counts and `pdnm` items;
//! docs/aep-format.md 3.7); the values are our own. What the tests expect comes from those records
//! and from EffectCraft's own item names, not from an import run.

use crate::import::fx_inject::{Default as Dflt, Fx, bytes_with_effect, losses, near, other, popup, pt, record, slider, sspc, tdmn, v};
use crate::import::helpers::comp;
use effectcraft_aep::ParamKind as K;
use effectcraft_aep::import::{ImportOptions, ImportResult, LossCategory, import};
use effectcraft_aep::{Body, Chunk, Project as AepProject, parse};
use effectcraft_keyframe::Value;
use effectcraft_project::{GroupKind, ParamUi, Project, PropGroup};

const SYNTHETIC: &[u8] = include_bytes!("../../fixtures/synthetic.aep");

const CHANNELS: &[&str] = &["Red", "Green", "Blue", "Alpha", "Luminance", "Hue", "Lightness", "Saturation", "Full", "Off"];
const TILING: &[&str] = &[
    "Repeat",
    "Checker Flip H",
    "Checker Flip V",
    "Unfold",
    "Checker 180 deg",
    "Checker Flip 45 deg",
    "Checker 90 deg CCW",
    "Checker 90 deg CW",
    "Rosette",
    "Random",
    "None",
    "(-",
    "Turn CW",
    "Turn CCW",
    "Twist",
    "Slide",
    "Brick",
];

/// Set Channels as recorded: Source Layer / Set ... To pairs (defaults items 1 to 4), then the
/// Stretch Layers To Fit checkbox (default on).
fn set_channels(items: &'static [&'static str], values: Vec<(usize, f64)>) -> Fx {
    let layer = |name| other(K::Layer, name, Dflt::None);
    Fx {
        match_name: "ADBE Set Channels",
        name: "Set Channels",
        defs: vec![
            layer("Source Layer 1"),
            popup("Set Red To Source 1's", 1, items),
            layer("Source Layer 2"),
            popup("Set Green To Source 2's", 2, items),
            layer("Source Layer 3"),
            popup("Set Blue To Source 3's", 3, items),
            layer("Source Layer 4"),
            popup("Set Alpha To Source 4's", 4, items),
            other(K::Checkbox, "If Layer Sizes Differ", Dflt::Number(1.0)),
        ],
        values,
        data: vec![],
        keys: vec![],
    }
}

/// CC RepeTile as recorded: four integer sliders (valid max 20 000), Tiling (17 items), Blend
/// Borders (fixed, valid max 1).
fn repetile(values: Vec<(usize, f64)>, keys: Vec<(usize, Vec<(i32, f64)>)>) -> Fx {
    let expand = |name| slider(K::IntSlider, name, 0.0, (0.0, 20000.0));
    Fx {
        match_name: "CC RepeTile",
        name: "CC RepeTile",
        defs: vec![
            expand("Expand Right"),
            expand("Expand Left"),
            expand("Expand Down"),
            expand("Expand Up"),
            popup("Tiling", 1, TILING),
            slider(K::FixedSlider, "Blend Borders", 0.0, (0.0, 1.0)),
        ],
        values,
        data: vec![],
        keys,
    }
}

/// How `fx` is changed after it is built: layer parameters (`parT` index, `tdpi` layer id), point
/// values (`parT` index, fractions), and whether the popups lose their item names (`pdnm`).
#[derive(Clone, Default)]
struct Extra {
    layers: Vec<(usize, u32)>,
    points: Vec<(usize, [f64; 2])>,
    no_items: bool,
    /// The image sequence item's size (the layer that holds the effect), when not 8 x 8.
    size: Option<(u32, u32)>,
}

/// The children of a `LIST` chunk.
fn kids<'c, 'a>(c: &'c mut Chunk<'a>) -> &'c mut Vec<Chunk<'a>> {
    match &mut c.body {
        Body::List { children, .. } => children,
        _ => panic!("not a LIST"),
    }
}

/// Visits every chunk below `chunks`.
fn visit(chunks: &mut [Chunk<'_>], f: &mut dyn FnMut(&mut Chunk<'_>)) {
    for c in chunks {
        f(c);
        visit(c.children_mut(), f);
    }
}

fn bytes(fx: &Fx, extra: &Extra) -> Vec<u8> {
    let bytes = bytes_with_effect(fx.match_name, |t| {
        let mut s = sspc(fx, t);
        for part in kids(&mut s).iter_mut() {
            if part.is_list(b"parT") && extra.no_items {
                kids(part).retain(|k| !k.is(b"pdnm"));
            }
            if part.is_list(b"tdgp") {
                let values = kids(part);
                for (i, id) in &extra.layers {
                    let mut r = record(t, 0.0);
                    kids(&mut r).push(Chunk::data(*b"tdpi", id.to_be_bytes().to_vec()));
                    values.push(tdmn(&format!("{}-{i:04}", fx.match_name)));
                    values.push(r);
                }
                for (i, [x, y]) in &extra.points {
                    let mut r = record(t, *x);
                    // Two components (`tdb4` byte 3), the second double of `cdat`.
                    for c in kids(&mut r).iter_mut() {
                        if let Body::Data(d) = &mut c.body {
                            match &c.id {
                                b"cdat" => d.to_mut()[8..16].copy_from_slice(&y.to_be_bytes()),
                                b"tdb4" => d.to_mut()[3] = 2,
                                _ => {}
                            }
                        }
                    }
                    values.push(tdmn(&format!("{}-{i:04}", fx.match_name)));
                    values.push(r);
                }
            }
        }
        s
    });
    let Some((w, h)) = extra.size else { return bytes };
    let mut file = parse(&bytes).unwrap();
    let mut resized = 0;
    // The image sequence item (`Pin ` with a PNG `opti`): its size is u32 width / height at 30 / 34
    // of its `sspc`.
    visit(&mut file.chunks, &mut |c| {
        if !c.is_list(b"Pin ") || !c.children().iter().any(|k| k.is(b"opti") && k.bytes().is_some_and(|d| d.starts_with(b"png!"))) {
            return;
        }
        for k in kids(c).iter_mut().filter(|k| k.is(b"sspc")) {
            if let Body::Data(d) = &mut k.body {
                let d = d.to_mut();
                d[30..34].copy_from_slice(&w.to_be_bytes());
                d[34..38].copy_from_slice(&h.to_be_bytes());
                resized += 1;
            }
        }
    });
    assert_eq!(resized, 1, "the image sequence item");
    effectcraft_aep::write(&file).unwrap()
}

/// Imports `bytes`: the project, the result and the composition `C`.
fn import_all(bytes: &[u8]) -> (Project, ImportResult) {
    let mut project = Project::default();
    let none = |_: &str| false;
    let r = import(&mut project, bytes, &ImportOptions { allow_losses: true, ..ImportOptions::new(&none) }).unwrap();
    (project, r)
}

/// The first effect `effect` of the project.
fn effect_of(p: &Project, effect: &str) -> PropGroup {
    p.comps()
        .flat_map(|(_, c)| c.layers.iter())
        .find_map(|l| {
            l.props.sub("effects").and_then(|fx| {
                fx.children.iter().filter_map(|n| n.as_group()).find(|g| matches!(&g.kind, GroupKind::Effect { effect: e } if e == effect)).cloned()
            })
        })
        .unwrap_or_else(|| panic!("no {effect}"))
}

/// The name of the EffectCraft popup item `id` of `g` is set to.
fn item(g: &PropGroup, id: &str) -> String {
    let prop = g.prop(id).unwrap_or_else(|| panic!("no {id}"));
    let (Value::Enum(i), ParamUi::Popup { options }) = (&prop.value, &prop.ui) else { panic!("{id}: {:?}", prop.value) };
    options[*i as usize].to_string()
}

/// The file ids of composition `C`'s layers in `SYNTHETIC`: the layer with the effects, another
/// one and that one's position (top first).
fn layer_ids() -> (u32, u32, usize) {
    let file = parse(SYNTHETIC).unwrap();
    let proj = AepProject::new(&file).unwrap();
    let c = proj.all_items().into_iter().filter(|i| i.name().as_deref() == Some("C")).find_map(|i| i.comp()).expect("C");
    let layers: Vec<_> = c.layers().collect();
    let owner = layers.iter().find(|l| !l.effects().is_empty()).expect("the effect layer");
    let at = layers.iter().position(|l| l.id() != owner.id()).expect("another layer");
    (owner.id().unwrap(), layers[at].id().unwrap(), at)
}

/// The four source layers: another layer of the composition, the effect's own layer, no record
/// (the default, the layer itself) and None. The popups keep their defaults, which are After
/// Effects' items Red, Green, Blue and Alpha.
#[test]
fn set_channels_names_its_source_layers_and_keeps_the_default_channels() {
    let (own, other_id, other_at) = layer_ids();
    let fx = set_channels(CHANNELS, vec![]);
    let (p, r) = import_all(&bytes(&fx, &Extra { layers: vec![(1, other_id), (3, own), (7, 0)], ..Extra::default() }));
    let g = effect_of(&p, "ec.channel.setchannels");
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    let other = comp(&p, &r, "C").1.layers[other_at].id;
    assert_eq!(v(&g, "sourceLayer1"), Value::Layer(Some(other.0)));
    // EffectCraft's unset layer is the effect's own layer; None stays the explicit None.
    assert_eq!(v(&g, "sourceLayer2"), Value::Layer(None));
    assert_eq!(v(&g, "sourceLayer3"), Value::Layer(None));
    assert_eq!(v(&g, "sourceLayer4"), Value::Layer(Some(effectcraft_project::NO_LAYER)));
    for (id, want) in [("setRedTo", "Red"), ("setGreenTo", "Green"), ("setBlueTo", "Blue"), ("setAlphaTo", "Alpha")] {
        assert_eq!(item(&g, id), want, "{id}");
    }
    assert_eq!(v(&g, "stretchLayersToFit"), Value::Bool(true), "the recorded default is on");
}

/// Set items map by name: After Effects' list has no Half, so its item 10 (Off) is EffectCraft's
/// Off, not the tenth EffectCraft item. The checkbox switched off arrives off.
#[test]
fn set_channels_items_map_by_name() {
    let fx = set_channels(CHANNELS, vec![(2, 5.0), (4, 10.0), (6, 9.0), (8, 6.0), (9, 0.0)]);
    let (p, r) = import_all(&bytes(&fx, &Extra::default()));
    let g = effect_of(&p, "ec.channel.setchannels");
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    for (id, want) in [("setRedTo", "Luminance"), ("setGreenTo", "Off"), ("setBlueTo", "Full"), ("setAlphaTo", "Hue")] {
        assert_eq!(item(&g, id), want, "{id}");
    }
    assert_eq!(v(&g, "stretchLayersToFit"), Value::Bool(false));
}

/// Without `pdnm` the table's items are used when the file's item count (`pard` 60) is theirs; a
/// popup with another count is reported, not guessed.
#[test]
fn set_channels_without_item_names_uses_the_recorded_list_only_at_its_count() {
    let no_items = Extra { no_items: true, ..Extra::default() };
    let fx = set_channels(CHANNELS, vec![(4, 10.0)]);
    let (p, r) = import_all(&bytes(&fx, &no_items));
    let g = effect_of(&p, "ec.channel.setchannels");
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    assert_eq!(item(&g, "setRedTo"), "Red");
    assert_eq!(item(&g, "setGreenTo"), "Off");
    assert_eq!(item(&g, "setAlphaTo"), "Alpha");

    const WITH_HALF: &[&str] = &["Red", "Green", "Blue", "Alpha", "Luminance", "Hue", "Lightness", "Saturation", "Full", "Half", "Off"];
    let fx = set_channels(WITH_HALF, vec![]);
    let (_, r) = import_all(&bytes(&fx, &no_items));
    let lost = losses(&r, LossCategory::Effects, fx.match_name);
    assert_eq!(lost.iter().filter(|d| d.contains("names no popup items")).count(), 4, "{lost:?}");
}

/// Expand sliders as stored pixels, one keyed; Tiling by name; Blend Borders' 0..1 fraction as a
/// percentage. A Tiling item EffectCraft does not have is reported and the default kept.
#[test]
fn repetile_imports_expansion_keys_tiling_and_blend() {
    let fx = repetile(vec![(1, 960.0), (3, 12.0), (5, 4.0), (6, 0.25)], vec![(2, vec![(0, 0.0), (25_600, 480.0)])]);
    let (p, r) = import_all(&bytes(&fx, &Extra::default()));
    let g = effect_of(&p, "ec.stylize.ccrepetile");
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    near(&g, "expandRight", 960.0);
    near(&g, "expandDown", 12.0);
    near(&g, "expandUp", 0.0);
    let keys = &g.prop("expandLeft").expect("expandLeft").keys;
    assert_eq!(keys.len(), 2);
    assert!(matches!((&keys[0].value, &keys[1].value), (Value::Scalar(a), Value::Scalar(b)) if a.abs() < 1e-9 && (b - 480.0).abs() < 1e-9), "{keys:?}");
    assert_eq!(item(&g, "tiling"), "Unfold");
    near(&g, "blendBorders", 25.0);

    // Item 5, Checker 180 deg, turns every other tile by 180 degrees: EffectCraft's Checker Flip.
    let fx = repetile(vec![(5, 5.0)], vec![]);
    let (p, r) = import_all(&bytes(&fx, &Extra::default()));
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    assert_eq!(item(&effect_of(&p, "ec.stylize.ccrepetile"), "tiling"), "Checker Flip");

    // Item 9, Rosette, has no counterpart.
    let fx = repetile(vec![(5, 9.0)], vec![]);
    let (p, r) = import_all(&bytes(&fx, &Extra::default()));
    let lost = losses(&r, LossCategory::Effects, fx.match_name);
    assert!(lost.iter().any(|d| d.contains("'Rosette' has no counterpart")), "{lost:?}");
    assert_eq!(item(&effect_of(&p, "ec.stylize.ccrepetile"), "tiling"), "Repeat", "EffectCraft's default kept");
}

/// After Effects accepts 20 000 pixels on every side; on the 8 x 8 layer that asks for far more
/// than EffectCraft grows a layer to, so it is reported (the value is still imported as stored).
/// The expansions of a user's project on a 1920 x 1080 layer (9 600 left, 960 right) fit.
#[test]
fn repetile_reports_an_expansion_past_the_size_limit() {
    let fx = repetile(vec![(1, 20000.0), (2, 20000.0), (3, 20000.0), (4, 20000.0)], vec![]);
    let (p, r) = import_all(&bytes(&fx, &Extra::default()));
    let lost = losses(&r, LossCategory::Effects, fx.match_name);
    assert_eq!(lost.iter().filter(|d| d.contains("size limit")).count(), 1, "{lost:?}");
    near(&effect_of(&p, "ec.stylize.ccrepetile"), "expandLeft", 20000.0);

    let fx = repetile(vec![(1, 960.0), (2, 9600.0)], vec![]);
    let (_, r) = import_all(&bytes(&fx, &Extra { size: Some((1920, 1080)), ..Extra::default() }));
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
}

/// Keyed sides are judged together: left 10 000 -> 0 while right goes 0 -> 10 000 always grows the
/// 8 x 8 layer to 10 008 x 8, within the limits, although each side alone reaches 10 000; both
/// growing to 20 000 at once is past them.
#[test]
fn repetile_judges_keyed_expansions_together() {
    let opposing = repetile(vec![], vec![(1, vec![(0, 0.0), (25_600, 10000.0)]), (2, vec![(0, 10000.0), (25_600, 0.0)])]);
    let (_, r) = import_all(&bytes(&opposing, &Extra::default()));
    assert!(losses(&r, LossCategory::Effects, opposing.match_name).is_empty(), "{:?}", r.report.losses);

    let together = repetile(vec![], vec![(1, vec![(0, 0.0), (25_600, 20000.0)]), (2, vec![(0, 0.0), (25_600, 20000.0)])]);
    let (_, r) = import_all(&bytes(&together, &Extra::default()));
    let lost = losses(&r, LossCategory::Effects, together.match_name);
    assert_eq!(lost.iter().filter(|d| d.contains("size limit")).count(), 1, "{lost:?}");
}

/// Reflection Center is a fraction of the layer: on a 16 x 8 layer a centre outside it stays
/// outside, in layer pixels. Without a record the `pard` default 100, 50 (percent) is the middle of
/// the right edge.
#[test]
fn mirror_center_is_a_fraction_of_a_non_square_layer() {
    let fx = Fx {
        match_name: "ADBE Mirror",
        name: "Mirror",
        defs: vec![other(K::Point, "Reflection Center", Dflt::Point(100.0, 50.0)), other(K::Angle, "Reflection Angle", Dflt::Number(0.0))],
        values: vec![(2, 30.0)],
        data: vec![],
        keys: vec![],
    };
    let size = Some((16, 8));
    let (p, r) = import_all(&bytes(&fx, &Extra { points: vec![(1, [2.0, -0.5])], size, ..Extra::default() }));
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    let g = effect_of(&p, "ec.distort.mirror");
    pt(&g, "center", [32.0, -4.0]);
    near(&g, "angle", 30.0);

    let (p, _) = import_all(&bytes(&fx, &Extra { size, ..Extra::default() }));
    let g = effect_of(&p, "ec.distort.mirror");
    pt(&g, "center", [16.0, 4.0]);
    near(&g, "angle", 30.0);
}

/// No expansion leaves the layer as both renderers draw it, even a layer past the size limit
/// (20 000 x 8): no loss.
#[test]
fn repetile_without_expansion_on_an_oversized_layer_is_no_loss() {
    let fx = repetile(vec![(5, 4.0)], vec![]);
    let (_, r) = import_all(&bytes(&fx, &Extra { size: Some((20000, 8)), ..Extra::default() }));
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
}

/// An expression on an expansion decides it only while rendering: a note in the limitations (it
/// does not block an import), not a loss.
#[test]
fn repetile_expansion_expression_is_noted_not_lost() {
    let fx = repetile(vec![], vec![]);
    let bytes = bytes_with_effect(fx.match_name, |t| {
        let mut s = sspc(&fx, t);
        for part in kids(&mut s).iter_mut().filter(|c| c.is_list(b"tdgp")) {
            let mut r = record(t, 0.0);
            kids(&mut r).push(Chunk::data(*b"Utf8", b"20000".to_vec()));
            let values = kids(part);
            values.push(tdmn("CC RepeTile-0002"));
            values.push(r);
        }
        s
    });
    let (p, r) = import_all(&bytes);
    let g = effect_of(&p, "ec.stylize.ccrepetile");
    assert!(g.prop("expandLeft").is_some_and(|p| p.has_expression()), "the expression is imported");
    assert!(losses(&r, LossCategory::Effects, fx.match_name).is_empty(), "{:?}", r.report.losses);
    assert!(r.report.limitations.iter().any(|l| l.contains("(CC RepeTile)") && l.contains("expression")), "{:?}", r.report.limitations);
}
