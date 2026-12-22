// Camera-facing solar glow: inner corona, scattered light and a point-source core that keeps the Sun
// a dazzling star when it is smaller than a pixel.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;

struct Glow {
    params: vec4<f32>, // x: solar radius km, y: quad half-size km, z: km per px, w: intensity
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> glow: Glow;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) q: vec2<f32>,
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let m = get_world_from_local(v.instance_index);
    let center = m[3].xyz;
    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let half = glow.params.y;
    let world = center + (right * v.position.x + up * v.position.y) * half;
    out.clip = view.clip_from_world * vec4<f32>(world, 1.0);
    // Depth of the near side of the Sun: the glow also covers the photosphere, so that nothing
    // changes abruptly when the disk shrinks below a pixel.
    let near = view.clip_from_world * vec4<f32>(center * (1.0 - min(1.05 * glow.params.x / length(center), 0.99)), 1.0);
    out.clip.z = near.z / near.w * out.clip.w;
    out.q = v.position.xy * half; // km in the glow plane
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let rs = glow.params.x;
    let half = glow.params.y;
    let px = glow.params.z;
    let r = length(in.q);
    let x = max(r / rs, 1.0);

    // K/F corona and instrumental scattering: power law beyond the limb.
    var i = 0.55 * pow(x, -2.6) + 0.06 * pow(x, -1.2);
    // Point source core, ~2 px, dominant when the disk is unresolved.
    let core_px = r / max(px, 1e-6);
    let unresolved = clamp(px / rs * 0.6, 0.0, 1.0);
    i += unresolved * (6.0 * exp(-core_px * core_px * 0.6) + 0.35 * exp(-core_px * 0.18));
    // Fade out at the quad border.
    i *= 1.0 - smoothstep(0.55 * half, half, r);
    // Inside the disk the photosphere is drawn by the sphere.
    let col = vec3<f32>(1.0, 0.9, 0.75) * i * glow.params.w;
    return vec4<f32>(col, 0.0);
}
