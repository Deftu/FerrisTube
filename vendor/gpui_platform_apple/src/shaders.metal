// Changed for FerrisTube. See PATCHES.md.
#include <metal_stdlib>
#include <simd/simd.h>

using namespace metal;

constant uint SIMPLE_PRIMITIVE_FLAG = 1u << 31;

float4 hsla_to_rgba(Hsla hsla);
float3 srgb_to_linear(float3 color);
float3 linear_to_srgb(float3 color);
float4 srgb_to_oklab(float4 color);
float4 oklab_to_srgb(float4 color);
float4 to_device_position_impl(float2 position,
                               constant Size_DevicePixels *viewport_size);
float4 to_device_position(float2 unit_vertex, Bounds_ScaledPixels bounds,
                          constant Size_DevicePixels *viewport_size);
float4 to_device_position_transformed(float2 unit_vertex, Bounds_ScaledPixels bounds,
                          TransformationMatrix transformation,
                          constant Size_DevicePixels *input_viewport_size);

float2 to_tile_position(float2 unit_vertex, AtlasTile tile,
                        constant Size_DevicePixels *atlas_size);
float4 distance_from_clip_rect_transformed(float2 unit_vertex, Bounds_ScaledPixels bounds,
                               Bounds_ScaledPixels clip_bounds, TransformationMatrix transformation);

struct ClippedVertex {
  float2 position;
  // The corner as a fraction of the original bounds.
  float2 unit_vertex;
};

ClippedVertex clip_to_mask(float2 unit_vertex, Bounds_ScaledPixels bounds,
                           Bounds_ScaledPixels mask);
float corner_dash_velocity(float dv1, float dv2);
float dash_alpha(float t, float period, float length, float dash_velocity,
                 float antialias_threshold);
float quarter_ellipse_sdf(float2 point, float2 radii);
float pick_corner_radius(float2 center_to_point, Corners_ScaledPixels corner_radii);
float quad_sdf(float2 point, Bounds_ScaledPixels bounds,
               Corners_ScaledPixels corner_radii);
float quad_sdf_impl(float2 center_to_point, float corner_radius);
float4 over(float4 below, float4 above);
float radians(float degrees);

struct PreparedBackground {
  float4 color0 [[flat]];
  float4 color1 [[flat]];
  uint tag [[flat]];
};

PreparedBackground prepare_background(Background background);
float dither_offset(float2 position);
float4 background_color(PreparedBackground prepared, Background background,
                        Bounds_ScaledPixels bounds, float2 position);
bool has_rounded_corners(Corners_ScaledPixels corner_radii);
bool has_border(Edges_ScaledPixels border_widths);
bool is_shaped(Quad quad);

struct QuadFragmentInput {
  uint quad_id [[flat]];
  float4 position [[position]];
  float4 border_color [[flat]];
  PreparedBackground background;
};

constant float4 CULLED_POSITION = float4(0., 0., 0., 1.);

float quad_depth(uint quad_id, float depth_scale) {
  return saturate(float(quad_id + 1u) * depth_scale);
}

// Opaque rectangles are drawn by the opaque pass instead of the quad pass.
bool is_opaque_rectangle(Quad quad) {
  return quad.background.tag == 0u && quad.background.solid.a >= 1.0 &&
         !has_rounded_corners(quad.corner_radii) &&
         !has_border(quad.border_widths);
}

vertex QuadFragmentInput quad_vertex(
    uint vertex_id [[vertex_id]], uint quad_id [[instance_id]],
    constant Quad *quads [[buffer(QuadInputIndex_Quads)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]],
    constant float *depth_scale [[buffer(GlobalInputIndex_DepthScale)]]) {
  Quad quad = quads[quad_id];
  if (is_opaque_rectangle(quad)) {
    QuadFragmentInput culled = {};
    culled.position = CULLED_POSITION;
    return culled;
  }

  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  ClippedVertex clipped =
      clip_to_mask(unit_vertex, quad.bounds, quad.content_mask.bounds);
  float4 device_position =
      to_device_position_impl(clipped.position, viewport_size);
  device_position.z = quad_depth(quad_id, *depth_scale);
  float4 border_color = hsla_to_rgba(quad.border_color);
  bool simple = !is_shaped(quad) && quad.background.tag == 0u;
  PreparedBackground background = prepare_background(quad.background);

  return QuadFragmentInput{
      quad_id | (simple ? SIMPLE_PRIMITIVE_FLAG : 0u),
      device_position,
      border_color,
      background};
}

fragment float4 quad_fragment(QuadFragmentInput input [[stage_in]],
                              constant Quad *quads
                              [[buffer(QuadInputIndex_Quads)]]) {
  if ((input.quad_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
    return input.background.color0;
  }

  Quad quad = quads[input.quad_id];
  float4 background = background_color(input.background, quad.background,
                                       quad.bounds, input.position.xy);
  bool unrounded = !has_rounded_corners(quad.corner_radii);

  float2 size = float2(quad.bounds.size.width, quad.bounds.size.height);
  float2 half_size = size / 2.0;
  float2 point = input.position.xy - float2(quad.bounds.origin.x, quad.bounds.origin.y);
  float2 center_to_point = point - half_size;

  // Signed distance field threshold for inclusion of pixels. 0.5 is the
  // minimum distance between the center of the pixel and the edge.
  const float antialias_threshold = 0.5;

  // Radius of the nearest corner
  float corner_radius = pick_corner_radius(center_to_point, quad.corner_radii);

  // Width of the nearest borders
  float2 border = float2(
    center_to_point.x < 0.0 ? quad.border_widths.left : quad.border_widths.right,
    center_to_point.y < 0.0 ? quad.border_widths.top : quad.border_widths.bottom
  );

  // 0-width borders are reduced so that `inner_sdf >= antialias_threshold`.
  // The purpose of this is to not draw antialiasing pixels in this case.
  float2 reduced_border = float2(
    border.x == 0.0 ? -antialias_threshold : border.x,
    border.y == 0.0 ? -antialias_threshold : border.y);

  // Vector from the corner of the quad bounds to the point, after mirroring
  // the point into the bottom right quadrant. Both components are <= 0.
  float2 corner_to_point = fabs(center_to_point) - half_size;

  // Vector from the point to the center of the rounded corner's circle, also
  // mirrored into bottom right quadrant.
  float2 corner_center_to_point = corner_to_point + corner_radius;

  // Whether the nearest point on the border is rounded
  bool is_near_rounded_corner =
    corner_center_to_point.x >= 0.0 &&
    corner_center_to_point.y >= 0.0;

  // Vector from straight border inner corner to point.
  //
  // 0-width borders are turned into width -1 so that inner_sdf is > 1.0 near
  // the border. Without this, antialiasing pixels would be drawn.
  float2 straight_border_inner_corner_to_point = corner_to_point + reduced_border;

  // Whether the point is beyond the inner edge of the straight border
  bool is_beyond_inner_straight_border =
    straight_border_inner_corner_to_point.x > 0.0 ||
    straight_border_inner_corner_to_point.y > 0.0;


  // Whether the point is far enough inside the quad, such that the pixels are
  // not affected by the straight border.
  bool is_within_inner_straight_border =
    straight_border_inner_corner_to_point.x < -antialias_threshold &&
    straight_border_inner_corner_to_point.y < -antialias_threshold;

  // Fast path for points that must be part of the background
  if (is_within_inner_straight_border && !is_near_rounded_corner) {
    return background;
  }

  // Signed distance of the point to the outside edge of the quad's border
  float outer_sdf = quad_sdf_impl(corner_center_to_point, corner_radius);

  // Approximate signed distance of the point to the inside edge of the quad's
  // border. It is negative outside this edge (within the border), and
  // positive inside.
  //
  // This is not always an accurate signed distance:
  // * The rounded portions with varying border width use an approximation of
  //   nearest-point-on-ellipse.
  // * When it is quickly known to be outside the edge, -1.0 is used.
  float inner_sdf = 0.0;
  if (corner_center_to_point.x <= 0.0 || corner_center_to_point.y <= 0.0) {
    // Fast paths for straight borders
    inner_sdf = -max(straight_border_inner_corner_to_point.x,
                     straight_border_inner_corner_to_point.y);
  } else if (is_beyond_inner_straight_border) {
    // Fast path for points that must be outside the inner edge
    inner_sdf = -1.0;
  } else if (reduced_border.x == reduced_border.y) {
    // Fast path for circular inner edge.
    inner_sdf = -(outer_sdf + reduced_border.x);
  } else {
    float2 ellipse_radii = max(float2(0.0), float2(corner_radius) - reduced_border);
    inner_sdf = quarter_ellipse_sdf(corner_center_to_point, ellipse_radii);
  }

  // Negative when inside the border
  float border_sdf = max(inner_sdf, outer_sdf);

  float4 color = background;
  if (border_sdf < antialias_threshold) {
    float4 border_color = input.border_color;

    // Dashed border logic when border_style == 1
    if (quad.border_style == 1) {
      // Position along the perimeter in "dash space", where each dash
      // period has length 1
      float t = 0.0;

      // Total number of dash periods, so that the dash spacing can be
      // adjusted to evenly divide it
      float max_t = 0.0;

      // Border width is proportional to dash size. This is the behavior
      // used by browsers, but also avoids dashes from different segments
      // overlapping when dash size is smaller than the border width.
      //
      // Dash pattern: (2 * border width) dash, (1 * border width) gap
      const float dash_length_per_width = 2.0;
      const float dash_gap_per_width = 1.0;
      const float dash_period_per_width = dash_length_per_width + dash_gap_per_width;

      // Since the dash size is determined by border width, the density of
      // dashes varies. Multiplying a pixel distance by this returns a
      // position in dash space - it has units (dash period / pixels). So
      // a dash velocity of (1 / 10) is 1 dash every 10 pixels.
      float dash_velocity = 0.0;

      // Dividing this by the border width gives the dash velocity
      const float dv_numerator = 1.0 / dash_period_per_width;

      if (unrounded) {
        // When corners aren't rounded, the dashes are separately laid
        // out on each straight line, rather than around the whole
        // perimeter. This way each line starts and ends with a dash.
        bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;

        // Choosing the right border width for dashed borders.
        // TODO: A better solution exists taking a look at the whole file.
        // this does not fix single dashed borders at the corners
        float2 dashed_border = float2(
        fmax(quad.border_widths.bottom, quad.border_widths.top),
        fmax(quad.border_widths.right, quad.border_widths.left));

        float border_width = is_horizontal ? dashed_border.x : dashed_border.y;
        dash_velocity = dv_numerator / border_width;
        t = is_horizontal ? point.x : point.y;
        t *= dash_velocity;
        max_t = is_horizontal ? size.x : size.y;
        max_t *= dash_velocity;
      } else {
        // When corners are rounded, the dashes are laid out clockwise
        // around the whole perimeter.

        float r_tr = quad.corner_radii.top_right;
        float r_br = quad.corner_radii.bottom_right;
        float r_bl = quad.corner_radii.bottom_left;
        float r_tl = quad.corner_radii.top_left;

        float w_t = quad.border_widths.top;
        float w_r = quad.border_widths.right;
        float w_b = quad.border_widths.bottom;
        float w_l = quad.border_widths.left;

        // Straight side dash velocities
        float dv_t = w_t <= 0.0 ? 0.0 : dv_numerator / w_t;
        float dv_r = w_r <= 0.0 ? 0.0 : dv_numerator / w_r;
        float dv_b = w_b <= 0.0 ? 0.0 : dv_numerator / w_b;
        float dv_l = w_l <= 0.0 ? 0.0 : dv_numerator / w_l;

        // Straight side lengths in dash space
        float s_t = (size.x - r_tl - r_tr) * dv_t;
        float s_r = (size.y - r_tr - r_br) * dv_r;
        float s_b = (size.x - r_br - r_bl) * dv_b;
        float s_l = (size.y - r_bl - r_tl) * dv_l;

        float corner_dash_velocity_tr = corner_dash_velocity(dv_t, dv_r);
        float corner_dash_velocity_br = corner_dash_velocity(dv_b, dv_r);
        float corner_dash_velocity_bl = corner_dash_velocity(dv_b, dv_l);
        float corner_dash_velocity_tl = corner_dash_velocity(dv_t, dv_l);

        // Corner lengths in dash space
        float c_tr = r_tr * (M_PI_F / 2.0) * corner_dash_velocity_tr;
        float c_br = r_br * (M_PI_F / 2.0) * corner_dash_velocity_br;
        float c_bl = r_bl * (M_PI_F / 2.0) * corner_dash_velocity_bl;
        float c_tl = r_tl * (M_PI_F / 2.0) * corner_dash_velocity_tl;

        // Cumulative dash space upto each segment
        float upto_tr = s_t;
        float upto_r = upto_tr + c_tr;
        float upto_br = upto_r + s_r;
        float upto_b = upto_br + c_br;
        float upto_bl = upto_b + s_b;
        float upto_l = upto_bl + c_bl;
        float upto_tl = upto_l + s_l;
        max_t = upto_tl + c_tl;

        if (is_near_rounded_corner) {
          float radians = atan2(corner_center_to_point.y, corner_center_to_point.x);
          float corner_t = radians * corner_radius;

          if (center_to_point.x >= 0.0) {
            if (center_to_point.y < 0.0) {
              dash_velocity = corner_dash_velocity_tr;
              // Subtracted because radians is pi/2 to 0 when
              // going clockwise around the top right corner,
              // since the y axis has been flipped
              t = upto_r - corner_t * dash_velocity;
            } else {
              dash_velocity = corner_dash_velocity_br;
              // Added because radians is 0 to pi/2 when going
              // clockwise around the bottom-right corner
              t = upto_br + corner_t * dash_velocity;
            }
          } else {
            if (center_to_point.y >= 0.0) {
              dash_velocity = corner_dash_velocity_bl;
              // Subtracted because radians is pi/1 to 0 when
              // going clockwise around the bottom-left corner,
              // since the x axis has been flipped
              t = upto_l - corner_t * dash_velocity;
            } else {
              dash_velocity = corner_dash_velocity_tl;
              // Added because radians is 0 to pi/2 when going
              // clockwise around the top-left corner, since both
              // axis were flipped
              t = upto_tl + corner_t * dash_velocity;
            }
          }
        } else {
          // Straight borders
          bool is_horizontal = corner_center_to_point.x < corner_center_to_point.y;
          if (is_horizontal) {
            if (center_to_point.y < 0.0) {
              dash_velocity = dv_t;
              t = (point.x - r_tl) * dash_velocity;
            } else {
              dash_velocity = dv_b;
              t = upto_bl - (point.x - r_bl) * dash_velocity;
            }
          } else {
            if (center_to_point.x < 0.0) {
              dash_velocity = dv_l;
              t = upto_tl - (point.y - r_tl) * dash_velocity;
            } else {
              dash_velocity = dv_r;
              t = upto_r + (point.y - r_tr) * dash_velocity;
            }
          }
        }
      }

      float dash_length = dash_length_per_width / dash_period_per_width;
      float desired_dash_gap = dash_gap_per_width / dash_period_per_width;

      // Straight borders should start and end with a dash, so max_t is
      // reduced to cause this.
      max_t -= unrounded ? dash_length : 0.0;
      if (max_t >= 1.0) {
        // Adjust dash gap to evenly divide max_t
        float dash_count = floor(max_t);
        float dash_period = max_t / dash_count;
        border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity,
                                     antialias_threshold);
      } else if (unrounded) {
        // When there isn't enough space for the full gap between the
        // two start / end dashes of a straight border, reduce gap to
        // make them fit.
        float dash_gap = max_t - dash_length;
        if (dash_gap > 0.0) {
          float dash_period = dash_length + dash_gap;
          border_color.a *= dash_alpha(t, dash_period, dash_length, dash_velocity,
                                       antialias_threshold);
        }
      }
    }

    border_color.a *= saturate(antialias_threshold - inner_sdf);
    color = over(background, border_color);
  }

  return color * float4(1.0, 1.0, 1.0, saturate(antialias_threshold - outer_sdf));
}

// Returns the dash velocity of a corner given the dash velocity of the two
// sides, by returning the slower velocity (larger dashes).
//
// Since 0 is used for dash velocity when the border width is 0 (instead of
// +inf), this returns the other dash velocity in that case.
//
// An alternative to this might be to appropriately interpolate the dash
// velocity around the corner, but that seems overcomplicated.
float corner_dash_velocity(float dv1, float dv2) {
  if (dv1 == 0.0) {
    return dv2;
  } else if (dv2 == 0.0) {
    return dv1;
  } else {
    return min(dv1, dv2);
  }
}

// Returns alpha used to render antialiased dashes.
// `t` is within the dash when `fmod(t, period) < length`.
float dash_alpha(
    float t, float period, float length, float dash_velocity,
    float antialias_threshold) {
  float half_period = period / 2.0;
  float half_length = length / 2.0;
  // Value in [-half_period, half_period]
  // The dash is in [-half_length, half_length]
  float centered = fmod(t + half_period - half_length, period) - half_period;
  // Signed distance for the dash, negative values are inside the dash
  float signed_distance = abs(centered) - half_length;
  // Antialiased alpha based on the signed distance
  return saturate(antialias_threshold - signed_distance / dash_velocity);
}

// This approximates distance to the nearest point to a quarter ellipse in a way
// that is sufficient for anti-aliasing when the ellipse is not very eccentric.
// The components of `point` are expected to be positive.
//
// Negative on the outside and positive on the inside.
float quarter_ellipse_sdf(float2 point, float2 radii) {
  // Scale the space to treat the ellipse like a unit circle
  float2 circle_vec = point / radii;
  float unit_circle_sdf = length(circle_vec) - 1.0;
  // Approximate up-scaling of the length by using the average of the radii.
  //
  // TODO: A better solution would be to use the gradient of the implicit
  // function for an ellipse to approximate a scaling factor.
  return unit_circle_sdf * (radii.x + radii.y) * -0.5;
}

struct OpaqueQuadFragmentInput {
  float4 position [[position]];
  float4 color [[flat]];
};

vertex OpaqueQuadFragmentInput opaque_quad_vertex(
    uint vertex_id [[vertex_id]], uint instance_id [[instance_id]],
    constant Quad *quads [[buffer(QuadInputIndex_Quads)]],
    constant uint *quad_count [[buffer(QuadInputIndex_QuadCount)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]],
    constant float *depth_scale [[buffer(GlobalInputIndex_DepthScale)]]) {
  uint quad_id = *quad_count - 1u - instance_id;
  Quad quad = quads[quad_id];
  if (!is_opaque_rectangle(quad)) {
    return OpaqueQuadFragmentInput{CULLED_POSITION, float4(0.)};
  }

  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  ClippedVertex clipped =
      clip_to_mask(unit_vertex, quad.bounds, quad.content_mask.bounds);
  float4 device_position =
      to_device_position_impl(clipped.position, viewport_size);
  device_position.z = quad_depth(quad_id, *depth_scale);
  return OpaqueQuadFragmentInput{device_position,
                                 hsla_to_rgba(quad.background.solid)};
}

fragment float4 opaque_quad_fragment(OpaqueQuadFragmentInput input
                                     [[stage_in]]) {
  return input.color;
}

struct PreparedBlurredRoundedRect {
  float4 shape;
  float4 r1;
  float4 exponent;
  float4 scale;
};

struct ShadowFragmentInput {
  float4 position [[position]];
  float4 color [[flat]];
  uint shadow_id [[flat]];
  float4 blur_shape [[flat]];
  float4 blur_r1 [[flat]];
  float4 blur_exponent [[flat]];
  float4 blur_scale [[flat]];
};

float erf7(float x) {
  x = clamp(x, -10., 10.) * (2. / sqrt(M_PI_F));
  float xx = x * x;
  x = x + (0.24295 + (0.03395 + 0.0104 * xx) * xx) * (x * xx);
  return x / sqrt(1. + x * x);
}

// Raph Levien's blurred rounded rectangle approximation, whose blur s is sigma * sqrt(2):
// https://raphlinus.github.io/graphics/2020/04/21/blurred-rounded-rects.html
PreparedBlurredRoundedRect prepare_blurred_rounded_rect(float2 size, Corners_ScaledPixels corner_radii, float sigma) {
  float s = max(sigma * sqrt(2.), 1e-6);
  float s_inv = 1. / s;
  float min_edge = min(size.x, size.y);
  float r_max = 0.5 * min_edge;
  float4 radii = float4(corner_radii.top_left, corner_radii.top_right,
                        corner_radii.bottom_right, corner_radii.bottom_left);
  float4 r0 = min(sqrt(radii * radii + 1.15 * 1.15 * s * s), r_max);
  float4 r1 = min(sqrt(radii * radii + 4. * s * s), r_max);

  float2 half_extent = 0.5 * s_inv * size;
  float delta = 1.25 * s * (exp(-half_extent.x * half_extent.x) - exp(-half_extent.y * half_extent.y));
  float2 adjusted_size = float2(size.x + min(delta, 0.), size.y - max(delta, 0.));
  float4 peak = s_inv * 0.5 * (max(adjusted_size.x, adjusted_size.y) - 0.5 * radii);

  PreparedBlurredRoundedRect output;
  output.shape = float4(0.5 * adjusted_size, s_inv, min_edge);
  output.r1 = r1;
  output.exponent = 2. * r1 / r0;
  output.scale = 0.5 * float4(erf7(peak.x), erf7(peak.y), erf7(peak.z), erf7(peak.w));
  return output;
}

float pick_corner(float2 center_to_point, float4 values) {
  Corners_ScaledPixels corners = {values.x, values.y, values.z, values.w};
  return pick_corner_radius(center_to_point, corners);
}

float blurred_rounded_rect(float2 center_to_point, PreparedBlurredRoundedRect prepared) {
  float r1 = pick_corner(center_to_point, prepared.r1);
  float exponent = pick_corner(center_to_point, prepared.exponent);
  float scale = pick_corner(center_to_point, prepared.scale);
  float s_inv = prepared.shape.z;
  float min_edge = prepared.shape.w;

  float2 p0 = abs(center_to_point) - (prepared.shape.xy - r1);
  float2 p1 = max(p0, 0.);
  float d_pos;
  if (p1.x > 0. && p1.y > 0.) {
    d_pos = pow(pow(p1.x, exponent) + pow(p1.y, exponent), 1. / exponent);
  } else {
    d_pos = p1.x + p1.y;
  }

  float d_neg = min(max(p0.x, p0.y), 0.);
  float d = d_pos + d_neg - r1;
  return scale * (erf7(s_inv * (min_edge + d)) - erf7(s_inv * d));
}

vertex ShadowFragmentInput shadow_vertex(
    uint vertex_id [[vertex_id]], uint shadow_id [[instance_id]],
    constant Shadow *shadows [[buffer(ShadowInputIndex_Shadows)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  Shadow shadow = shadows[shadow_id];

  ClippedVertex clipped =
      clip_to_mask(unit_vertex, shadow.bounds, shadow.content_mask.bounds);
  float4 device_position =
      to_device_position_impl(clipped.position, viewport_size);
  float4 color = hsla_to_rgba(shadow.color);
  PreparedBlurredRoundedRect blur = prepare_blurred_rounded_rect(
      float2(shadow.shape_bounds.size.width, shadow.shape_bounds.size.height),
      shadow.shape_corner_radii, shadow.blur_radius);

  return ShadowFragmentInput{
      device_position,
      color,
      shadow_id,
      blur.shape,
      blur.r1,
      blur.exponent,
      blur.scale};
}

fragment float4 shadow_fragment(ShadowFragmentInput input [[stage_in]],
                                constant Shadow *shadows
                                [[buffer(ShadowInputIndex_Shadows)]]) {
  Shadow shadow = shadows[input.shadow_id];

  float alpha;
  if (shadow.blur_radius == 0.) {
    float distance = quad_sdf(input.position.xy, shadow.shape_bounds,
                              shadow.shape_corner_radii);
    alpha = saturate(0.5 - distance);
  } else {
    float2 origin = float2(shadow.shape_bounds.origin.x, shadow.shape_bounds.origin.y);
    float2 size = float2(shadow.shape_bounds.size.width, shadow.shape_bounds.size.height);
    float2 center = origin + size / 2.;
    PreparedBlurredRoundedRect blur = {input.blur_shape, input.blur_r1,
                                       input.blur_exponent, input.blur_scale};
    alpha = blurred_rounded_rect(input.position.xy - center, blur);
  }

  if (shadow.inset != 0u) {
    // The inset shadow is the complement of the (blurred) hole rect, clipped to the element.
    // `saturate(0.5 - d)` gives a 1-pixel antialiased edge: d <= -0.5 -> 1, d >= 0.5 -> 0.
    alpha = 1. - alpha;
    float element_distance =
        quad_sdf(input.position.xy, shadow.bounds, shadow.corner_radii);
    alpha *= saturate(0.5 - element_distance);
  }

  return input.color * float4(1., 1., 1., alpha);
}

struct UnderlineFragmentInput {
  float4 position [[position]];
  float4 color [[flat]];
  uint underline_id [[flat]];
};

vertex UnderlineFragmentInput underline_vertex(
    uint vertex_id [[vertex_id]], uint underline_id [[instance_id]],
    constant Underline *underlines [[buffer(UnderlineInputIndex_Underlines)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  Underline underline = underlines[underline_id];
  ClippedVertex clipped = clip_to_mask(unit_vertex, underline.bounds,
                                       underline.content_mask.bounds);
  float4 device_position =
      to_device_position_impl(clipped.position, viewport_size);
  float4 color = hsla_to_rgba(underline.color);
  return UnderlineFragmentInput{
      device_position,
      color,
      underline_id | (underline.wavy == 0u ? SIMPLE_PRIMITIVE_FLAG : 0u)};
}

fragment float4 underline_fragment(UnderlineFragmentInput input [[stage_in]],
                                   constant Underline *underlines
                                   [[buffer(UnderlineInputIndex_Underlines)]]) {
  const float WAVE_FREQUENCY = 2.0;
  const float WAVE_HEIGHT_RATIO = 0.8;

  if ((input.underline_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
    return input.color;
  }

  Underline underline = underlines[input.underline_id];
  float half_thickness = underline.thickness * 0.5;
  float2 origin =
      float2(underline.bounds.origin.x, underline.bounds.origin.y);

  float2 st = ((input.position.xy - origin) / underline.bounds.size.height) -
              float2(0., 0.5);
  float frequency = (M_PI_F * WAVE_FREQUENCY * underline.thickness) / underline.bounds.size.height;
  float amplitude = (underline.thickness * WAVE_HEIGHT_RATIO) / underline.bounds.size.height;

  float sine = sin(st.x * frequency) * amplitude;
  float dSine = cos(st.x * frequency) * amplitude * frequency;
  float distance = (st.y - sine) / sqrt(1. + dSine * dSine);
  float distance_in_pixels = distance * underline.bounds.size.height;
  float distance_from_top_border = distance_in_pixels - half_thickness;
  float distance_from_bottom_border = distance_in_pixels + half_thickness;
  float alpha = saturate(
      0.5 - max(-distance_from_bottom_border, distance_from_top_border));
  return input.color * float4(1., 1., 1., alpha);
}

struct MonochromeSpriteFragmentInput {
  float4 position [[position]];
  float2 tile_position;
  float4 color [[flat]];
  float4 clip_distance;
};

vertex MonochromeSpriteFragmentInput monochrome_sprite_vertex(
    uint vertex_id [[vertex_id]], uint sprite_id [[instance_id]],
    constant MonochromeSprite *sprites [[buffer(SpriteInputIndex_Sprites)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]],
    constant Size_DevicePixels *atlas_size
    [[buffer(SpriteInputIndex_AtlasTextureSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  MonochromeSprite sprite = sprites[sprite_id];
  float4 device_position =
      to_device_position_transformed(unit_vertex, sprite.bounds, sprite.transformation, viewport_size);
  float4 clip_distance = distance_from_clip_rect_transformed(unit_vertex, sprite.bounds,
                                                 sprite.content_mask.bounds, sprite.transformation);
  float2 tile_position = to_tile_position(unit_vertex, sprite.tile, atlas_size);
  float4 color = hsla_to_rgba(sprite.color);
  return MonochromeSpriteFragmentInput{
      device_position,
      tile_position,
      color,
      {clip_distance.x, clip_distance.y, clip_distance.z, clip_distance.w}};
}

fragment float4 monochrome_sprite_fragment(
    MonochromeSpriteFragmentInput input [[stage_in]],
    constant MonochromeSprite *sprites [[buffer(SpriteInputIndex_Sprites)]],
    texture2d<float> atlas_texture [[texture(SpriteInputIndex_AtlasTexture)]]) {
  if (any(input.clip_distance < float4(0.0))) {
    return float4(0.0);
  }

  constexpr sampler atlas_texture_sampler(mag_filter::linear,
                                          min_filter::linear);
  float4 sample =
      atlas_texture.sample(atlas_texture_sampler, input.tile_position);
  float4 color = input.color;
  color.a *= sample.a;
  return color;
}

struct PolychromeSpriteFragmentInput {
  float4 position [[position]];
  float2 tile_position;
  uint sprite_id [[flat]];
  float opacity [[flat]];
};

vertex PolychromeSpriteFragmentInput polychrome_sprite_vertex(
    uint vertex_id [[vertex_id]], uint sprite_id [[instance_id]],
    constant PolychromeSprite *sprites [[buffer(SpriteInputIndex_Sprites)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]],
    constant Size_DevicePixels *atlas_size
    [[buffer(SpriteInputIndex_AtlasTextureSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  PolychromeSprite sprite = sprites[sprite_id];
  ClippedVertex clipped =
      clip_to_mask(unit_vertex, sprite.bounds, sprite.content_mask.bounds);
  float4 device_position =
      to_device_position_impl(clipped.position, viewport_size);
  float2 tile_position =
      to_tile_position(clipped.unit_vertex, sprite.tile, atlas_size);
  bool simple =
      !has_rounded_corners(sprite.corner_radii) && sprite.grayscale == 0u;
  return PolychromeSpriteFragmentInput{
      device_position,
      tile_position,
      sprite_id | (simple ? SIMPLE_PRIMITIVE_FLAG : 0u),
      sprite.opacity};
}

fragment float4 polychrome_sprite_fragment(
    PolychromeSpriteFragmentInput input [[stage_in]],
    constant PolychromeSprite *sprites [[buffer(SpriteInputIndex_Sprites)]],
    texture2d<float> atlas_texture [[texture(SpriteInputIndex_AtlasTexture)]]) {
  constexpr sampler atlas_texture_sampler(mag_filter::linear,
                                          min_filter::linear);
  float4 color =
      atlas_texture.sample(atlas_texture_sampler, input.tile_position);
  if ((input.sprite_id & SIMPLE_PRIMITIVE_FLAG) != 0u) {
    return float4(color.rgb, color.a * input.opacity);
  }

  PolychromeSprite sprite = sprites[input.sprite_id];
  if (sprite.grayscale) {
    float grayscale = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    color.r = grayscale;
    color.g = grayscale;
    color.b = grayscale;
  }
  float distance =
      quad_sdf(input.position.xy, sprite.bounds, sprite.corner_radii);
  color.a *= input.opacity * saturate(0.5 - distance);
  return color;
}

struct PathTileFragmentInput {
  float4 position [[position]];
  uint tile_id [[flat]];
  float4 curve_box [[flat]];
  PreparedBackground background;
};

vertex PathTileFragmentInput path_tile_vertex(
    uint vertex_id [[vertex_id]], uint tile_id [[instance_id]],
    constant PathTile *tiles [[buffer(PathTileInputIndex_Tiles)]],
    constant PathPaint *paints [[buffer(PathTileInputIndex_Paints)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  PathTile tile = tiles[tile_id];
  PathPaint paint = paints[tile.paint];

  float2 mask_top_left = float2(paint.content_mask.bounds.origin.x,
                                paint.content_mask.bounds.origin.y);
  float2 mask_bottom_right =
      mask_top_left + float2(paint.content_mask.bounds.size.width,
                             paint.content_mask.bounds.size.height);
  float2 top_left = clamp(float2(tile.top_left.x, tile.top_left.y),
                          mask_top_left, mask_bottom_right);
  float2 bottom_right = clamp(float2(tile.bottom_right.x, tile.bottom_right.y),
                              top_left, mask_bottom_right);
  float2 position =
      float2((vertex_id & 1u) != 0u ? bottom_right.x : top_left.x,
             (vertex_id & 2u) != 0u ? bottom_right.y : top_left.y);

  return PathTileFragmentInput{
      to_device_position_impl(position, viewport_size),
      tile_id,
      float4(tile.curves_top_left.x, tile.curves_top_left.y,
             tile.curves_bottom_right.x, tile.curves_bottom_right.y),
      prepare_background(paint.color)};
}

// Solves a*t^2 + b*t + c = 0 for the root in [0, 1] on a monotone piece.
float monotone_quadratic_root(float a, float b, float c, float direction) {
  float discriminant = max(b * b - 4.0 * a * c, 0.0);
  float denominator = b + direction * sqrt(discriminant);
  if (denominator == 0.0) {
    return 0.0;
  }
  return saturate(-2.0 * c / denominator);
}

// Coverage estimate adapted from https://github.com/EricLengyel/Slug/blob/be3c13eb7d63f9e8aa5c583e42d92c374cb91d98/SlugPixelShader.hlsl
// Copyright (c) 2017 Eric Lengyel.
// Licensed under the MIT license.

// Accumulates the curve's winding along the pixel's leftward and upward rays.
// Like Slug, a crossing within half a pixel of the center counts fractionally.
void add_curve_winding(PathCurve curve, float2 center, thread float2 &winding,
                       thread float2 &weight) {
  float2 p0 = float2(curve.p0.x, curve.p0.y);
  float2 p1 = float2(curve.p1.x, curve.p1.y);
  float2 a = float2(curve.a.x, curve.a.y);
  float2 b = float2(curve.b.x, curve.b.y);
  float min_x = min(p0.x, p1.x);
  float max_x = max(p0.x, p1.x);

  if (p0.y <= center.y && center.y < p1.y) {
    if (max_x <= center.x - 0.5) {
      winding.x += curve.sign;
    } else {
      float t = monotone_quadratic_root(a.y, b.y, p0.y - center.y, 1.0);
      float x = (a.x * t + b.x) * t + p0.x;
      float distance = center.x - x;
      winding.x += curve.sign * saturate(distance + 0.5);
      weight.x = max(weight.x, saturate(1.0 - 2.0 * abs(distance)));
    }
  }

  if (min_x <= center.x && center.x < max_x) {
    float direction = p1.x > p0.x ? 1.0 : -1.0;
    if (p1.y <= center.y - 0.5) {
      winding.y -= curve.sign * direction;
    } else if (p0.y < center.y + 0.5) {
      float t = monotone_quadratic_root(a.x, b.x, p0.x - center.x, direction);
      float y = (a.y * t + b.y) * t + p0.y;
      float distance = center.y - y;
      winding.y -= curve.sign * direction * saturate(distance + 0.5);
      weight.y = max(weight.y, saturate(1.0 - 2.0 * abs(distance)));
    }
  }
}

// The backdrop gives the unlisted curves' winding along a leftward ray from
// the tile's reference corner. We need it at the current pixel, along both
// leftward and upward rays. Because paths are closed, chains of unlisted
// curves can only begin or end where a listed curve does. So, we can compute
// the winding at the current pixel by correcting the backdrop for each listed
// endpoint between its ray and the pixel.
void correct_for_endpoint(float2 endpoint, float step, float2 reference,
                          float2 center, thread float2 &winding) {
  if (endpoint.x <= reference.x) {
    winding.x -= step * (float(endpoint.y <= center.y) -
                         float(endpoint.y <= reference.y));
  }
  if (endpoint.y <= reference.y && endpoint.x <= center.x) {
    winding.y += step;
  }
}

fragment float4 path_tile_fragment(
    PathTileFragmentInput input [[stage_in]],
    constant PathTile *tiles [[buffer(PathTileInputIndex_Tiles)]],
    constant PathCurve *curves [[buffer(PathTileInputIndex_Curves)]],
    constant PathPaint *paints [[buffer(PathTileInputIndex_Paints)]]) {
  float2 center = floor(input.position.xy) + 0.5;
  if (input.background.tag == 0u &&
      (any(center < input.curve_box.xy) || any(center > input.curve_box.zw))) {
    return input.background.color0;
  }
  PathTile tile = tiles[input.tile_id];
  PathPaint paint = paints[tile.paint];
  float2 reference = float2(tile.reference.x, tile.reference.y);

  float2 winding = float2(float(tile.backdrop));
  float2 weight = float2(0.0);
  for (uint i = 0u; i < tile.curve_count; i++) {
    PathCurve curve = curves[tile.curve_start + i];
    float2 p0 = float2(curve.p0.x, curve.p0.y);
    float2 p1 = float2(curve.p1.x, curve.p1.y);
    if (min(p0.x, p1.x) >= center.x + 0.5) {
      break;
    }
    if (p0.y < center.y + 0.5) {
      add_curve_winding(curve, center, winding, weight);
      correct_for_endpoint(p0, curve.sign, reference, center, winding);
      correct_for_endpoint(p1, -curve.sign, reference, center, winding);
    }
  }

  // Weight the winding computed by each ray by its nearest crossing's distance
  // from the pixel center, using Slug's technique.
  float coverage =
      max(abs(dot(winding, weight)) / max(weight.x + weight.y, 1.0 / 65536.0),
          min(abs(winding.x), abs(winding.y)));
  coverage = paint.even_odd != 0u
                 ? 1.0 - abs(1.0 - fract(coverage * 0.5) * 2.0)
                 : saturate(coverage);

  if (coverage == 0.0) {
    return float4(0.0);
  }

  float4 color = background_color(input.background, paint.color,
                                  paint.bounds, input.position.xy);
  return float4(color.rgb, color.a * coverage);
}

// Of a video in HDR. Has the layout of gpui's `HdrParams`.
struct HdrParams {
  // What 1 stands for in the window and the brightest the video gets, both in
  // nits, whether it's HLG, and its gamma.
  float4 light;
  // Of the curve that fits the video into the window, in PQ: both ends, the
  // knee, which is at 1 without a curve, and the brightest value that the
  // window takes, or 0 if it takes any.
  float4 curve;
  // Gain, offset, saturation, and whether there is a filter.
  float4 filter;
};

// Has the layout of gpui's `VideoParams`.
struct VideoParams {
  Bounds_ScaledPixels bounds;
  Bounds_ScaledPixels content_mask;
  Corners_ScaledPixels corner_radii;
  // Rows of the YCbCr to RGB matrix, with the offset in w.
  float4 red;
  float4 green;
  float4 blue;
  HdrParams hdr;
  // How far chroma samples move onto the left luma column, the sharpness,
  // whether the video is HDR, and whether a glow covers its black bars.
  float4 options;
};

struct VideoVertexOutput {
  float4 position [[position]];
  float2 texture_position;
};

constexpr sampler video_sampler(mag_filter::linear, min_filter::linear);

vertex VideoVertexOutput video_vertex(
    uint vertex_id [[vertex_id]],
    constant VideoParams &video [[buffer(VideoInputIndex_Params)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  ClippedVertex clipped =
      clip_to_mask(unit_vertex, video.bounds, video.content_mask);
  return VideoVertexOutput{
      to_device_position_impl(clipped.position, viewport_size),
      clipped.unit_vertex};
}

constant float PQ_M1 = 0.1593017578125;
constant float PQ_M2 = 78.84375;
constant float PQ_C1 = 0.8359375;
constant float PQ_C2 = 18.8515625;
constant float PQ_C3 = 18.6875;
constant float3 BT2020_LUMA = float3(0.2627, 0.6780, 0.0593);
constant float3 BT709_LUMA = float3(0.2126, 0.7152, 0.0722);

// Sets a pixel off against the four around it. The step is a pixel of the
// picture or of the screen, whichever is larger.
float sharp_luma(texture2d<float> luma_texture, float2 place,
                 float2 screen_step, float sharpness) {
  float2 size = float2(luma_texture.get_width(), luma_texture.get_height());
  float2 step = max(1.0 / size, screen_step);
  float luma = luma_texture.sample(video_sampler, place).r;
  float4 around = float4(
      luma_texture.sample(video_sampler, place - float2(step.x, 0.0)).r,
      luma_texture.sample(video_sampler, place + float2(step.x, 0.0)).r,
      luma_texture.sample(video_sampler, place - float2(0.0, step.y)).r,
      luma_texture.sample(video_sampler, place + float2(0.0, step.y)).r);
  float least = min(luma, min(min(around.x, around.y), min(around.z, around.w)));
  float most = max(luma, max(max(around.x, around.y), max(around.z, around.w)));
  float sharp = luma + sharpness * (luma - dot(around, float4(0.25)));
  // Staying close to the values around it keeps bright and dark halos off hard
  // edges.
  float slack = 0.25 * (most - least);
  return clamp(sharp, least - slack, most + slack);
}

// The exact kind of power, because an error in it grows a lot with the next one.
float3 pq_to_nits(float3 signal) {
  float3 power = precise::pow(saturate(signal), float3(1.0 / PQ_M2));
  float3 light = max(power - PQ_C1, float3(0.0)) / (PQ_C2 - PQ_C3 * power);
  return 10000.0 * precise::pow(light, float3(1.0 / PQ_M1));
}

float nits_to_pq(float nits) {
  float power = precise::pow(saturate(nits / 10000.0), PQ_M1);
  return precise::pow((PQ_C1 + PQ_C2 * power) / (1.0 + PQ_C3 * power), PQ_M2);
}

float3 hlg_to_nits(float3 raw, constant HdrParams &hdr) {
  float3 signal = saturate(raw);
  float3 dark = signal * signal / 3.0;
  float3 bright = (exp((signal - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
  float3 scene = select(bright, dark, signal <= 0.5);
  float luminance = max(dot(scene, BT2020_LUMA), 0.000001);
  return hdr.light.y * pow(luminance, hdr.light.w - 1.0) * scene;
}

// The curve of ITU-R BT.2390 for a video that gets brighter than the window.
// Following the brightest part of a color keeps its hue.
float3 fit_nits(float3 nits, constant HdrParams &hdr) {
  float source_signal = hdr.curve.x;
  float knee = hdr.curve.z;
  float brightest = max(nits.r, max(nits.g, nits.b));
  float signal = min(nits_to_pq(brightest) / source_signal, 1.0);
  if (signal <= knee) {
    return nits;
  }
  float t = (signal - knee) / (1.0 - knee);
  float t2 = t * t;
  float t3 = t2 * t;
  float fitted = (2.0 * t3 - 3.0 * t2 + 1.0) * knee +
                 (t3 - 2.0 * t2 + t) * (1.0 - knee) +
                 (3.0 * t2 - 2.0 * t3) * hdr.curve.y / source_signal;
  return nits * pq_to_nits(float3(fitted * source_signal)).r / brightest;
}

// Goes on above 1 and below 0 in the same way, as the extended sRGB of the
// window does in HDR. Colors that BT.709 lacks are below 0.
float3 linear_to_window(float3 color) {
  float3 size = abs(color);
  float3 curve = 1.055 * pow(size, float3(1.0 / 2.4)) - 0.055;
  return sign(color) * select(curve, size * 12.92, size <= 0.0031308);
}

float3 hdr_color(float3 signal, constant HdrParams &hdr) {
  float3 nits =
      hdr.light.z > 0.0 ? hlg_to_nits(signal, hdr) : pq_to_nits(signal);
  if (hdr.curve.z < 1.0) {
    nits = fit_nits(nits, hdr);
  }
  // From the colors of BT.2020 to those of BT.709.
  float3 light = float3(dot(nits, float3(1.660491, -0.587641, -0.072850)),
                        dot(nits, float3(-0.124550, 1.132900, -0.008349)),
                        dot(nits, float3(-0.018151, -0.100579, 1.118730)));
  float3 color = linear_to_window(light / hdr.light.x);
  if (hdr.filter.w > 0.0) {
    float3 filtered = color * hdr.filter.x + hdr.filter.y;
    filtered =
        mix(float3(dot(filtered, BT709_LUMA)), filtered, hdr.filter.z);
    color = max(filtered, min(color, 0.0));
  }
  return hdr.curve.w > 0.0 ? clamp(color, 0.0, hdr.curve.w) : color;
}

// How much of the picture's width and height each black bar takes.
float2 covered_bars(texture2d<float> bars_texture) {
  float2 bars = float2(bars_texture.read(uint2(1, 0)).r,
                       bars_texture.read(uint2(0, 0)).r);
  // Compression mixes the last rows of a bar with the picture.
  return float2(bars.x > 0.01 ? bars.x + 0.003 : 0.0,
                bars.y > 0.01 ? bars.y + 0.003 : 0.0);
}

fragment float4 video_fragment(
    VideoVertexOutput input [[stage_in]],
    constant VideoParams &video [[buffer(VideoInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(VideoInputIndex_LumaTexture)]],
    texture2d<float> chroma_texture
    [[texture(VideoInputIndex_ChromaTexture)]],
    texture2d<float> bars_texture [[texture(VideoInputIndex_BarsTexture)]]) {
  float2 place = input.texture_position;
  float2 screen_step = float2(abs(dfdx(place.x)), abs(dfdy(place.y)));
  float sharpness = video.options.y;
  float luma = sharpness > 0.0
                   ? sharp_luma(luma_texture, place, screen_step, sharpness)
                   : luma_texture.sample(video_sampler, place).r;
  float2 chroma =
      chroma_texture
          .sample(video_sampler, place + float2(video.options.x, 0.0))
          .rg;
  float4 ycbcr = float4(luma, chroma, 1.0);
  float3 signal = float3(dot(ycbcr, video.red), dot(ycbcr, video.green),
                         dot(ycbcr, video.blue));
  float3 color =
      video.options.z > 0.0 ? hdr_color(signal, video.hdr) : saturate(signal);
  float distance =
      quad_sdf(input.position.xy, video.bounds, video.corner_radii);
  float alpha = saturate(0.5 - distance);
  if (video.options.w > 0.0) {
    float2 bars = covered_bars(bars_texture);
    float2 size = float2(video.bounds.size.width, video.bounds.size.height);
    float2 depth = (min(place, 1.0 - place) - bars) * size;
    alpha *= bars.x > 0.0 ? saturate(depth.x + 0.5) : 1.0;
    alpha *= bars.y > 0.0 ? saturate(depth.y + 0.5) : 1.0;
  }
  return float4(color, alpha);
}

// Videos all around the person. Has the layout of gpui's `SphereParams`.
struct SphereParams {
  // The directions of the view. The last number of the first two is how far the
  // edges are from the middle at a distance of 1.
  float4 right;
  float4 up;
  float4 forward;
  // Left, top, width and height of the part of the picture for the eye.
  float4 eye;
  // The same for the part of the globe that the picture covers. Without a size,
  // all of it is black.
  float4 covers;
  // The numbers that stand for black, in luma and chroma.
  float4 black;
};

struct SphereCorner {
  packed_float3 place;
  packed_float2 texture_position;
};

struct SphereCopy {
  float luma [[color(0)]];
  float2 chroma [[color(1)]];
};

// The colors next to the eye's part belong to the other eye, or to another side
// of a cube.
float2 inside_eye(float2 at, float2 texel, constant SphereParams &sphere) {
  float2 start = sphere.eye.xy;
  return clamp(at, start + 0.5 * texel, start + sphere.eye.zw - 0.5 * texel);
}

// `unit` is a place on screen from 0 to 1. Returns where that is in the picture,
// and whether it's there at all.
float3 globe_position(float2 unit, constant SphereParams &sphere) {
  float across = (unit.x * 2.0 - 1.0) * sphere.right.w;
  float upwards = (1.0 - unit.y * 2.0) * sphere.up.w;
  float3 way = sphere.forward.xyz + across * sphere.right.xyz +
               upwards * sphere.up.xyz;
  float2 on_globe =
      float2(0.5 + atan2(way.x, -way.z) / (2.0 * M_PI_F),
             0.5 - atan2(way.y, length(float2(way.x, way.z))) / M_PI_F);
  float2 covered = sphere.covers.zw;
  float2 at = (on_globe - sphere.covers.xy) / max(covered, float2(0.0001));
  bool is_there = covered.x > 0.0 && covered.y > 0.0 && at.x >= 0.0 &&
                  at.y >= 0.0 && at.x <= 1.0 && at.y <= 1.0;
  return float3(sphere.eye.xy + at * sphere.eye.zw, is_there ? 1.0 : 0.0);
}

float4 sphere_color(float2 pixel, float2 at, bool is_there,
                    constant VideoParams &video, constant SphereParams &sphere,
                    texture2d<float> luma_texture,
                    texture2d<float> chroma_texture) {
  float2 texel =
      1.0 / float2(luma_texture.get_width(), luma_texture.get_height());
  float2 step = max(abs(dfdx(at)), abs(dfdy(at)));
  // The globe ends behind the person, where the step from one side of the
  // picture to the other isn't one.
  step = clamp(min(step, abs(sphere.eye.zw - step)), texel, 8.0 * texel);
  float2 place = inside_eye(at, texel, sphere);
  float sharpness = video.options.y;
  float luma =
      sharpness > 0.0
          ? sharp_luma(luma_texture, place, step, sharpness)
          : luma_texture.sample(video_sampler, place, level(0.0)).r;
  float2 chroma = chroma_texture
                      .sample(video_sampler,
                              place + float2(video.options.x, 0.0), level(0.0))
                      .rg;
  float4 ycbcr = float4(luma, chroma, 1.0);
  float3 signal = float3(dot(ycbcr, video.red), dot(ycbcr, video.green),
                         dot(ycbcr, video.blue));
  float3 color = float3(0.0);
  if (is_there) {
    color = video.options.z > 0.0 ? hdr_color(signal, video.hdr)
                                  : saturate(signal);
  }
  float distance = quad_sdf(pixel, video.bounds, video.corner_radii);
  return float4(color, saturate(0.5 - distance));
}

SphereCopy sphere_copy(float2 at, bool is_there, constant SphereParams &sphere,
                       texture2d<float> luma_texture,
                       texture2d<float> chroma_texture) {
  float2 texel =
      1.0 / float2(luma_texture.get_width(), luma_texture.get_height());
  float2 place = inside_eye(at, texel, sphere);
  SphereCopy copy;
  copy.luma = sphere.black.x;
  copy.chroma = float2(sphere.black.y, sphere.black.y);
  if (is_there) {
    copy.luma = luma_texture.sample(video_sampler, place, level(0.0)).r;
    copy.chroma = chroma_texture.sample(video_sampler, place, level(0.0)).rg;
  }
  return copy;
}

fragment float4 globe_fragment(
    VideoVertexOutput input [[stage_in]],
    constant VideoParams &video [[buffer(VideoInputIndex_Params)]],
    constant SphereParams &sphere [[buffer(SphereInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(VideoInputIndex_LumaTexture)]],
    texture2d<float> chroma_texture
    [[texture(VideoInputIndex_ChromaTexture)]]) {
  float3 at = globe_position(input.texture_position, sphere);
  return sphere_color(input.position.xy, at.xy, at.z > 0.0, video, sphere,
                      luma_texture, chroma_texture);
}

fragment SphereCopy globe_copy_fragment(
    VideoVertexOutput input [[stage_in]],
    constant SphereParams &sphere [[buffer(SphereInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(VideoInputIndex_LumaTexture)]],
    texture2d<float> chroma_texture
    [[texture(VideoInputIndex_ChromaTexture)]]) {
  float3 at = globe_position(input.texture_position, sphere);
  return sphere_copy(at.xy, at.z > 0.0, sphere, luma_texture, chroma_texture);
}

// What is behind the person ends where the depth begins. The scissor rectangle
// ends the rest.
vertex VideoVertexOutput mesh_vertex(
    uint vertex_id [[vertex_id]],
    constant VideoParams &video [[buffer(VideoInputIndex_Params)]],
    constant SphereParams &sphere [[buffer(SphereInputIndex_Params)]],
    const device SphereCorner *corners [[buffer(SphereInputIndex_Corners)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float3 corner = float3(corners[vertex_id].place);
  float2 texture_position = float2(corners[vertex_id].texture_position);
  float depth = dot(corner, sphere.forward.xyz);
  float2 place = float2(dot(corner, sphere.right.xyz) / sphere.right.w,
                        -dot(corner, sphere.up.xyz) / sphere.up.w);
  // In pixels, times the depth.
  float2 origin = float2(video.bounds.origin.x, video.bounds.origin.y);
  float2 size = float2(video.bounds.size.width, video.bounds.size.height);
  float2 pixel = origin * depth + 0.5 * (place + depth) * size;
  float2 viewport =
      float2(float(viewport_size->width), float(viewport_size->height));
  float2 position = pixel / viewport * float2(2.0, -2.0);
  return VideoVertexOutput{
      float4(position.x - depth, position.y + depth, depth - 0.0001, depth),
      sphere.eye.xy + texture_position * sphere.eye.zw};
}

fragment float4 mesh_fragment(
    VideoVertexOutput input [[stage_in]],
    constant VideoParams &video [[buffer(VideoInputIndex_Params)]],
    constant SphereParams &sphere [[buffer(SphereInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(VideoInputIndex_LumaTexture)]],
    texture2d<float> chroma_texture
    [[texture(VideoInputIndex_ChromaTexture)]]) {
  return sphere_color(input.position.xy, input.texture_position, true, video,
                      sphere, luma_texture, chroma_texture);
}

fragment SphereCopy mesh_copy_fragment(
    VideoVertexOutput input [[stage_in]],
    constant SphereParams &sphere [[buffer(SphereInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(VideoInputIndex_LumaTexture)]],
    texture2d<float> chroma_texture
    [[texture(VideoInputIndex_ChromaTexture)]]) {
  return sphere_copy(input.texture_position, true, sphere, luma_texture,
                     chroma_texture);
}

// Has the layout of `GlowParams` in metal_glow.rs. Lengths are in heights of
// the picture.
struct GlowParams {
  Bounds_ScaledPixels bounds;
  Bounds_ScaledPixels content_mask;
  float4 red;
  float4 green;
  float4 blue;
  // Half the size of the picture, and of the light.
  float2 picture;
  float2 area;
  float reach;
  float edge;
  float fade_start;
  float fade_power;
  float2 blur_step;
  // In steps.
  float blur_sigma;
  float seconds;
  float brightness;
  float contrast;
  float saturation;
  float has_bars;
  float opacity;
  float is_hdr;
  float2 pad;
  HdrParams hdr;
};

// Covers a whole texture with one triangle.
vertex VideoVertexOutput glow_cover_vertex(uint vertex_id [[vertex_id]]) {
  float2 place = float2(float((vertex_id << 1u) & 2u), float(vertex_id & 2u));
  return VideoVertexOutput{
      float4(place * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0), place};
}

constant uint GLOW_BAR_SAMPLES = 32u;
constant float GLOW_BAR_LIMIT = 0.36;
constant float GLOW_BAR_LUMA = 0.04;
constant float GLOW_BAR_SECONDS = 0.5;
constant float GLOW_BAR_STEP = 0.02;

// Counts the black lines at one side of the picture, up to `limit`.
uint glow_black_lines(texture2d<float> luma_texture, float4 red, bool is_column,
                      bool is_from_end, uint2 size, uint limit) {
  uint count = is_column ? size.x : size.y;
  uint length = is_column ? size.y : size.x;
  uint lines = 0u;
  bool is_black = true;
  while (is_black && lines < limit) {
    uint at = is_from_end ? count - 1u - lines : lines;
    for (uint i = 0u; is_black && i < GLOW_BAR_SAMPLES; i++) {
      uint along = (2u * i + 1u) * length / (2u * GLOW_BAR_SAMPLES);
      float luma =
          luma_texture.read(is_column ? uint2(at, along) : uint2(along, at)).r;
      float grey = 128.0 / 255.0;
      is_black = dot(float4(luma, grey, grey, 1.0), red) <= GLOW_BAR_LUMA;
    }
    lines += is_black ? 1u : 0u;
  }
  return lines;
}

// The left pixel is about the bars above and below the picture, the right one
// about those beside it. They hold: the bars in use, another size that was just
// seen, for how many seconds, and 1.
fragment float4 glow_bars_fragment(
    VideoVertexOutput input [[stage_in]],
    constant GlowParams &glow [[buffer(GlowInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(GlowInputIndex_Source)]],
    texture2d<float> bars_texture [[texture(GlowInputIndex_Bars)]]) {
  bool is_column = input.position.x > 1.0;
  float4 last = bars_texture.read(uint2(is_column ? 1u : 0u, 0u));
  uint2 size = uint2(luma_texture.get_width(), luma_texture.get_height());
  uint count = is_column ? size.x : size.y;
  uint limit = uint(float(count) * GLOW_BAR_LIMIT);
  uint lines =
      min(glow_black_lines(luma_texture, glow.red, is_column, false, size, limit),
          glow_black_lines(luma_texture, glow.red, is_column, true, size, limit));
  // A black picture says nothing about its bars.
  if (lines >= limit) {
    return float4(last.x, last.y, 0.0, last.w);
  }
  float seen = float(lines) / float(count);
  float tolerance = 2.5 / float(count);
  if (last.w == 0.0 || seen < last.x - GLOW_BAR_STEP) {
    return float4(seen, seen, 0.0, 1.0);
  }
  // Compression blurs the edge of the bars by a few lines, and a dark scene can
  // look like bigger bars for a moment.
  bool is_same =
      seen >= last.x - tolerance && seen <= last.x + 0.5 / float(count);
  if (is_same || abs(seen - last.y) > tolerance) {
    return float4(last.x, seen, 0.0, 1.0);
  }
  float next = min(seen, last.y);
  float seconds = last.z + glow.seconds;
  return seconds > GLOW_BAR_SECONDS ? float4(next, next, 0.0, 1.0)
                                    : float4(last.x, next, seconds, 1.0);
}

float glow_strength(float beyond, float half_picture,
                    constant GlowParams &glow) {
  float start = max(glow.fade_start, -half_picture);
  float way = saturate((beyond - start) / max(glow.reach - start, 0.0001));
  return 1.0 - pow(way, glow.fade_power);
}

constant uint GLOW_TAPS = 4u;

// Rings of `edge` around the picture, each showing the picture enlarged to end
// where the ring ends. The rings and the fade follow Ambient light for YouTube,
// Copyright (c) 2017 Wessel Kroos, MIT licence.
fragment float4 glow_spread_fragment(
    VideoVertexOutput input [[stage_in]],
    constant GlowParams &glow [[buffer(GlowInputIndex_Params)]],
    texture2d<float> luma_texture [[texture(GlowInputIndex_Source)]],
    texture2d<float> chroma_texture [[texture(GlowInputIndex_Chroma)]],
    texture2d<float> bars_texture [[texture(GlowInputIndex_Bars)]]) {
  float2 bars =
      glow.has_bars > 0.0 ? covered_bars(bars_texture) : float2(0.0);
  float2 shown = 1.0 - 2.0 * bars;
  float2 half_picture = glow.picture * shown;
  float2 place = (input.texture_position * 2.0 - 1.0) * glow.area;
  float2 beyond = abs(place) - half_picture;
  float strength = glow_strength(beyond.x, half_picture.x, glow) *
                   glow_strength(beyond.y, half_picture.y, glow);
  if (strength <= 0.0) {
    return float4(0.0);
  }

  float ring = max(ceil(max(beyond.x, beyond.y) / glow.edge), 0.0);
  float2 ring_size = half_picture + ring * glow.edge;
  float2 texel = 2.0 * glow.area * glow.blur_step;
  float3 color = float3(0.0);
  for (uint y = 0u; y < GLOW_TAPS; y++) {
    for (uint x = 0u; x < GLOW_TAPS; x++) {
      float2 tap = (float2(float(x), float(y)) + 0.5) / float(GLOW_TAPS);
      float2 offset = (tap - 0.5) * texel;
      float2 at =
          0.5 + 0.5 * shown * clamp((place + offset) / ring_size, -1.0, 1.0);
      float4 ycbcr = float4(luma_texture.sample(video_sampler, at, level(0.0)).r,
                            chroma_texture.sample(video_sampler, at, level(0.0)).rg,
                            1.0);
      float3 signal = float3(dot(ycbcr, glow.red), dot(ycbcr, glow.green),
                             dot(ycbcr, glow.blue));
      color += glow.is_hdr > 0.0 ? hdr_color(signal, glow.hdr) : saturate(signal);
    }
  }
  color = color / float(GLOW_TAPS * GLOW_TAPS);
  return float4(color * strength, strength);
}

fragment float4 glow_blur_fragment(
    VideoVertexOutput input [[stage_in]],
    constant GlowParams &glow [[buffer(GlowInputIndex_Params)]],
    texture2d<float> source [[texture(GlowInputIndex_Source)]]) {
  float2 place = input.texture_position;
  float sigma = glow.blur_sigma;
  float4 sum = source.sample(video_sampler, place, level(0.0));
  float total = 1.0;
  float falloff = sigma > 0.0 ? -0.5 / (sigma * sigma) : 0.0;
  // One filtered sample between two texels stands for both.
  for (float i = 1.0; i <= 3.0 * sigma; i += 2.0) {
    float near_weight = exp(i * i * falloff);
    float far_weight = exp((i + 1.0) * (i + 1.0) * falloff);
    float weight = near_weight + far_weight;
    float2 offset = (i + far_weight / weight) * glow.blur_step;
    sum += weight * source.sample(video_sampler, place + offset, level(0.0));
    sum += weight * source.sample(video_sampler, place - offset, level(0.0));
    total += 2.0 * weight;
  }
  return sum / total;
}

vertex VideoVertexOutput glow_vertex(
    uint vertex_id [[vertex_id]],
    constant GlowParams &glow [[buffer(GlowInputIndex_Params)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  ClippedVertex clipped =
      clip_to_mask(unit_vertex, glow.bounds, glow.content_mask);
  return VideoVertexOutput{
      to_device_position_impl(clipped.position, viewport_size),
      clipped.unit_vertex};
}

// Bilinear filtering alone shows the grid of a texture that is enlarged this
// much.
float4 glow_sample(texture2d<float> source, float2 texture_position) {
  float2 size = float2(source.get_width(), source.get_height());
  float2 position = texture_position * size - 0.5;
  float2 f = fract(position);
  float2 origin = position - f;
  float2 f2 = f * f;
  float2 f3 = f2 * f;
  float2 w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
  float2 w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
  float2 w3 = f3 / 6.0;
  float2 low = w0 + w1;
  float2 high = 1.0 - low;
  float2 a = (origin - 0.5 + w1 / low) / size;
  float2 b = (origin + 1.5 + w3 / high) / size;
  float4 upper =
      low.x * source.sample(video_sampler, float2(a.x, a.y), level(0.0)) +
      high.x * source.sample(video_sampler, float2(b.x, a.y), level(0.0));
  float4 lower =
      low.x * source.sample(video_sampler, float2(a.x, b.y), level(0.0)) +
      high.x * source.sample(video_sampler, float2(b.x, b.y), level(0.0));
  return low.y * upper + high.y * lower;
}

fragment float4 glow_fragment(
    VideoVertexOutput input [[stage_in]],
    constant GlowParams &glow [[buffer(GlowInputIndex_Params)]],
    texture2d<float> source [[texture(GlowInputIndex_Source)]]) {
  float4 light = glow_sample(source, input.texture_position);
  if (light.a < 0.001) {
    return float4(0.0);
  }
  float3 color = light.rgb / light.a;
  color = saturate((color - 0.5) * glow.contrast + 0.5);
  color = saturate(color * glow.brightness);
  color = saturate(
      mix(float3(dot(color, BT709_LUMA)), color, glow.saturation));
  // 8 bits per channel show steps in a gradient this wide. Noise below one step
  // hides them.
  float2 pixel = floor(input.position.xy);
  float pattern = fract(dot(pixel, float2(0.06711056, 0.00583715)));
  float noise = fract(52.9829189 * pattern) - 0.5;
  float3 shown = color * light.a + noise * saturate(light.a * 32.0) / 255.0;
  return float4(shown, light.a) * glow.opacity;
}

struct NativeViewVertexOutput {
  float4 position [[position]];
};

vertex NativeViewVertexOutput native_view_vertex(
    uint vertex_id [[vertex_id]], uint native_view_id [[instance_id]],
    constant SurfaceBounds *native_views [[buffer(SurfaceInputIndex_Surfaces)]],
    constant Size_DevicePixels *viewport_size
    [[buffer(GlobalInputIndex_ViewportSize)]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  SurfaceBounds native_view = native_views[native_view_id];
  ClippedVertex clipped = clip_to_mask(unit_vertex, native_view.bounds,
                                       native_view.content_mask.bounds);
  return NativeViewVertexOutput{
      to_device_position_impl(clipped.position, viewport_size)};
}

// The pipeline does not blend, so this erases what was drawn beneath the view.
fragment float4 native_view_fragment(NativeViewVertexOutput input [[stage_in]]) {
  return float4(0.);
}

float4 hsla_to_rgba(Hsla hsla) {
  float h = hsla.h * 6.0; // Now, it's an angle but scaled in [0, 6) range
  float s = hsla.s;
  float l = hsla.l;
  float a = hsla.a;

  float c = (1.0 - fabs(2.0 * l - 1.0)) * s;
  float x = c * (1.0 - fabs(fmod(h, 2.0) - 1.0));
  float m = l - c / 2.0;

  float r = 0.0;
  float g = 0.0;
  float b = 0.0;

  if (h >= 0.0 && h < 1.0) {
    r = c;
    g = x;
    b = 0.0;
  } else if (h >= 1.0 && h < 2.0) {
    r = x;
    g = c;
    b = 0.0;
  } else if (h >= 2.0 && h < 3.0) {
    r = 0.0;
    g = c;
    b = x;
  } else if (h >= 3.0 && h < 4.0) {
    r = 0.0;
    g = x;
    b = c;
  } else if (h >= 4.0 && h < 5.0) {
    r = x;
    g = 0.0;
    b = c;
  } else {
    r = c;
    g = 0.0;
    b = x;
  }

  float4 rgba;
  rgba.x = (r + m);
  rgba.y = (g + m);
  rgba.z = (b + m);
  rgba.w = a;
  return rgba;
}

float3 srgb_to_linear(float3 color) {
  return pow(color, float3(2.2));
}

float3 linear_to_srgb(float3 color) {
  return pow(color, float3(1.0 / 2.2));
}

// Converts a sRGB color to the Oklab color space.
// Reference: https://bottosson.github.io/posts/oklab/#converting-from-linear-srgb-to-oklab
float4 srgb_to_oklab(float4 color) {
  // Convert non-linear sRGB to linear sRGB
  color = float4(srgb_to_linear(color.rgb), color.a);

  float l = 0.4122214708 * color.r + 0.5363325363 * color.g + 0.0514459929 * color.b;
  float m = 0.2119034982 * color.r + 0.6806995451 * color.g + 0.1073969566 * color.b;
  float s = 0.0883024619 * color.r + 0.2817188376 * color.g + 0.6299787005 * color.b;

  float l_ = pow(l, 1.0/3.0);
  float m_ = pow(m, 1.0/3.0);
  float s_ = pow(s, 1.0/3.0);

  return float4(
   	0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
   	1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
   	0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
   	color.a
  );
}

// Converts an Oklab color to the sRGB color space.
float4 oklab_to_srgb(float4 color) {
  float l_ = color.r + 0.3963377774 * color.g + 0.2158037573 * color.b;
  float m_ = color.r - 0.1055613458 * color.g - 0.0638541728 * color.b;
  float s_ = color.r - 0.0894841775 * color.g - 1.2914855480 * color.b;

  float l = l_ * l_ * l_;
  float m = m_ * m_ * m_;
  float s = s_ * s_ * s_;

  float3 linear_rgb = float3(
   	4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
   	-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
   	-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
  );

  // Convert linear sRGB to non-linear sRGB
  return float4(linear_to_srgb(linear_rgb), color.a);
}

float4 to_device_position_impl(float2 position,
                               constant Size_DevicePixels *input_viewport_size) {
  float2 viewport_size = float2((float)input_viewport_size->width,
                                (float)input_viewport_size->height);
  float2 device_position =
      position / viewport_size * float2(2., -2.) + float2(-1., 1.);
  return float4(device_position, 0., 1.);
}

float4 to_device_position(float2 unit_vertex, Bounds_ScaledPixels bounds,
                          constant Size_DevicePixels *input_viewport_size) {
  float2 position =
      unit_vertex * float2(bounds.size.width, bounds.size.height) +
      float2(bounds.origin.x, bounds.origin.y);
  return to_device_position_impl(position, input_viewport_size);
}

float4 to_device_position_transformed(float2 unit_vertex, Bounds_ScaledPixels bounds,
                          TransformationMatrix transformation,
                          constant Size_DevicePixels *input_viewport_size) {
  float2 position =
      unit_vertex * float2(bounds.size.width, bounds.size.height) +
      float2(bounds.origin.x, bounds.origin.y);

  // Apply the transformation matrix to the position via matrix multiplication.
  float2 transformed_position = float2(0, 0);
  transformed_position[0] = position[0] * transformation.rotation_scale[0][0] + position[1] * transformation.rotation_scale[0][1];
  transformed_position[1] = position[0] * transformation.rotation_scale[1][0] + position[1] * transformation.rotation_scale[1][1];

  // Add in the translation component of the transformation matrix.
  transformed_position[0] += transformation.translation[0];
  transformed_position[1] += transformation.translation[1];

  float2 viewport_size = float2((float)input_viewport_size->width,
                                (float)input_viewport_size->height);
  float2 device_position =
      transformed_position / viewport_size * float2(2., -2.) + float2(-1., 1.);
  return float4(device_position, 0., 1.);
}


float2 to_tile_position(float2 unit_vertex, AtlasTile tile,
                        constant Size_DevicePixels *atlas_size) {
  float2 tile_origin = float2(tile.bounds.origin.x, tile.bounds.origin.y);
  float2 tile_size = float2(tile.bounds.size.width, tile.bounds.size.height);
  return (tile_origin + unit_vertex * tile_size) /
         float2((float)atlas_size->width, (float)atlas_size->height);
}

// Selects corner radius based on quadrant.
float pick_corner_radius(float2 center_to_point, Corners_ScaledPixels corner_radii) {
  if (center_to_point.x < 0.) {
    if (center_to_point.y < 0.) {
      return corner_radii.top_left;
    } else {
      return corner_radii.bottom_left;
    }
  } else {
    if (center_to_point.y < 0.) {
      return corner_radii.top_right;
    } else {
      return corner_radii.bottom_right;
    }
  }
}

// Signed distance of the point to the quad's border - positive outside the
// border, and negative inside.
float quad_sdf(float2 point, Bounds_ScaledPixels bounds,
               Corners_ScaledPixels corner_radii) {
    float2 half_size = float2(bounds.size.width, bounds.size.height) / 2.0;
    float2 center = float2(bounds.origin.x, bounds.origin.y) + half_size;
    float2 center_to_point = point - center;
    float corner_radius = pick_corner_radius(center_to_point, corner_radii);
    float2 corner_to_point = fabs(center_to_point) - half_size;
    float2 corner_center_to_point = corner_to_point + corner_radius;
    return quad_sdf_impl(corner_center_to_point, corner_radius);
}

// Implementation of quad signed distance field
float quad_sdf_impl(float2 corner_center_to_point, float corner_radius) {
    if (corner_radius == 0.0) {
        // Fast path for unrounded corners
        return max(corner_center_to_point.x, corner_center_to_point.y);
    } else {
        // Signed distance of the point from a quad that is inset by corner_radius
        // It is negative inside this quad, and positive outside
        float signed_distance_to_inset_quad =
            // 0 inside the inset quad, and positive outside
            length(max(float2(0.0), corner_center_to_point)) +
            // 0 outside the inset quad, and negative inside
            min(0.0, max(corner_center_to_point.x, corner_center_to_point.y));

        return signed_distance_to_inset_quad - corner_radius;
    }
}

ClippedVertex clip_to_mask(float2 unit_vertex, Bounds_ScaledPixels bounds,
                           Bounds_ScaledPixels mask) {
  float2 bounds_origin = float2(bounds.origin.x, bounds.origin.y);
  float2 bounds_size = float2(bounds.size.width, bounds.size.height);
  float2 mask_origin = float2(mask.origin.x, mask.origin.y);
  float2 mask_size = float2(mask.size.width, mask.size.height);
  float2 origin = max(bounds_origin, mask_origin);
  float2 corner = min(bounds_origin + bounds_size, mask_origin + mask_size);
  float2 size = max(corner - origin, float2(0.));

  ClippedVertex result;
  result.position = origin + unit_vertex * size;
  result.unit_vertex = (result.position - bounds_origin) / bounds_size;
  return result;
}

float4 distance_from_clip_rect_transformed(float2 unit_vertex, Bounds_ScaledPixels bounds,
                               Bounds_ScaledPixels clip_bounds, TransformationMatrix transformation) {
  float2 position =
      unit_vertex * float2(bounds.size.width, bounds.size.height) +
      float2(bounds.origin.x, bounds.origin.y);
  float2 transformed_position = float2(0, 0);
  transformed_position[0] = position[0] * transformation.rotation_scale[0][0] + position[1] * transformation.rotation_scale[0][1];
  transformed_position[1] = position[0] * transformation.rotation_scale[1][0] + position[1] * transformation.rotation_scale[1][1];
  transformed_position[0] += transformation.translation[0];
  transformed_position[1] += transformation.translation[1];

  return float4(transformed_position.x - clip_bounds.origin.x,
                clip_bounds.origin.x + clip_bounds.size.width - transformed_position.x,
                transformed_position.y - clip_bounds.origin.y,
                clip_bounds.origin.y + clip_bounds.size.height - transformed_position.y);
}

float4 over(float4 below, float4 above) {
  float alpha = above.a + below.a * (1.0 - above.a);
  float3 premultiplied =
      above.rgb * above.a + below.rgb * below.a * (1.0 - above.a);
  return float4(premultiplied / (alpha == 0.0 ? 1.0 : alpha), alpha);
}

PreparedBackground prepare_background(Background background) {
  PreparedBackground prepared;
  prepared.tag = background.tag;
  prepared.color1 = float4(0.0);

  if (background.tag == 1u) {
    prepared.color0 = hsla_to_rgba(background.colors[0].color);
    prepared.color1 = hsla_to_rgba(background.colors[1].color);
    // Interpolating in Oklab means converting the endpoints once rather
    // than at every stop evaluation.
    if (background.color_space == 1u) {
      prepared.color0 = srgb_to_oklab(prepared.color0);
      prepared.color1 = srgb_to_oklab(prepared.color1);
    }
  } else {
    prepared.color0 = hsla_to_rgba(background.solid);
  }

  return prepared;
}

// Ordered (Bayer 4x4) dither threshold, remapped to [-1, +1].
float dither_offset(float2 position) {
  uint2 cell = uint2(position) & uint2(3u);
  uint z = cell.x ^ cell.y;
  uint threshold = ((z & 1u) << 3) | ((cell.y & 1u) << 2) | (z & 2u) |
                   ((cell.y & 2u) >> 1);
  return (float(threshold) + 0.5) * (1.0 / 8.0) - 1.0;
}

float4 background_color(PreparedBackground prepared, Background background,
                        Bounds_ScaledPixels bounds, float2 position) {
  float4 color = prepared.color0;
  if (prepared.tag == 0u) {
    return color;
  }

  float2 origin = float2(bounds.origin.x, bounds.origin.y);
  float2 size = float2(bounds.size.width, bounds.size.height);

  switch (prepared.tag) {
    case 1: {
      // -90 degrees to match the CSS gradient angle.
      float radians = (fmod(background.gradient_angle_or_pattern_height, 360.0) - 90.0) *
                      (M_PI_F / 180.0);
      float2 direction = float2(cos(radians), sin(radians));

      // Expand the short side to be the same as the long side
      if (size.x > size.y) {
        direction.y *= size.y / size.x;
      } else {
        direction.x *= size.x / size.y;
      }

      float extent = abs(direction.x) > abs(direction.y) ? size.x : size.y;
      float direction_length = length(direction);
      float span = background.colors[1].percentage - background.colors[0].percentage;
      // The half-extent term is exactly half of `extent`, so the
      // position-independent part reduces to this.
      float offset = 0.5 - background.colors[0].percentage;

      // t = dot(position - center, gradient.xy) + gradient.z
      float3 gradient = float3(0.0);
      if (direction_length != 0.0 && extent != 0.0) {
        if (span == 0.0) {
          const float STEP = 1e30;
          gradient = float3(direction / (direction_length * extent) * STEP, offset * STEP);
        } else {
          gradient = float3(direction / (direction_length * extent * span), offset / span);
        }
      }
      float2 center = origin + size * 0.5;
      float t = saturate(dot(position - center, gradient.xy) + gradient.z);
      color = mix(prepared.color0, prepared.color1, t);
      if (background.color_space == 1u) {
        color = oklab_to_srgb(color);
      }

      // Dither to reduce banding in gradients (especially dark/alpha).
      float dither = dither_offset(position);
      color.rgb += dither * 1.0 / 255.0;
      color.a += dither * 1.5 / 255.0;
      break;
    }
    case 2: {
      float pattern_height_encoded = background.gradient_angle_or_pattern_height;
      float pattern_width = (pattern_height_encoded / 65535.0) / 255.0;
      float pattern_interval = fmod(pattern_height_encoded, 65535.0) / 255.0;
      float pattern_height = pattern_width + pattern_interval;
      // Only the rotated x coordinate is used, and multiplying by the
      // rotation reduces it to dot(v, float2(cos a, sin a)).
      float stripe_angle = M_PI_F / 4.0;
      float2 stripe_direction = float2(cos(stripe_angle), sin(stripe_angle));
      float pattern_period = pattern_height * sin(stripe_angle);
      float threshold = pattern_period * (pattern_width / pattern_height) / 2.0;
      float pattern = fmod(dot(position - origin, stripe_direction), pattern_period);
      float distance = min(pattern, pattern_period - pattern) - threshold;
      color.a *= saturate(0.5 - distance);
      break;
    }
    case 3: {
      // checkerboard
      float cell_size = background.gradient_angle_or_pattern_height;
      float2 relative_position = position - origin;
      float x_index = floor(relative_position.x / cell_size);
      float y_index = floor(relative_position.y / cell_size);
      color.a *= saturate(fmod(x_index + y_index, 2.0));
      break;
    }
  }

  return color;
}

bool has_rounded_corners(Corners_ScaledPixels corner_radii) {
  return corner_radii.top_left != 0.0 || corner_radii.top_right != 0.0 ||
         corner_radii.bottom_right != 0.0 || corner_radii.bottom_left != 0.0;
}

bool has_border(Edges_ScaledPixels border_widths) {
  return border_widths.top != 0.0 || border_widths.right != 0.0 ||
         border_widths.bottom != 0.0 || border_widths.left != 0.0;
}

bool is_shaped(Quad quad) {
  return has_rounded_corners(quad.corner_radii) || has_border(quad.border_widths);
}
