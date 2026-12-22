//! The site-blend presets (`crates/render/presets/production/`): each file is the shape direction n̂ into the shipped
//! site blend, its sites, colours, kernel and blend space the generators' (`render::colour::{sites, swatch}`), value for
//! value. Set `PRINCIPIA_BLESS=1` to write the files after a change to a generator. Control: a preset taken as the next
//! one fails.

use std::collections::BTreeMap;

use engine::contract::render_state::{NodeKind, Occupant};
use engine::contract::stain::preset;
use engine::contract::stain::preset::Section;
use render::colour::field_ramp::Lut;
use render::colour::site_blend::{Kernel, Preset, Space};
use render::colour::space::linear_to_oklab;
use render::colour::{sites, swatch};
use validation::negative_control;

/// Each preset's file and setting.
fn settings() -> Vec<(&'static str, Preset)> {
    let (l, c) = swatch::preset_lc();
    let of = |kernel, space, sites, colours| Preset {
        kernel,
        space,
        sites,
        colours,
    };
    let vmf = |kappa| Kernel::Vmf { kappa };
    // The ring's 16 sites round the ramp, then the poles at its two ends.
    let ring: Vec<_> = sites::ring(16, 0.0, 0.0)
        .into_iter()
        .chain([[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]])
        .collect();
    let round: Vec<_> = swatch::lut(&|t| Lut::Viridis.colour(t), 16)
        .into_iter()
        .chain([1.0, 0.0].map(|t| linear_to_oklab(Lut::Viridis.colour(t))))
        .collect();
    vec![
        ("vmf_full", Preset::vmf_oklab(3.0)),
        (
            "vmf_oi",
            of(
                vmf(3.0),
                Space::Oklab,
                sites::axes6(),
                swatch::okabe_ito(l, c),
            ),
        ),
        (
            "voronoi_6",
            of(
                Kernel::Nearest,
                Space::Rgb,
                sites::axes6(),
                swatch::oi_cycle(6),
            ),
        ),
        (
            "octant",
            of(
                Kernel::Nearest,
                Space::Rgb,
                sites::corner8(),
                swatch::oi_cycle(8),
            ),
        ),
        (
            "fibonacci",
            // The plan is unclear here; chose 32 sites, because the node's lists hold no more.
            of(
                Kernel::Nearest,
                Space::Rgb,
                sites::fib(32),
                swatch::golden_angle(32, l, c),
            ),
        ),
        (
            "soft_voronoi",
            of(
                Kernel::TopK { k: 2, ks: 8.0 },
                Space::Rgb,
                sites::axes6(),
                swatch::oi_cycle(6),
            ),
        ),
        ("viridis_sphere", of(vmf(4.0), Space::Rgb, ring, round)),
    ]
}

fn params(p: &Preset) -> BTreeMap<String, Vec<f64>> {
    p.params()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|(n, v)| (n.to_owned(), v))
        .collect()
}

fn check(settings: &[(&str, Preset)]) {
    for (id, want) in settings {
        let path = format!(
            "{}/../render/presets/production/{id}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        if std::env::var_os("PRINCIPIA_BLESS").is_some() {
            let text = std::fs::read_to_string(&path).expect("the file");
            let mut v: serde_json::Value = serde_json::from_str(&text).expect("JSON");
            v["graph"]["nodes"][2]["params"] = serde_json::json!(params(want));
            let text = serde_json::to_string_pretty(&v).expect("JSON") + "\n";
            std::fs::write(&path, text).expect("write the file");
            continue;
        }
        let g = preset::graph(Section::Production, id).unwrap_or_else(|e| panic!("{e}"));
        let map = g
            .nodes()
            .find(|n| n.kind == NodeKind::Map)
            .expect("the map");
        assert_eq!(map.occupant, Occupant::Named("site_blend".into()));
        assert_eq!(map.params, params(want), "`{id}` is its generators'");
        let source = g
            .node(g.origin(map.id, 0).expect("a wire"))
            .expect("a source");
        assert_eq!(g.source_field(source).as_deref(), Some("n"), "`{id}`");
        g.lower().unwrap_or_else(|e| panic!("`{id}`: {e}"));
    }
}

#[test]
fn site_blend_presets_are_their_generators() {
    check(&settings());
}

negative_control!(
    site_blend_presets_are_their_generators,
    "each preset taken as the next",
    expected = "is its generators'",
    {
        let mut s = settings();
        let ids: Vec<&str> = s.iter().map(|(id, _)| *id).collect();
        for (k, (id, _)) in s.iter_mut().enumerate() {
            *id = ids[(k + 1) % ids.len()];
        }
        check(&s)
    }
);
