// The strokes over the figure, from `line_buffer.rs`'s buffers. The place, the colour's unpacking and the dither are
// egui-wgpu's own shader's (`egui.wgsl`), operation for operation: don't rearrange them, or a stroke's edge or shade
// moves off what egui draws of the same triangles. It has no texture: a plain mesh samples egui's white texel.

struct Screen {
    // The target, in points.
    size: vec2<f32>,
    // A uniform's size is a multiple of 16.
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> screen: Screen;

struct VsOut {
    @location(0) color: vec4<f32>,
    @builtin(position) position: vec4<f32>,
};

fn unpack_color(color: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(color & 255u),
        f32((color >> 8u) & 255u),
        f32((color >> 16u) & 255u),
        f32((color >> 24u) & 255u),
    ) / 255.0;
}

@vertex
fn vs_main(@location(0) at: vec2<f32>, @location(1) color: u32) -> VsOut {
    var out: VsOut;
    out.color = unpack_color(color);
    out.position = vec4<f32>(
        2.0 * at.x / screen.size.x - 1.0,
        1.0 - 2.0 * at.y / screen.size.y,
        0.0,
        1.0,
    );
    return out;
}

fn interleaved_gradient_noise(n: vec2<f32>) -> f32 {
    let f = 0.06711056 * n.x + 0.00583715 * n.y;
    return fract(52.9829189 * fract(f));
}

// The colour, premultiplied and gamma-space, dithered as egui dithers it: every renderer here has egui's default
// options. One made without dithering would need this left out.
fn dithered(in: VsOut) -> vec4<f32> {
    let noise = (interleaved_gradient_noise(in.position.xy) - 0.5) * 0.95;
    return vec4<f32>(in.color.rgb + noise / (256.0 - 1.0), in.color.a);
}

fn linear_from_gamma_rgb(srgb: vec3<f32>) -> vec3<f32> {
    let cutoff = srgb < vec3<f32>(0.04045);
    let lower = srgb / vec3<f32>(12.92);
    let higher = pow((srgb + vec3<f32>(0.055)) / vec3<f32>(1.055), vec3<f32>(2.4));
    return select(higher, lower, cutoff);
}

@fragment
fn fs_gamma(in: VsOut) -> @location(0) vec4<f32> {
    return dithered(in);
}

// For a target that encodes to sRGB itself.
@fragment
fn fs_linear(in: VsOut) -> @location(0) vec4<f32> {
    let color = dithered(in);
    return vec4<f32>(linear_from_gamma_rgb(color.rgb), color.a);
}
