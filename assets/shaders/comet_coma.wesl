// Camera-facing coma glow around a comet nucleus.
// A billboard quad sized to the coma radius; fragment computes C₂ emission profile.

import bevy_pbr::render::mesh_view_bindings::view;

struct Coma {
    center_r: vec4<f32>, // xyz: centre rel. camera (render space, km); w: radius (km)
    color: vec4<f32>,    // rgb colour; w: intensity
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> coma: Coma;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) q: vec2<f32>, // normalised coordinates in [-1, 1]
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let radius = coma.center_r.w;
    let world = coma.center_r.xyz + (right * v.position.x + up * v.position.y) * radius;
    out.clip = view.clip_from_world * vec4<f32>(world, 1.0);
    out.q = v.position.xy; // already in [-1, 1] for a unit Rectangle
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let r2 = dot(in.q, in.q);
    // C₂ emission: bright core plus extended halo
    // Column density of a freely expanding coma falls as 1/ρ; add a small unresolved inner core.
    let rho = sqrt(r2);
    let i = (0.04 / (0.04 + rho) + 0.8 * exp(-r2 * 600.0)) * (1.0 - smoothstep(0.25, 1.0, r2));
    return vec4<f32>(coma.color.rgb * coma.color.w * i, 0.0);
}
