struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) origin: vec2f,
    @location(1) @interpolate(flat) color: vec4f,
}

@group(0) @binding(0) var pixels: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@vertex
fn vs_main(
    @builtin(vertex_index) corner: u32,
    @location(0) bounds: vec4f,
    @location(1) origin: vec2f,
    @location(2) color: vec4f,
) -> VertexOutput {
    let x = select(bounds.x, bounds.z, (corner & 1u) != 0u);
    let y = select(bounds.y, bounds.w, corner >= 2u);
    return VertexOutput(vec4f(x, y, 0.0, 1.0), origin, color);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let extent = vec2i(textureDimensions(pixels));
    if any(fract(in.origin) != vec2f(0.0)) {
        let uv = (in.position.xy - in.origin) / vec2f(extent);
        return textureSampleLevel(pixels, linear_sampler, uv, 0.0) * in.color;
    }
    let offset = vec2i(in.position.xy) - vec2i(in.origin);
    return textureLoad(pixels, clamp(offset, vec2i(0), extent - vec2i(1)), 0) * in.color;
}
