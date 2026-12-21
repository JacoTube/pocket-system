// Solar photosphere: map texture, wavelength-dependent limb darkening and animated granulation.

import bevy_pbr::render::mesh_functions::{get_world_from_local, get_local_from_world, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct Sun {
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sun: Sun;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smp: sampler;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) p: vec3<f32>,
    @location(1) cam: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    out.clip = mesh_position_local_to_clip(get_world_from_local(v.instance_index), vec4<f32>(v.position, 1.0));
    out.p = v.position;
    out.cam = (get_local_from_world(v.instance_index) * vec4<f32>(view.world_position, 1.0)).xyz;
    return out;
}

fn hash1(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash1(i), hash1(i + vec3<f32>(1.0, 0.0, 0.0)), u.x), mix(hash1(i + vec3<f32>(0.0, 1.0, 0.0)), hash1(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y),
        mix(mix(hash1(i + vec3<f32>(0.0, 0.0, 1.0)), hash1(i + vec3<f32>(1.0, 0.0, 1.0)), u.x), mix(hash1(i + vec3<f32>(0.0, 1.0, 1.0)), hash1(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y),
        u.z);
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let dir = normalize(in.p);
    let V = normalize(in.cam - in.p);
    let mu = clamp(dot(dir, V), 0.0, 1.0);

    let lon = atan2(dir.y, dir.x);
    let lat = asin(clamp(dir.z, -1.0, 1.0));
    let uv = vec2<f32>(lon / TAU + 0.5, 0.5 - lat / PI);
    let map = textureSampleLevel(tex, smp, uv, 0.0).rgb;
    let map_l = dot(map, vec3<f32>(0.2126, 0.7152, 0.0722));

    // Granulation: cells ~1000 km (≈ 1/700 of the radius), evolving over ~10 minutes.
    let t = sun.params.y * 144.0;
    let g = vnoise(dir * 350.0 + vec3<f32>(t * 0.13, 0.0, t * 0.07)) * 0.6 + vnoise(dir * 900.0 - vec3<f32>(0.0, t * 0.2, 0.0)) * 0.4;
    let gran = 0.88 + 0.24 * g;

    // Limb darkening I(μ)/I(1) = 1 − u (1 − μ) − v (1 − μ)², per channel (Neckel & Labs 1994, approx.).
    let x = 1.0 - mu;
    let ld = vec3<f32>(1.0) - vec3<f32>(0.42, 0.56, 0.68) * x - vec3<f32>(0.24, 0.20, 0.14) * x * x;

    // The map provides sunspots and faculae; normalise it so the mean is ~1.
    let detail = mix(1.0, clamp(map_l / 0.62, 0.15, 1.6), 0.35);
    // Warm white at close range (photosphere ~5772 K seen through bloom/tonemapping).
    let base = vec3<f32>(1.0, 0.86, 0.66);
    let c = base * ld * gran * detail * sun.params.x;
    return vec4<f32>(c, 1.0);
}
