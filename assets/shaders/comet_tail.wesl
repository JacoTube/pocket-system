// Comet tail ribbon: ion (straight) or dust (curved), placed on the GPU from uniforms.
// The mesh is a unit strip along +X with y = ±1; all spatial sizing comes from Tail uniforms.

import bevy_pbr::render::mesh_view_bindings::view;

struct Tail {
    head: vec4<f32>,   // xyz: comet position rel. camera (render space, km); w: length L (km)
    axis0: vec4<f32>,  // xyz: start direction (render space, unit); w: curvature k (0 for ion tail)
    lag: vec4<f32>,    // xyz: -v_hat in render space (unit); w: half-width at the end (km)
    color: vec4<f32>,  // rgb colour; w: intensity
    extra: vec4<f32>,  // x: half-width at head (km), y z w unused
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tail: Tail;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) u: f32,
    @location(1) side: f32,
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let u = v.position.x;
    let side = v.position.y;
    let L = tail.head.w;
    let k = tail.axis0.w;

    // Quadratic centreline: c(s) = head + L * (u * axis0 + 0.5 * k * u² * lag)
    let c = tail.head.xyz + L * (u * tail.axis0.xyz + 0.5 * k * u * u * tail.lag.xyz);

    // Tangent along the curve
    let t = normalize(tail.axis0.xyz + k * u * tail.lag.xyz);

    // Ribbon side vector faces the camera (at render-space origin)
    let c_dir = normalize(c);
    let side_dir = normalize(cross(t, c_dir));

    // Width interpolation from head to end
    let w = mix(tail.extra.x, tail.lag.w, u);

    let world = c + side_dir * side * w;
    out.clip = view.clip_from_world * vec4<f32>(world, 1.0);
    out.u = u;
    out.side = side;
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    // Exponential decay along the tail and Gaussian falloff across it
    // Brightness falls along the tail; across it a soft profile that reaches zero at the ribbon edge.
    let edge = 1.0 - in.side * in.side;
    let a = exp(-3.0 * in.u) * edge * edge * smoothstep(0.0, 0.03, in.u);
    return vec4<f32>(tail.color.rgb * tail.color.w * a, 0.0);
}
