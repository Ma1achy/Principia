//! The table route's probe: per sample, where the fragment's backwards table puts the state the test region holds for
//! it (`crate::table_route::Packed::with_queries`), read back as words. The route is [`crate::table_route::WGSL`]'s
//! `tbl_place`: the table's nearest node, then `steps` Newton steps on the chart's generated forward code (none: the
//! table alone). It is the route Chart position and the round-trip presets read; the probe is the view that reads it
//! as raw words.

use super::{Preset, ENCODE_WGSL, SHARED_WGSL};
use crate::bind::ViewOutput;
use crate::table_route;

/// The preset's name.
pub const NAME: &str = "TABLE ROUTE";

/// The words a probe holds, by index: the chart point `(u, v)` as f32 bits 0–1, the node 2, the flags 3 (bit 0 found,
/// bit 1 the time reverse answered), the squared residual 4 and the squared distance to the node 5, both in the blocks'
/// metric at f32; 6 and 7 are zero.
pub const PROBE_WORDS: usize = 8;

/// The probe's word groups, four words a group: one render each.
pub const PROBE_GROUPS: u32 = (PROBE_WORDS / 4) as u32;

/// The probe's group `group`: `scan` the key cells a side the search reads (0: the baked bucket), `steps` the Newton
/// steps.
pub fn probe(group: u32, scan: u32, steps: u32) -> Preset {
    let view = format!(
        "{SHARED_WGSL}{ENCODE_WGSL}\n{}\n
fn view(rc: RenderContext, l0: Lanes) -> vec4<u32> {{
    let q = tbl_query_blocks(l0.tile.sample_index);
    let t = tbl_place(q, {scan}u, {steps}u);
    var w: array<u32, {PROBE_WORDS}>;
    w[0] = bitcast<u32>(t.uv.x);
    w[1] = bitcast<u32>(t.uv.y);
    w[2] = t.node;
    w[3] = select(0u, 1u, t.ok) | select(0u, 2u, t.reversed);
    w[4] = bitcast<u32>(t.res2);
    w[5] = bitcast<u32>(t.d2);
    w[6] = 0u;
    w[7] = 0u;
    return vec4<u32>(w[{a}], w[{b}], w[{c}], w[{e}]);
}}
",
        table_route::WGSL,
        a = 4 * group,
        b = 4 * group + 1,
        c = 4 * group + 2,
        e = 4 * group + 3,
    );
    Preset {
        name: NAME,
        view,
        output: ViewOutput::Words,
    }
}
