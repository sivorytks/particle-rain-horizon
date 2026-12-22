// One pipeline for every effect. The sprites are in the buffer: two words each (the first
// texel's word and width<<16|height), then RGBA texels. A quad names its sprite in uv.x as
// 2 * index + u, and 2 more in uv.y keeps its faint texels (the "blended" render type).
// fog_data is the game's fog: its colour, then the four distances.

fn word(i: u32) -> u32 {
    return bitcast<u32>(sprites[i / 4u][i % 4u]);
}

fn linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

fn encoded(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3<f32>(0.0031308));
}

fn linear_fog(d: f32, start: f32, end: f32) -> f32 {
    if d <= start {
        return 0.0;
    }
    if d >= end {
        return 1.0;
    }
    return (d - start) / (end - start);
}

fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {
    let index = u32(floor(input.uv.x * 0.5));
    let u = clamp(input.uv.x - f32(index) * 2.0, 0.0, 0.9999);
    let blended = input.uv.y > 1.5;
    let v = clamp(input.uv.y - select(0.0, 2.0, blended), 0.0, 0.9999);
    let offset = word(index * 2u);
    let size = word(index * 2u + 1u);
    let width = size >> 16u;
    let height = size & 0xffffu;
    if width == 0u {
        discard;
    }
    let x = u32(u * f32(width));
    let y = u32(v * f32(height));
    let texel = unpack4x8unorm(word(offset + y * width + x));
    let alpha = texel.a * input.color.a;
    if alpha < select(0.1, 0.004, blended) {
        discard;
    }
    // The game multiplies and fogs particles in encoded colour.
    let color = texel.rgb * encoded(input.color.rgb);
    let p = input.position;
    let around = fog_data[1];
    let fog = max(
        linear_fog(length(p), around.x, around.y),
        linear_fog(max(length(p.xz), abs(p.y)), around.z, around.w),
    );
    let fogged = mix(color, fog_data[0].rgb, fog * fog_data[0].a);
    return vec4<f32>(linear(fogged), alpha);
}
