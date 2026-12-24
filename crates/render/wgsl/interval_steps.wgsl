
// Each sample's steps in the interval that ends at the landing shown, one word a sample, all ones where they are not
// known. The assembler places this before a node that calls `interval_steps`, and only its pipeline binds the buffer. A
// picture with no counts binds one word, so a sample past the buffer's end is not known either.
@group(2) @binding(6) var<storage, read> interval_steps_lane: array<u32>;

// The sample being shaded, set where the walk begins.
var<private> interval_steps_sample: u32;

// The steps of the sample being shaded, NaN where they are not known.
fn interval_steps() -> f32 {
    if (interval_steps_sample >= arrayLength(&interval_steps_lane)) {
        return canonical_nan();
    }
    let n = interval_steps_lane[interval_steps_sample];
    if (n == 0xffffffffu) {
        return canonical_nan();
    }
    return f32(n);
}
