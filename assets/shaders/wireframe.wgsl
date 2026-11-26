struct Camera {
  view_projection: mat4x4<f32>,
  position: vec4<f32>,
};

struct Object {
  model: mat4x4<f32>,
  params: vec4<f32>,
  material: vec4<f32>,
  lens_a: vec4<f32>,
  lens_b: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var<uniform> object: Object;

struct VsOut {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(perspective, centroid) bary: vec3<f32>,
  @location(1) world_position: vec3<f32>,
  @location(2) local_position: vec3<f32>,
};

fn sky_hash(p: vec2<f32>) -> f32 {
  return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn sky_noise(p: vec2<f32>) -> f32 {
  let cell = floor(p);
  let fraction = fract(p);
  let blend = fraction * fraction * (3.0 - 2.0 * fraction);
  let lower = mix(sky_hash(cell), sky_hash(cell + vec2<f32>(1.0, 0.0)), blend.x);
  let upper = mix(sky_hash(cell + vec2<f32>(0.0, 1.0)), sky_hash(cell + vec2<f32>(1.0, 1.0)), blend.x);
  return mix(lower, upper, blend.y);
}

fn lens_background(position: vec2<f32>, lens: vec4<f32>) -> vec4<f32> {
  if lens.z <= 0.0 || lens.w <= 0.0 {
    return vec4<f32>(position, 0.0, 0.0);
  }
  let displacement = position - lens.xy;
  let radius = max(lens.z, 0.001);
  let distance_to_focus = max(length(displacement), radius * 0.01);
  let locality = 1.0 - smoothstep(radius * 4.5, radius * 5.25, distance_to_focus);
  let bend = lens.w * 6.0 * radius * radius
    / (distance_to_focus + radius * 0.15) * locality;
  let warped_position = position + displacement / distance_to_focus * bend;
  let shadow = 1.0 - smoothstep(radius, radius * 1.04, distance_to_focus);
  let ring_radius = distance_to_focus / radius;
  let primary_ring = 1.0 - smoothstep(0.04, 0.16, abs(ring_radius - 3.65));
  let secondary_ring = (1.0 - smoothstep(0.04, 0.13, abs(ring_radius - 4.25))) * 0.24;
  return vec4<f32>(warped_position, shadow, max(primary_ring, secondary_ring));
}

@vertex
fn vs_main(@location(0) in_pos: vec3<f32>, @location(1) in_bary: vec3<f32>) -> VsOut {
  var out: VsOut;
  let world_position = object.model * vec4(in_pos, 1.0);
  out.position = camera.view_projection * world_position;
  out.bary = in_bary;
  out.world_position = world_position.xyz;
  out.local_position = in_pos;
  return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  if object.params.x > 1.5 {
    let lens_a = lens_background(in.local_position.xy, object.lens_a);
    let lens_b = lens_background(in.local_position.xy, object.lens_b);
    let background_position = lens_a.xy + lens_b.xy - in.local_position.xy;
    let shadow = max(lens_a.z, lens_b.z);
    let photon_ring = max(lens_a.w, lens_b.w) * max(object.lens_a.w, object.lens_b.w) * 1.8;
    let coordinate = background_position * 0.035;
    let cloud = sky_noise(coordinate) * 0.57 + sky_noise(coordinate * 2.1) * 0.29 + sky_noise(coordinate * 4.3) * 0.14;
    let dust = smoothstep(0.42, 0.8, cloud);
    let base = vec3<f32>(0.006, 0.012, 0.027);
    let blue = vec3<f32>(0.025, 0.095, 0.16);
    let cyan = vec3<f32>(0.025, 0.19, 0.22);
    let star_cell = floor(coordinate * 70.0);
    let star_fraction = fract(coordinate * 70.0);
    let star_seed = sky_hash(star_cell);
    let star_center = vec2<f32>(
      sky_hash(star_cell + vec2<f32>(17.0, 3.0)),
      sky_hash(star_cell + vec2<f32>(5.0, 29.0))
    );
    let star_shape = 1.0 - smoothstep(0.08, 0.46, distance(star_fraction, star_center));
    let star = step(0.994, star_seed) * star_shape;
    let star_color = vec3<f32>(0.48, 0.78, 0.92) * star * (0.35 + sky_hash(star_cell + vec2<f32>(11.0, 41.0)) * 0.65);
    let color = base + blue * dust + cyan * dust * dust * 0.5 + star_color
      + vec3<f32>(1.0, 0.58, 0.29) * photon_ring;
    return vec4<f32>(mix(color, vec3<f32>(0.0), shadow), 1.0);
  }
  if object.params.x > 0.5 {
    let spacing = object.params.y;
    let major_spacing = object.params.z;
    let coordinate = in.world_position.xz / spacing;
    let distance_to_line = abs(fract(coordinate - vec2<f32>(0.5)) - vec2<f32>(0.5));
    let aa = max(fwidth(coordinate), vec2<f32>(0.0001));
    let minor_line = 1.0 - min(min(distance_to_line.x / aa.x, distance_to_line.y / aa.y), 1.0);

    let major_coordinate = in.world_position.xz / major_spacing;
    let major_distance = abs(fract(major_coordinate - vec2<f32>(0.5)) - vec2<f32>(0.5));
    let major_aa = max(fwidth(major_coordinate), vec2<f32>(0.0001));
    let major_line = 1.0 - min(min(major_distance.x / major_aa.x, major_distance.y / major_aa.y), 1.0);

    let camera_distance = distance(camera.position.xyz, in.world_position);
    let fade = 1.0 - smoothstep(40.0, 180.0, camera_distance);
    let background = vec3<f32>(0.08, 0.12, 0.10);
    let minor_color = vec3<f32>(0.18, 0.24, 0.22);
    let major_color = vec3<f32>(0.32, 0.40, 0.36);
    let grid_color = mix(background, minor_color, minor_line);
    let color = mix(grid_color, major_color, major_line);
    return vec4<f32>(mix(background, color, fade), 1.0);
  }
  if object.params.x < -2.5 {
    let radial_distance = length(in.local_position.xy);
    let halo = 1.0 - smoothstep(0.15, 1.0, radial_distance);
    let alpha = halo * object.material.x;
    if alpha <= 0.001 {
      discard;
    }
    return vec4<f32>(object.params.yzw, alpha);
  }

  let pixel_width = clamp(fwidth(in.bary), vec3<f32>(0.000001), vec3<f32>(0.025));
  let coverage = smoothstep(pixel_width * 0.5, pixel_width * 1.5, in.bary);
  let t = min(min(coverage.x, coverage.y), coverage.z);
  var fill = vec3<f32>(0.9, 0.9, 0.9);
  if object.params.x < -1.5 {
    fill = object.params.yzw;
  } else if object.params.x < 0.0 {
    let normal = normalize(cross(dpdx(in.world_position), dpdy(in.world_position)));
    let light = 0.55 + 0.45 * abs(dot(normal, normalize(vec3<f32>(0.3, 0.8, 0.5))));
    fill = object.params.yzw * light;
  }
  let edge_col = vec3<f32>(0.0, 0.0, 0.0);
  let col = mix(edge_col, fill, t);
  return vec4<f32>(col, 1.0);
}
