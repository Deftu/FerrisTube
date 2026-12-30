// --- glow --- //

struct GlowParams {
    bounds: Bounds,
    mask: Bounds,
    red: vec4<f32>,
    green: vec4<f32>,
    blue: vec4<f32>,
    // Lengths are in heights of the picture. These two are half the size of the picture, and of the glow.
    picture: vec2<f32>,
    area: vec2<f32>,
    reach: f32,
    edge: f32,
    fade_start: f32,
    fade_power: f32,
    blur_step: vec2<f32>,
    // In steps.
    blur_sigma: f32,
    seconds: f32,
    brightness: f32,
    contrast: f32,
    saturation: f32,
    has_bars: f32,
    opacity: f32,
    pad_1: f32,
    pad_2: f32,
    pad_3: f32,
}

@group(2) @binding(0) var<uniform> glow: GlowParams;

struct GlowVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) texture_position: vec2<f32>,
}

@vertex
fn vs_glow_cover(@builtin(vertex_index) vertex_id: u32) -> GlowVarying {
    var out = GlowVarying();
    out.texture_position = vec2<f32>(f32((vertex_id << 1u) & 2u), f32(vertex_id & 2u));
    out.position = vec4<f32>(out.texture_position * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

const GLOW_BAR_SAMPLES: u32 = 32u;
const GLOW_BAR_LIMIT: f32 = 0.36;
const GLOW_BAR_LUMA: f32 = 0.04;
const GLOW_BAR_SECONDS: f32 = 0.5;
const GLOW_BAR_STEP: f32 = 0.02;

// Counts the black lines at one side of the picture, up to `limit`.
fn glow_black_lines(is_column: bool, is_from_end: bool, size: vec2<u32>, limit: u32) -> u32 {
    let count = select(size.y, size.x, is_column);
    let length = select(size.x, size.y, is_column);
    let grey = 128.0 / 255.0;
    for (var lines = 0u; lines < limit; lines += 1u) {
        let at = select(lines, count - 1u - lines, is_from_end);
        for (var i = 0u; i < GLOW_BAR_SAMPLES; i += 1u) {
            let along = (2u * i + 1u) * length / (2u * GLOW_BAR_SAMPLES);
            let luma = textureLoad(t_luma, select(vec2<u32>(along, at), vec2<u32>(at, along), is_column), 0).r;
            if (dot(vec4<f32>(luma, grey, grey, 1.0), glow.red) > GLOW_BAR_LUMA) {
                return lines;
            }
        }
    }
    return limit;
}

// The left pixel is about the bars above and below the picture, the right one about those beside it.
// They hold: the bars in use, another size that was just seen, for how many seconds, and 1.
@fragment
fn fs_glow_bars(input: GlowVarying) -> @location(0) vec4<f32> {
    let is_column = input.position.x > 1.0;
    let last = textureLoad(t_bars, vec2<i32>(input.position.xy), 0);
    let size = textureDimensions(t_luma);
    let count = select(size.y, size.x, is_column);
    let limit = u32(f32(count) * GLOW_BAR_LIMIT);
    let lines = min(
        glow_black_lines(is_column, false, size, limit),
        glow_black_lines(is_column, true, size, limit),
    );
    // A black picture says nothing about its bars.
    if (lines >= limit) {
        return vec4<f32>(last.xy, 0.0, last.w);
    }
    let seen = f32(lines) / f32(count);
    let tolerance = 2.5 / f32(count);
    if (last.w == 0.0 || seen < last.x - GLOW_BAR_STEP) {
        return vec4<f32>(seen, seen, 0.0, 1.0);
    }
    // Compression blurs the edge of the bars by a few lines, and a dark scene can look like bigger bars for a moment.
    let is_same = seen >= last.x - tolerance && seen <= last.x + 0.5 / f32(count);
    if (is_same || abs(seen - last.y) > tolerance) {
        return vec4<f32>(last.x, seen, 0.0, 1.0);
    }
    let next = min(seen, last.y);
    let seconds = last.z + glow.seconds;
    if (seconds > GLOW_BAR_SECONDS) {
        return vec4<f32>(next, next, 0.0, 1.0);
    }
    return vec4<f32>(last.x, next, seconds, 1.0);
}

fn glow_strength(beyond: f32, half_picture: f32) -> f32 {
    let start = max(glow.fade_start, -half_picture);
    let way = saturate((beyond - start) / max(glow.reach - start, 0.0001));
    return 1.0 - pow(way, glow.fade_power);
}

const GLOW_TAPS: u32 = 4u;

// Rings of `edge` around the picture, each showing the picture enlarged to end where the ring ends. The rings and
// the fade follow Ambient light for YouTube, Copyright (c) 2017 Wessel Kroos, MIT licence.
@fragment
fn fs_glow_spread(input: GlowVarying) -> @location(0) vec4<f32> {
    var bars = vec2<f32>(0.0);
    if (glow.has_bars > 0.0) {
        bars = covered_bars();
    }
    let shown = 1.0 - 2.0 * bars;
    let half_picture = glow.picture * shown;
    let place = (input.texture_position * 2.0 - 1.0) * glow.area;
    let beyond = abs(place) - half_picture;
    let strength = glow_strength(beyond.x, half_picture.x) * glow_strength(beyond.y, half_picture.y);
    if (strength <= 0.0) {
        return vec4<f32>(0.0);
    }

    let ring = max(ceil(max(beyond.x, beyond.y) / glow.edge), 0.0);
    let ring_size = half_picture + ring * glow.edge;
    let texel = 2.0 * glow.area * glow.blur_step;
    var color = vec3<f32>(0.0);
    for (var y = 0u; y < GLOW_TAPS; y += 1u) {
        for (var x = 0u; x < GLOW_TAPS; x += 1u) {
            let offset = ((vec2<f32>(f32(x), f32(y)) + 0.5) / f32(GLOW_TAPS) - 0.5) * texel;
            let at = 0.5 + 0.5 * shown * clamp((place + offset) / ring_size, vec2<f32>(-1.0), vec2<f32>(1.0));
            let ycbcr = vec4<f32>(luma_at(at), textureSampleLevel(t_chroma, s_video, at, 0.0).rg, 1.0);
            let signal = vec3<f32>(dot(ycbcr, glow.red), dot(ycbcr, glow.green), dot(ycbcr, glow.blue));
            if (video.options.z > 0.0) {
                color += hdr_color(signal);
            } else {
                color += saturate(signal);
            }
        }
    }
    color /= f32(GLOW_TAPS * GLOW_TAPS);
    return vec4<f32>(color * strength, strength);
}

@fragment
fn fs_glow_blur(input: GlowVarying) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(t_luma, s_video, input.texture_position, 0.0);
    var total = 1.0;
    let sigma = glow.blur_sigma;
    let falloff = select(0.0, -0.5 / max(sigma * sigma, 0.000001), sigma > 0.0);
    // One filtered sample between two texels stands for both.
    for (var i = 1.0; i <= 3.0 * sigma; i += 2.0) {
        let near = exp(i * i * falloff);
        let far = exp((i + 1.0) * (i + 1.0) * falloff);
        let weight = near + far;
        let offset = (i + far / weight) * glow.blur_step;
        sum += weight * textureSampleLevel(t_luma, s_video, input.texture_position + offset, 0.0);
        sum += weight * textureSampleLevel(t_luma, s_video, input.texture_position - offset, 0.0);
        total += 2.0 * weight;
    }
    return sum / total;
}

@vertex
fn vs_glow(@builtin(vertex_index) vertex_id: u32) -> GlowVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let clipped = clip_to_mask(unit_vertex, glow.bounds, glow.mask);
    var out = GlowVarying();
    out.position = to_device_position_impl(clipped.position);
    out.texture_position = clipped.unit_vertex;
    return out;
}

// Bilinear filtering alone shows the grid of a texture that is enlarged this much.
fn glow_sample(texture_position: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t_luma));
    let position = texture_position * size - 0.5;
    let f = fract(position);
    let origin = position - f;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let low = w0 + w1;
    let high = 1.0 - low;
    let a = (origin - 0.5 + w1 / low) / size;
    let b = (origin + 1.5 + w3 / high) / size;
    let above = low.x * textureSampleLevel(t_luma, s_video, a, 0.0)
        + high.x * textureSampleLevel(t_luma, s_video, vec2<f32>(b.x, a.y), 0.0);
    let below = low.x * textureSampleLevel(t_luma, s_video, vec2<f32>(a.x, b.y), 0.0)
        + high.x * textureSampleLevel(t_luma, s_video, b, 0.0);
    return low.y * above + high.y * below;
}

@fragment
fn fs_glow(input: GlowVarying) -> @location(0) vec4<f32> {
    let light = glow_sample(input.texture_position);
    if (light.a < 0.001) {
        return vec4<f32>(0.0);
    }
    var color = light.rgb / light.a;
    color = saturate((color - 0.5) * glow.contrast + 0.5);
    color = saturate(color * glow.brightness);
    color = saturate(mix(vec3<f32>(dot(color, GRAYSCALE_FACTORS)), color, glow.saturation));
    // 8 bits per channel show steps in a gradient this wide. Noise below one step hides them.
    let noise = fract(52.9829189 * fract(dot(floor(input.position.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    return vec4<f32>(color * light.a + noise * saturate(light.a * 32.0) / 255.0, light.a) * glow.opacity;
}
