// The blend state turns what these give into the backdrop, in the place of as much of what is below.

@fragment
fn fs_quad_backdrop(input: QuadVarying) -> @location(0) vec4<f32> {
    return vec4<f32>(shade_quad(input).a);
}

@fragment
fn fs_shadow_backdrop(input: ShadowVarying) -> @location(0) vec4<f32> {
    return vec4<f32>(shade_shadow(input).a);
}
