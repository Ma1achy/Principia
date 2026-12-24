// The Chazy lane: each sample's Chazy fields, which the CPU reads out of the stored record with the kernel's own
// classifier (`engine::field::chazy`). The assembler places this block where a node calls one of its
// `_read` functions, and `shade_at` writes `chazy_index`. Don't write the classifier here instead: two copies of the rule would part at a sign change.
//
// An element is `vec4<u32>`: the codes and flags (`render::chazy_lane::Chazy::words`' packing, bit 31 set where the run
// measured them), q's bits and the bits of the time the class was decided. No lane bound reads as one zero element, not measured.
@group(2) @binding(7) var<storage, read> chazy_lane: array<vec4<u32>>;

// The sample `chazy_read` reads.
var<private> chazy_index: u32;

// A sample's Chazy fields: `known` false where the run's records do not hold what the classifier reads.
struct ChazyRead {
    known: bool,
    final_motion: u32,
    status: u32,
    structure: u32,
    q: f32,
}

// A Chazy source's `w` where the run did not measure the field; 0 where it did.
const CHAZY_NOT_MEASURED: f32 = 1.0;

fn chazy_element() -> vec4<u32> {
    return chazy_lane[min(chazy_index, arrayLength(&chazy_lane) - 1u)];
}

// When the coarse class was decided, +∞ while it is not, and CHAZY_NOT_MEASURED where the run did not measure it, else 0.
fn chazy_decided_read() -> vec2<f32> {
    let e = chazy_element();
    if (((e.x >> 30u) & 1u) == 0u) { return vec2<f32>(canonical_nan(), CHAZY_NOT_MEASURED); }
    return vec2<f32>(bitcast<f32>(e.z), 0.0);
}

// 1 where the coarse class is another than at the previous playhead, else 0, and CHAZY_NOT_MEASURED where there was none,
// else 0.
fn chazy_changed_read() -> vec2<f32> {
    let e = chazy_element();
    if (((e.x >> 29u) & 1u) == 0u) { return vec2<f32>(canonical_nan(), CHAZY_NOT_MEASURED); }
    return vec2<f32>(f32((e.x >> 28u) & 1u), 0.0);
}

fn chazy_read() -> ChazyRead {
    let e = chazy_element();
    return ChazyRead(
        (e.x >> 31u) != 0u,
        e.x & 15u,
        (e.x >> 4u) & 15u,
        (e.x >> 8u) & 15u,
        bitcast<f32>(e.y),
    );
}
