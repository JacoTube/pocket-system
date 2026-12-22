// Camera-facing coma glow around a comet nucleus.
// A billboard quad sized to the coma radius; fragment computes C₂ emission profile.

import bevy_pbr::render::mesh_view_bindings::view;

struct Coma {
    center_r: vec4<f32>, // xyz: centre rel. camera (render space, km); w: radius (km)
    color: vec4<f32>,    // rgb colour; w: intensity
    params: vec4<f32>,   // x: km per pixel at the comet; y: quad half-size (km)
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> coma: Coma;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) q: vec2<f32>, // km from the nucleus
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let radius = coma.params.y;
    let world = coma.center_r.xyz + (right * v.position.x + up * v.position.y) * radius;
    out.clip = view.clip_from_world * vec4<f32>(world, 1.0);
    out.q = v.position.xy * radius; // km in the plane of the sky
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let rc = coma.center_r.w;
    let px = coma.params.x;
    let r_km = length(in.q);
    let rho = r_km / rc;
    // Column density of a freely expanding coma falls as 1/rho; the inner part is unresolved.
    let halo = 0.05 / (0.05 + max(rho, 0.5 * px / rc)) * (1.0 - smoothstep(0.3, 1.0, rho));
    // Bright nuclear condensation, never smaller than the pixel grid can sample.
    let sigma = max(0.022 * rc, 0.9 * px);
    let core = exp(-0.5 * r_km * r_km / (sigma * sigma));
    let green = mix(vec3<f32>(1.0, 1.0, 0.95), coma.color.rgb, smoothstep(0.0, 0.12, rho));
    return vec4<f32>(green * coma.color.w * (halo + 1.6 * core), 0.0);
}
