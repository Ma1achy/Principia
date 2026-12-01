// @name Type error
// @uniform strength: f32 = 0.5 [0, 1]
// @control strength slider "Strength"
fn colour(ctx: Ctx) -> vec3<f32> {
    let level = uniforms.strength;
    return level;
}
