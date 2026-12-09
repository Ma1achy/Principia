//! The keys. Pass criteria, written before the runs:
//!
//! - Each key part flips exactly itself: an edit of one input changes the digest of that part and of no other, for every
//!   part with an input to edit. Control: the key built without the part, whose digest then does not change.
//! - What is in neither key changes no digest: the window, the lock, the slice frame, the playhead and the hover.
//!   Control: a key made of the whole config's text, which the window changes.
//! - A view that is a pan and a zoom of its anchor keeps the anchor's key; a tilt, a rotation, an out-of-plane slice, a
//!   chart switch or a change to any other part makes the view the anchor; a tilt away and back, at rounding, is the
//!   anchor again with the identical key. Control: the key made of the view itself, which a pan changes.
//! - The same address under two charts or two planes is two identities, and one plane's address is one identity under a
//!   pan. Control: an identity without the plane, under which two planes collide.
//! - A lookup is served only where identity and signature both match. Each signature part misses alone; an ensemble copy
//!   misses the nominal and another copy. Control: a lookup on identity alone, which serves a stale entry.
//! - A schema hash that differs in any one bit, under every bit position, changes the signature and serves nothing.
//!   Control: a signature without the schema.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::contract::render_state::{Hover, Overlays, Palette, Playhead};
use crate::contract::sim_config::{
    Collision, Escape, EscapeRule, Horizon, Integrator, KernelVariant, Links, Lock, Mapping, Plane,
    Quality, Slice, SliceFrame, Stepper, Window, Z_Q3,
};
use crate::stain::{NodeKind, Occupant, StainGraph};

/// A plane with every latent coordinate nonzero, `q₁` along 0 and `q₂` along 1.
fn base() -> SimConfig {
    let axis = |k: usize, s: f64| std::array::from_fn(|i| if i == k { s } else { 0.0 });
    SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            mapping: Default::default(),
        },
        plane: Plane {
            z0: [0.25, -0.5, 0.125, -0.25, 0.375, 0.0625, -0.75, 0.5],
            q1: axis(0, 0.5),
            q2: axis(1, 0.5),
        },
        slice: Slice {
            frame: SliceFrame::along(Z_Q3),
        },
        lock: Lock {
            locked: false,
            z_locked: [0.0; 8],
        },
        links: Links::defaults(),
        integrator: Integrator::default(),
        kernel_variant: KernelVariant::Physics,
        horizon: Horizon { t: 50.0 },
        collision: Collision::default(),
        escape: Escape::default(),
        quality: Quality {},
    }
}

fn base_render() -> RenderState {
    RenderState {
        stain_graph: StainGraph::new(),
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
    }
}

/// Every sim part with its digest in `key`, and the nominal's copy.
fn sim_parts(k: &SimKey) -> Vec<(Part, u64)> {
    let (i, s) = (&k.identity, &k.signature);
    vec![
        (Part::Chart, i.chart),
        (Part::Plane, i.plane),
        (Part::Decode, s.decode),
        (Part::Schema, s.schema),
        (Part::Links, s.links),
        (Part::Integrator, s.integrator),
        (Part::Variant, s.variant),
        (Part::March, s.march),
        (Part::Escape, s.escape),
        (Part::Collision, s.collision),
        (Part::Tier, s.tier),
    ]
}

fn render_parts(k: &RenderKey) -> Vec<(Part, u64)> {
    vec![
        (Part::Stain, k.stain),
        (Part::Overlays, k.overlays),
        (Part::Palette, k.palette),
        (Part::DebugView, k.debug_view),
    ]
}

/// The parts whose digests differ between `a` and `b`.
fn changed(a: &[(Part, u64)], b: &[(Part, u64)]) -> Vec<Part> {
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.1 != y.1)
        .map(|(x, _)| x.0)
        .collect()
}

type SimEdit = fn(&mut SimConfig);
type RenderEdit = fn(&mut RenderState);

/// `edit` flips exactly `part` of the sim key, under the key as `build` makes it.
fn sim_flips_exactly(part: Part, edit: SimEdit, build: &Build) {
    let before = base();
    let mut after = before.clone();
    edit(&mut after);
    let got = changed(
        &sim_parts(&SimKey::build(&before, build)),
        &sim_parts(&SimKey::build(&after, build)),
    );
    assert_eq!(
        got,
        vec![part],
        "{part:?}'s edit must flip exactly {part:?}"
    );
}

/// `edit` flips exactly `part` of the render key, under the key as `build` makes it.
fn render_flips_exactly(part: Part, edit: RenderEdit, build: &Build) {
    let before = base_render();
    let mut after = before.clone();
    edit(&mut after);
    let got = changed(
        &render_parts(&RenderKey::build(&before, build)),
        &render_parts(&RenderKey::build(&after, build)),
    );
    assert_eq!(
        got,
        vec![part],
        "{part:?}'s edit must flip exactly {part:?}"
    );
}

#[cfg(feature = "controls")]
fn dropped(part: Part) -> Build {
    Build {
        omit: Some(part),
        ..Build::current()
    }
}

/// A test that `edit` flips exactly `part`, and its control: the key built without the part.
macro_rules! sim_part {
    ($name:ident, $part:ident, $desc:literal, $msg:literal, $edit:expr) => {
        #[test]
        fn $name() {
            sim_flips_exactly(Part::$part, $edit, &Build::current());
        }
        validation::negative_control!(
            $name,
            $desc,
            expected = $msg,
            sim_flips_exactly(Part::$part, $edit, &dropped(Part::$part))
        );
    };
}

macro_rules! render_part {
    ($name:ident, $part:ident, $desc:literal, $msg:literal, $edit:expr) => {
        #[test]
        fn $name() {
            render_flips_exactly(Part::$part, $edit, &Build::current());
        }
        validation::negative_control!(
            $name,
            $desc,
            expected = $msg,
            render_flips_exactly(Part::$part, $edit, &dropped(Part::$part))
        );
    };
}

sim_part!(
    flip_chart,
    Chart,
    "a key without the chart's mapping",
    "Chart's edit must flip exactly Chart",
    |s| s.chart.mapping[0] = Mapping::Linear
);
sim_part!(
    flip_plane,
    Plane,
    "a key without the plane's anchor",
    "Plane's edit must flip exactly Plane",
    |s| s.plane.z0[5] += 0.5
);
sim_part!(
    flip_links,
    Links,
    "a key without the links",
    "Links's edit must flip exactly Links",
    |s| {
        s.links.mass.params.insert("mu_max".to_owned(), 4.0);
    }
);
sim_part!(
    flip_integrator,
    Integrator,
    "a key without the integrator",
    "Integrator's edit must flip exactly Integrator",
    |s| s.integrator.stepper = Stepper::Yoshida6
);
sim_part!(
    flip_variant,
    Variant,
    "a key without the kernel variant",
    "Variant's edit must flip exactly Variant",
    |s| s.kernel_variant = KernelVariant::BringUp
);
sim_part!(
    flip_march,
    March,
    "a key without the march's loop values",
    "March's edit must flip exactly March",
    |s| s.horizon.t = 100.0
);
sim_part!(
    flip_escape_rule,
    Escape,
    "a key without the escape rule",
    "Escape's edit must flip exactly Escape",
    |s| s.escape.rule = EscapeRule::ALL[1]
);

/// The stop option is read by the march as well as held by the escape group: it flips both parts.
fn stop_option(build: &Build) {
    let (a, mut b) = (base(), base());
    b.escape.stop_on_escape = true;
    assert_eq!(
        changed(
            &sim_parts(&SimKey::build(&a, build)),
            &sim_parts(&SimKey::build(&b, build))
        ),
        vec![Part::March, Part::Escape],
        "the stop option is on both parts"
    );
}

#[test]
fn stop_option_flips_march_and_escape() {
    stop_option(&Build::current());
}

validation::negative_control!(
    stop_option_flips_march_and_escape,
    "a key without the march's loop values, which then misses the stop option",
    expected = "the stop option is on both parts",
    stop_option(&dropped(Part::March))
);

render_part!(
    flip_stain,
    Stain,
    "a key without the stain graph",
    "Stain's edit must flip exactly Stain",
    |r| {
        r.stain_graph
            .add(NodeKind::Constant, Occupant::None)
            .expect("a constant node");
    }
);
render_part!(
    flip_overlays,
    Overlays,
    "a key without the overlays",
    "Overlays's edit must flip exactly Overlays",
    |r| r.overlays.tile_bounds = true
);
render_part!(
    flip_debug_view,
    DebugView,
    "a key without the debug view",
    "DebugView's edit must flip exactly DebugView",
    |r| r.debug_view = true
);

fn versions_flip(omit: Option<Part>) {
    let v = Versions::current();
    let at = |versions| SimKey::build(&base(), &Build { versions, omit });
    let base_key = at(v);
    for (part, versions) in [
        (
            Part::Decode,
            Versions {
                decoder: v.decoder ^ 1,
                ..v
            },
        ),
        (
            Part::Schema,
            Versions {
                schema: v.schema ^ 1,
                ..v
            },
        ),
    ] {
        assert_eq!(
            changed(&sim_parts(&base_key), &sim_parts(&at(versions))),
            vec![part],
            "a version must flip exactly its part"
        );
    }
}

#[test]
fn flip_versions() {
    versions_flip(None);
    assert_eq!(
        Versions::current().schema,
        kernel::payload::PAYLOAD_SCHEMA_VERSION
    );
    assert_ne!(Versions::current().decoder, 0);
}

validation::negative_control!(
    flip_versions,
    "a key without the schema, which a schema change does not flip",
    expected = "a version must flip exactly its part",
    versions_flip(Some(Part::Schema))
);

/// What is in neither key leaves both unchanged: the window, the lock, the slice frame, the playhead and the hover.
fn neither(sim_key_of: impl Fn(&SimConfig) -> u64) {
    let before = base();
    let key = sim_key_of(&before);
    let mut after = before.clone();
    after.chart.window = Window {
        centre: [0.3, 0.6],
        half: [0.125, 0.25],
    };
    assert_eq!(sim_key_of(&after), key, "the window is in neither key");
    after.lock.locked = true;
    after.lock.z_locked = [0.5; 8];
    assert_eq!(sim_key_of(&after), key, "the lock is in neither key");
    after.slice.frame.tau1 = 12.5;
    assert_eq!(sim_key_of(&after), key, "the slice frame is in neither key");
}

#[test]
fn in_neither_key() {
    neither(|s| {
        let k = SimKey::of(s);
        // Fold the key's parts into one number to compare.
        sim_parts(&k)
            .iter()
            .fold(0u64, |h, (_, d)| h.rotate_left(7) ^ d)
    });
    let before = base_render();
    let mut after = before.clone();
    after.playhead.t = 3.5;
    after.hover.at = Some([0.25, 0.75]);
    assert_eq!(RenderKey::of(&before), RenderKey::of(&after));
}

validation::negative_control!(
    in_neither_key,
    "a key made of the whole config's text, which the window changes",
    expected = "the window is in neither key",
    neither(|s| fnv1a64(canonical::to_string(s).expect("text").as_bytes()))
);

/// The view with `edit` applied, against the anchor `base()`.
fn view(edit: impl Fn(&mut SimConfig)) -> SimConfig {
    let mut v = base();
    edit(&mut v);
    v
}

fn pan_zoom(s: &mut SimConfig) {
    for k in 0..8 {
        s.plane.z0[k] += 0.1 * s.plane.q1[k];
        s.plane.q1[k] *= 0.5;
        s.plane.q2[k] *= 0.5;
    }
}

fn tilt(s: &mut SimConfig) {
    s.plane.q1[5] = 0.25;
}

/// A pan and a zoom keep the anchor's key; a tilt makes the view the anchor.
fn pan_keeps_the_key(key_of: impl Fn(&SimConfig, &SimConfig) -> SimKey) {
    let a = base();
    assert_eq!(
        key_of(&a, &view(pan_zoom)),
        SimKey::of(&a),
        "a pan and a zoom keep the anchor's key"
    );
}

#[test]
fn anchored_pan_zoom_and_tilt() {
    pan_keeps_the_key(|a, v| SimKey::of(anchored(a, v)));
    let a = base();
    let pan = view(pan_zoom);
    assert!(std::ptr::eq(anchored(&a, &pan), &a));
    // Tilt, rotation, a slice off the plane, a chart switch, a flip: each a new anchor, a new plane identity, the
    // signature unchanged.
    let swaps: [(&str, SimConfig); 5] = [
        ("tilt", view(tilt)),
        (
            "rotation",
            view(|s| {
                s.plane.q1[0] = 0.5 * 0.8;
                s.plane.q1[1] = 0.5 * 0.6;
            }),
        ),
        ("slice", view(|s| s.plane.z0[4] += 0.3)),
        ("flip", view(|s| s.plane.q1[0] = -0.5)),
        ("chart", view(|s| s.chart.mapping[1] = Mapping::Linear)),
    ];
    for (name, v) in &swaps {
        assert!(std::ptr::eq(anchored(&a, v), v), "{name} is a new anchor");
        let (ka, kv) = (SimKey::of(&a), SimKey::of(anchored(&a, v)));
        assert_ne!(ka.identity, kv.identity, "{name}");
        assert!(!ka.re_integrates(&kv), "{name} invalidates no payload");
    }
    // Another key part with the pan is a new anchor, and a signature change.
    let mut both = pan_zoom_of(&a);
    both.horizon.t = 100.0;
    assert!(std::ptr::eq(anchored(&a, &both), &both));
    assert!(SimKey::of(&a).re_integrates(&SimKey::of(&both)));
    // Tilted and back, at rounding: the anchor again, bit for bit.
    let mut back = a.clone();
    back.plane.z0[2] += 3e-13;
    back.plane.q1[0] += 1e-14;
    assert!(std::ptr::eq(anchored(&a, &back), &a));
    assert_eq!(SimKey::of(anchored(&a, &back)), SimKey::of(&a));
}

fn pan_zoom_of(a: &SimConfig) -> SimConfig {
    let mut v = a.clone();
    pan_zoom(&mut v);
    v
}

validation::negative_control!(
    anchored_pan_zoom_and_tilt,
    "a key made of the view itself, which a pan changes",
    expected = "a pan and a zoom keep the anchor's key",
    pan_keeps_the_key(|_, v| SimKey::of(v))
);

/// The identities of the same address under each of the planes and charts, as `identity_of` makes them.
fn distinct_identities(identity_of: impl Fn(&SimConfig) -> SliceIdentity) -> usize {
    let quad = QuadAddress {
        level: 2,
        i: 1,
        j: 3,
    };
    let anchors = [
        base(),
        view(tilt),
        view(|s| s.plane.q1[0] = 0.5 * 0.8),
        view(|s| s.plane.z0[4] += 0.3),
        view(|s| s.chart.mapping[0] = Mapping::Linear),
    ];
    anchors
        .iter()
        .map(|a| CacheIdentity {
            slice: identity_of(a),
            quad,
        })
        .collect::<HashSet<_>>()
        .len()
}

#[test]
fn cache_identity() {
    assert_eq!(
        distinct_identities(SliceIdentity::of),
        5,
        "two planes or two charts under one address are one identity"
    );
    // A pan keeps the identity and a new address is a new one.
    let a = base();
    let q = |level, i, j| {
        CacheIdentity::new(anchored(&a, &view(pan_zoom)), QuadAddress { level, i, j })
    };
    assert_eq!(
        q(1, 0, 0),
        CacheIdentity::new(
            &a,
            QuadAddress {
                level: 1,
                i: 0,
                j: 0
            }
        )
    );
    assert_ne!(q(1, 0, 0), q(1, 1, 0));
}

validation::negative_control!(
    cache_identity,
    "an identity without the plane, under which every plane collides",
    expected = "two planes or two charts under one address are one identity",
    {
        let build = dropped(Part::Plane);
        assert_eq!(
            distinct_identities(|a| SliceIdentity::build(a, &build)),
            5,
            "two planes or two charts under one address are one identity"
        );
    }
);

/// A cache of payloads by identity, each with the signature it was computed under.
type Cache = HashMap<CacheIdentity, (CompatSignature, u32)>;

/// The payload for `want` under `signature`: identity and signature both match.
fn lookup(cache: &Cache, want: &CacheIdentity, signature: &CompatSignature) -> Option<u32> {
    cache
        .get(want)
        .filter(|(have, _)| have == signature)
        .map(|(_, payload)| *payload)
}

/// A lookup on the identity alone.
#[cfg(feature = "controls")]
fn lookup_identity_only(cache: &Cache, want: &CacheIdentity, _: &CompatSignature) -> Option<u32> {
    cache.get(want).map(|(_, payload)| *payload)
}

/// Each signature part, edited alone, misses; the unedited config hits.
fn each_part_misses(lookup: impl Fn(&Cache, &CacheIdentity, &CompatSignature) -> Option<u32>) {
    let a = base();
    let id = CacheIdentity::new(&a, QuadAddress::root());
    let mut cache = Cache::new();
    cache.insert(id, (CompatSignature::of(&a), 7));
    assert_eq!(lookup(&cache, &id, &CompatSignature::of(&a)), Some(7));
    for (part, edit) in [
        (
            Part::Links,
            (|s: &mut SimConfig| {
                s.links.mass.params.insert("mu_max".to_owned(), 4.0);
            }) as SimEdit,
        ),
        (Part::Integrator, |s| {
            s.integrator.stepper = Stepper::Yoshida6
        }),
        (Part::Variant, |s| s.kernel_variant = KernelVariant::BringUp),
        (Part::March, |s| s.horizon.t = 100.0),
        (Part::Escape, |s| s.escape.stop_on_escape = true),
    ] {
        let edited = view(edit);
        assert_eq!(
            lookup(&cache, &id, &CompatSignature::of(&edited)),
            None,
            "a changed {part:?} misses the cache"
        );
    }
}

#[test]
fn compat_signature() {
    each_part_misses(lookup);
    // An ensemble copy misses the nominal and another copy; the nominal is the signature with no copy and nothing of
    // the ensemble's size.
    let a = base();
    let nominal = CompatSignature::of(&a);
    let (c0, c1) = (
        CompatSignature::of_copy(&a, 0),
        CompatSignature::of_copy(&a, 1),
    );
    assert_eq!(nominal.copy, None);
    assert_ne!(nominal, c0);
    assert_ne!(c0, c1);
    assert_eq!(
        CompatSignature {
            copy: Some(1),
            ..nominal
        },
        c1
    );
    assert_eq!(
        nominal,
        CompatSignature::of(&a),
        "a pure function of the config"
    );
}

validation::negative_control!(
    compat_signature,
    "a lookup on identity alone, which serves a payload computed under another physics",
    expected = "misses the cache",
    each_part_misses(lookup_identity_only)
);

fn occupant_changes_signature(build: &Build) {
    use crate::contract::sim_config::Regularisation;
    let a = base();
    for stepper in Stepper::ALL
        .into_iter()
        .filter(|s| *s != a.integrator.stepper)
    {
        let v = view(|s| s.integrator.stepper = stepper);
        let (ka, kv) = (SimKey::build(&a, build), SimKey::build(&v, build));
        assert_eq!(ka.identity, kv.identity);
        assert!(
            ka.re_integrates(&kv),
            "the occupant is on the signature: {stepper:?}"
        );
    }
    for r in Regularisation::ALL
        .into_iter()
        .filter(|r| *r != a.integrator.regularisation)
    {
        let v = view(|s| s.integrator.regularisation = r);
        assert!(
            SimKey::build(&a, build).re_integrates(&SimKey::build(&v, build)),
            "the occupant is on the signature: {r:?}"
        );
    }
}

#[test]
fn signature_occupant() {
    occupant_changes_signature(&Build::current());
}

validation::negative_control!(
    signature_occupant,
    "a signature without the integrator",
    expected = "the occupant is on the signature",
    occupant_changes_signature(&dropped(Part::Integrator))
);

/// The signature under schema versions differing in each bit, against the build's: every one misses.
fn schema_bits_miss(build_of: impl Fn(Versions) -> Build) {
    let a = base();
    let v = Versions::current();
    let id = CacheIdentity::new(&a, QuadAddress::root());
    let mut cache = Cache::new();
    cache.insert(id, (CompatSignature::build(&a, None, &build_of(v)), 1));
    for bit in 0..64 {
        let flipped = Versions {
            schema: v.schema ^ (1 << bit),
            ..v
        };
        let sig = CompatSignature::build(&a, None, &build_of(flipped));
        assert_eq!(
            lookup(&cache, &id, &sig),
            None,
            "schema bit {bit} serves a stale payload"
        );
    }
}

#[test]
fn stale_schema() {
    schema_bits_miss(|versions| Build {
        versions,
        omit: None,
    });
}

validation::negative_control!(
    stale_schema,
    "a signature without the schema, which serves every stale payload",
    expected = "serves a stale payload",
    schema_bits_miss(|versions| Build {
        versions,
        omit: Some(Part::Schema),
    })
);

/// Two views differing only in a link parameter share no entry.
fn link_params_split(build: &Build) {
    let with = |mu: f64| {
        let mut s = base();
        s.links.mass.params.insert("mu_max".to_owned(), mu);
        SimKey::build(&s, build)
    };
    let (a, b) = (with(4.0), with(5.0));
    assert_eq!(a.identity, b.identity);
    assert_ne!(a.signature, b.signature, "a link parameter is on the key");
}

#[test]
fn sim_key_link_params() {
    link_params_split(&Build::current());
}

validation::negative_control!(
    sim_key_link_params,
    "a key without the links' parameters",
    expected = "a link parameter is on the key",
    link_params_split(&dropped(Part::Links))
);
