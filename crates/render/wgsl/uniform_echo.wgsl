
// The uniform echo's table (render::uniform_echo): the march's uniforms as sent and as received, and the read side's as
// sent. The assembler places this before a node that reads it, and only its pipeline binds the buffer.
struct UniformEcho {
    size: vec2<u32>,
    march: array<vec2<u32>, 11>,
    read: array<u32, 6>,
    thresholds: array<vec2<u32>, 256>,
}
@group(2) @binding(8) var<storage, read> uniform_echo_table: UniformEcho;

// The sample being shaded, set where the walk begins.
var<private> uniform_echo_sample: u32;

// Whether the values are known.
fn uniform_echo_known() -> bool { return uniform_echo_table.size.x != 0u; }

// The sample's place in the picture, [0, 1)², y up: each of a supersampled picture's copies is the whole picture.
fn uniform_echo_uv() -> vec2<f32> {
    let size = max(uniform_echo_table.size, vec2<u32>(1u));
    let at = vec2<u32>(uniform_echo_sample % size.x, (uniform_echo_sample / size.x) % size.y);
    return (vec2<f32>(at) + 0.5) / vec2<f32>(size);
}

// Value `k` of the march's, sent and received.
fn uniform_echo_march(k: u32) -> vec2<u32> { return uniform_echo_table.march[min(k, 10u)]; }

// Value `k` of the read side's, as sent.
fn uniform_echo_read(k: u32) -> u32 { return uniform_echo_table.read[min(k, 5u)]; }

// Threshold `k`, sent and received.
fn uniform_echo_threshold(k: u32) -> vec2<u32> { return uniform_echo_table.thresholds[min(k, 255u)]; }
