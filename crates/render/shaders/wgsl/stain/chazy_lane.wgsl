// The Chazy lane: each sample's Chazy fields, which the CPU reads out of the stored record with the kernel's own
// classifier (`engine::field::chazy`). The assembler places this block where a node calls `chazy_read`, and `shade_at`
// writes `chazy_index`. Don't write the classifier here instead: two copies of the rule would part at a sign change.
//
// An element is `vec2<u32>`: the codes (`render::chazy_lane::Chazy::words`' packing, bit 31 set where the run measured
// them) and q's bits. No lane bound reads as one zero element, not measured.
@group(2) @binding(7) var<storage, read> chazy_lane: array<vec2<u32>>;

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

fn chazy_read() -> ChazyRead {
    let e = chazy_lane[min(chazy_index, arrayLength(&chazy_lane) - 1u)];
    return ChazyRead(
        (e.x >> 31u) != 0u,
        e.x & 15u,
        (e.x >> 4u) & 15u,
        (e.x >> 8u) & 15u,
        bitcast<f32>(e.y),
    );
}
