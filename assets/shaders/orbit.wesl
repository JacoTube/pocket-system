// Orbit lines: camera-facing ribbons of constant pixel width with an analytic Gaussian profile, so
// that they never shimmer or crawl as the camera moves.
//
// Vertex positions are relative to the orbit centre and split in a high part (multiple of 16384 km)
// and a low remainder; adding the centre-minus-camera offset, split the same way, is exact for the
// high parts. This keeps kilometre precision on orbits billions of kilometres wide.

import bevy_pbr::render::mesh_view_bindings::view;

struct Orbit {
    center_hi: vec4<f32>, // xyz: orbit centre relative to the camera (render space, km), high part; w: body position along the path (0-1)
    center_lo: vec4<f32>, // xyz: low part; w: direction of motion along the path (±1)
    color: vec4<f32>,     // rgb, w: opacity
    params: vec4<f32>,    // x, y: fade-in distances from the camera (km); z: line sigma (px); w: length of the trail (0-1)
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> orbit: Orbit;

struct Vertex {
    @location(0) hi: vec3<f32>,
    @location(1) lo: vec3<f32>,
    @location(2) tangent: vec4<f32>, // xyz direction along the path, w: side (±1)
    @location(3) uv: vec2<f32>,      // x: position along the path (0-1)
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) side_px: f32,
    @location(1) along: f32,
    @location(2) dist: f32,
};

const HALF_WIDTH_SIGMAS: f32 = 3.0;

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let p = (v.hi + orbit.center_hi.xyz) + (v.lo + orbit.center_lo.xyz);
    let dist = max(length(p), 1e-3);
    let ray = p / dist;
    let c = cross(v.tangent.xyz, ray);
    let side = c / max(length(c), 1e-5);
    // Size of a pixel at this depth.
    let depth = max(dot(p, -normalize(view.world_from_view[2].xyz)), dist * 0.05);
    let km_per_px = depth * 2.0 / (view.viewport.w * view.clip_from_view[1][1]);
    let half_px = orbit.params.z * HALF_WIDTH_SIGMAS;
    out.clip = view.clip_from_world * vec4<f32>(p + side * v.tangent.w * half_px * km_per_px, 1.0);
    out.side_px = v.tangent.w * half_px;
    out.along = v.uv.x;
    out.dist = dist;
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let s = in.side_px / orbit.params.z;
    let profile = exp(-0.5 * s * s);
    // The line fades with the time since the body passed: 0 at the body, 1 a full turn behind.
    let behind = fract((orbit.center_hi.w - in.along) * orbit.center_lo.w);
    let trail = 1.0 - orbit.params.w * behind;
    let near = smoothstep(orbit.params.x, orbit.params.y, in.dist);
    return vec4<f32>(orbit.color.rgb, orbit.color.w * profile * trail * near);
}
