// --- videos all around the person --- //

struct SphereParams {
    // The directions of the view. The last one of the first two is how far the edges are from the middle at a distance
    // of 1.
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    // Left, top, width and height of the part of the picture for the eye.
    eye: vec4<f32>,
    // The same for the part of the globe that the picture covers. Without a size, all of it is black.
    covers: vec4<f32>,
    // The numbers that stand for black, in luma and chroma.
    black: vec2<f32>,
    pad: vec2<f32>,
}

@group(2) @binding(0) var<uniform> sphere: SphereParams;

struct SphereCopy {
    @location(0) luma: vec4<f32>,
    @location(1) chroma: vec4<f32>,
}

const SPHERE_PI: f32 = 3.1415927;

// The colors next to the eye's part belong to the other eye, or to another side of a cube.
fn inside_eye(at: vec2<f32>, texel: vec2<f32>) -> vec2<f32> {
    return clamp(at, sphere.eye.xy + 0.5 * texel, sphere.eye.xy + sphere.eye.zw - 0.5 * texel);
}

// `unit` is a place on screen from 0 to 1. Returns where that is in the picture, and whether it's there at all.
fn globe_position(unit: vec2<f32>) -> vec3<f32> {
    let place = (unit * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0)) * vec2<f32>(sphere.right.w, sphere.up.w);
    let way = sphere.forward.xyz + place.x * sphere.right.xyz + place.y * sphere.up.xyz;
    let on_globe = vec2<f32>(
        0.5 + atan2(way.x, -way.z) / (2.0 * SPHERE_PI),
        0.5 - atan2(way.y, length(way.xz)) / SPHERE_PI,
    );
    let at = (on_globe - sphere.covers.xy) / max(sphere.covers.zw, vec2<f32>(0.0001));
    let is_there = all(sphere.covers.zw > vec2<f32>(0.0)) && all(at >= vec2<f32>(0.0)) && all(at <= vec2<f32>(1.0));
    return vec3<f32>(sphere.eye.xy + at * sphere.eye.zw, select(0.0, 1.0, is_there));
}

// `change` is how far `at` moves from one pixel of the screen to the next.
fn sphere_color(position: vec2<f32>, at: vec2<f32>, change: vec2<f32>, is_there: bool) -> vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(t_luma));
    let place = inside_eye(at, texel);
    var color = vec3<f32>(0.0);
    if (is_there) {
        var luma: f32;
        if (video.options.y > 0.0) {
            // The globe ends behind the person, where the step from one side of the picture to the other isn't one.
            let step = clamp(min(change, abs(sphere.eye.zw - change)), texel, 8.0 * texel);
            luma = sharp_luma(place, step);
        } else {
            luma = luma_at(place);
        }
        let chroma = textureSampleLevel(t_chroma, s_video, place + vec2<f32>(video.options.x, 0.0), 0.0).rg;
        let ycbcr = vec4<f32>(luma, chroma, 1.0);
        let signal = vec3<f32>(dot(ycbcr, video.red), dot(ycbcr, video.green), dot(ycbcr, video.blue));
        if (video.options.z > 0.0) {
            color = hdr_color(signal);
        } else {
            color = saturate(signal);
        }
    }
    let radii = Corners(video.corner_radii.x, video.corner_radii.y, video.corner_radii.z, video.corner_radii.w);
    return blend_color(vec4<f32>(color, 1.0), saturate(0.5 - quad_sdf(position, video.bounds, radii)));
}

fn sphere_copy(raw: vec2<f32>, is_there: bool) -> SphereCopy {
    let at = inside_eye(raw, 1.0 / vec2<f32>(textureDimensions(t_luma)));
    let chroma = select(sphere.black.yy, textureSampleLevel(t_chroma, s_video, at, 0.0).rg, is_there);
    return SphereCopy(
        vec4<f32>(select(sphere.black.x, luma_at(at), is_there), 0.0, 0.0, 1.0),
        vec4<f32>(chroma, 0.0, 1.0),
    );
}

@fragment
fn fs_globe(input: VideoVarying) -> @location(0) vec4<f32> {
    let at = globe_position(input.texture_position);
    let change = max(abs(dpdx(at.xy)), abs(dpdy(at.xy)));
    return sphere_color(input.position.xy, at.xy, change, at.z > 0.0);
}

@fragment
fn fs_globe_copy(input: VideoVarying) -> SphereCopy {
    let at = globe_position(input.texture_position);
    return sphere_copy(at.xy, at.z > 0.0);
}

// What is behind the person has a depth below 0, which leaves it out.
@vertex
fn vs_mesh(@location(0) corner: vec3<f32>, @location(1) at: vec2<f32>) -> VideoVarying {
    let depth = dot(corner, sphere.forward.xyz);
    let place = vec2<f32>(dot(corner, sphere.right.xyz) / sphere.right.w, -dot(corner, sphere.up.xyz) / sphere.up.w);
    // In pixels, times the depth.
    let pixel = video.bounds.origin * depth + 0.5 * (place + depth) * video.bounds.size;
    var out = VideoVarying();
    out.position = vec4<f32>(
        pixel / globals.viewport_size * vec2<f32>(2.0, -2.0) + vec2<f32>(-depth, depth),
        0.0,
        depth,
    );
    out.texture_position = sphere.eye.xy + at * sphere.eye.zw;
    return out;
}

@fragment
fn fs_mesh(input: VideoVarying) -> @location(0) vec4<f32> {
    let change = max(abs(dpdx(input.texture_position)), abs(dpdy(input.texture_position)));
    // The triangles go on beyond the video's place.
    let start = max(video.bounds.origin, video.content_mask.origin);
    let end = min(
        video.bounds.origin + video.bounds.size,
        video.content_mask.origin + video.content_mask.size,
    );
    if (any(input.position.xy < start) || any(input.position.xy >= end)) {
        discard;
    }
    return sphere_color(input.position.xy, input.texture_position, change, true);
}

@fragment
fn fs_mesh_copy(input: VideoVarying) -> SphereCopy {
    return sphere_copy(input.texture_position, true);
}
