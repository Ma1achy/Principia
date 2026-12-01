// @version 1
// @name Version two name
fn colour(ctx: Ctx) -> vec3<f32> {
    let level = 0.5;
    return vec3<f32>(lut8_at(level, level));
}
