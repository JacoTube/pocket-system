// Planetary rings: physically based single-scattering photometry of a thin particulate layer,
// driven by measured radial optical-depth profiles.
//
// Reflected (lit face):      I/F = ϖ₀P(α)/4 · μ₀/(μ₀+μ) · (1 − e^{−τ(1/μ₀ + 1/μ)})
// Transmitted (unlit face):  I/F = ϖ₀P(α)/4 · μ₀/(μ−μ₀) · (e^{−τ/μ} − e^{−τ/μ₀})
// (Chandrasekhar 1960; Cuzzi et al. 1984). Background attenuation: e^{−τ/μ}.

import bevy_pbr::render::mesh_functions::{get_world_from_local, get_local_from_world, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct Ring {
    sun_local: vec4<f32>,
    planet: vec4<f32>,
    tex: vec4<f32>,
    levels: array<vec4<f32>, 12>,
    arcs: vec4<f32>,
    extent: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> ring: Ring;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var profile: texture_2d<f32>;

const PI: f32 = 3.14159265358979;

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
    let m = get_world_from_local(v.instance_index);
    out.clip = mesh_position_local_to_clip(m, vec4<f32>(v.position, 1.0));
    out.p = v.position;
    out.cam = (get_local_from_world(v.instance_index) * vec4<f32>(view.world_position, 1.0)).xyz;
    return out;
}

fn level_info(k: i32) -> vec2<f32> {
    let v = ring.levels[k / 2];
    if (k % 2 == 0) { return v.xy; }
    return v.zw;
}

/// Linear interpolation inside one mip level of the packed profile.
fn sample_level(r: f32, k: i32) -> vec4<f32> {
    let info = level_info(k);
    let scale = exp2(f32(k));
    let x = (r - ring.tex.x) / (ring.tex.y * scale) - 0.5 * (1.0 - 1.0 / scale) * 0.0;
    let n = info.y;
    if (x < 0.0 || x > n - 1.0) { return vec4<f32>(0.0); }
    let w = i32(ring.tex.z);
    let i0 = i32(floor(x));
    let i1 = min(i0 + 1, i32(n) - 1);
    let f = x - floor(x);
    let row = i32(info.x);
    let a = textureLoad(profile, vec2<i32>(i0 % w, row + i0 / w), 0);
    let b = textureLoad(profile, vec2<i32>(i1 % w, row + i1 / w), 0);
    return mix(a, b, f);
}

/// Filtered profile for a radial pixel footprint `fw` (km).
fn sample_profile(r: f32, fw: f32) -> vec4<f32> {
    let lod = clamp(log2(max(fw / ring.tex.y, 1e-6)), 0.0, ring.tex.w - 1.0);
    let k0 = i32(floor(lod));
    let k1 = min(k0 + 1, i32(ring.tex.w) - 1);
    let a = sample_level(r, k0);
    let b = sample_level(r, k1);
    let t = lod - floor(lod);
    // Interpolate optical depth through transmission, the rest linearly.
    let ta = exp(-a.x);
    let tb = exp(-b.x);
    let tau = -log(max(mix(ta, tb, t), 1e-9));
    return vec4<f32>(tau, mix(a.yzw, b.yzw, t));
}

fn hash11(x: f32) -> f32 {
    return fract(sin(x * 127.1) * 43758.5453);
}

fn noise1(x: f32) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(hash11(i), hash11(i + 1.0), u);
}

/// Henyey–Greenstein phase function, normalised to 4π (P = 1 for isotropic).
fn hg(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cos_theta, 1e-6), 1.5);
}

/// Fraction of the solar disk visible from `p` past the planet (ellipsoid), with penumbra.
fn planet_shadow(p: vec3<f32>, to_sun: vec3<f32>, sun_ang: f32) -> f32 {
    let radii = ring.planet.xyz;
    // In the frame where the planet is a unit sphere.
    let o = p / radii;
    let d = normalize(to_sun / radii);
    let b = dot(o, d);
    if (b > 0.0) { return 1.0; }
    let closest = length(o - d * b);
    // Penumbra width in unit-sphere space ≈ distance · solar angular radius / radius.
    let dist = length(o);
    let pen = max(dist * sun_ang, 1e-4);
    return smoothstep(1.0 - pen, 1.0 + pen, closest);
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let p = vec3<f32>(in.p.xy, 0.0);
    let r = length(p.xy);
    if (r < ring.extent.x || r > ring.extent.y) { discard; }

    // Radial footprint of this pixel (km), for filtering.
    let fw = max(length(vec2<f32>(dpdx(r), dpdy(r))), 1e-3);
    var s = sample_profile(r, fw);
    var tau = s.x;

    // Sub-kilometre structure (unresolved by the 1-km profile) when very close.
    let detail = 1.0 - smoothstep(0.3 * ring.tex.y, 2.0 * ring.tex.y, fw);
    if (detail > 0.0 && tau > 0.0) {
        let n = noise1(r * 3.1) * 0.6 + noise1(r * 11.7) * 0.3 + noise1(r * 37.0) * 0.1;
        tau *= mix(1.0, 0.55 + 0.9 * n, detail);
    }

    // Neptune's Adams arcs: azimuthal clumps over ~40° of longitude.
    if (ring.arcs.x > 0.5 && r > 62850.0 && r < 63000.0) {
        let lon = atan2(p.y, p.x);
        let dl = abs(atan2(sin(lon - ring.arcs.y), cos(lon - ring.arcs.y)));
        let arcs = smoothstep(0.40, 0.30, dl) * (0.6 + 0.4 * cos(dl * 40.0));
        tau += 0.08 * arcs * smoothstep(62890.0, 62920.0, r) * (1.0 - smoothstep(62945.0, 62975.0, r));
    }

    if (tau <= 1e-9) { discard; }

    let sun = ring.sun_local.xyz;
    let to_sun = sun - p;
    let L = normalize(to_sun);
    let V = normalize(in.cam - p);
    let mu0 = max(abs(L.z), 1e-3);
    let mu = max(abs(V.z), 1e-3);
    let same_side = sign(L.z) == sign(V.z);

    // Particle phase function: icy macroscopic particles backscatter (power-law + opposition surge),
    // fine dust scatters strongly forward.
    let cos_scatter = dot(-L, -V) * -1.0; // cos of the scattering angle θ = π − phase
    let cos_phase = dot(L, V);
    let phase = acos(clamp(cos_phase, -1.0, 1.0));
    let macro_phase = 3.2 * exp(-1.15 * phase) + 0.9 * exp(-phase * 40.0);
    let dust_phase = 0.5 * hg(-cos_phase, 0.75) + 0.5 * hg(-cos_phase, 0.985);
    let albedo = s.y;
    let dust = s.w;
    let w_p = albedo * mix(macro_phase, dust_phase * 0.6, dust);

    var i_f = 0.0;
    if (same_side) {
        i_f = w_p / 4.0 * mu0 / (mu0 + mu) * (1.0 - exp(-tau * (1.0 / mu0 + 1.0 / mu)));
    } else {
        let a = exp(-tau / mu);
        let b = exp(-tau / mu0);
        if (abs(mu - mu0) > 1e-3) {
            i_f = w_p / 4.0 * mu0 / (mu - mu0) * (a - b);
        } else {
            i_f = w_p / 4.0 * tau / mu0 * b;
        }
    }

    // Planet shadow on the rings (soft, finite solar disk).
    let sun_ang = ring.sun_local.w / length(to_sun);
    let lit = planet_shadow(p, to_sun, sun_ang);

    let grey = vec3<f32>(0.80, 0.79, 0.78);
    let peach = vec3<f32>(1.0, 0.78, 0.56);
    let color = mix(grey, peach, s.z);

    // Saturnshine: the planet's day side lights the rings faintly (mostly visible on the unlit face).
    let to_planet = normalize(-p);
    let planet_day = max(dot(normalize(sun), to_planet * -1.0) * 0.5 + 0.5, 0.0);
    let shine_solid = (ring.planet.x * ring.planet.x) / max(dot(p, p), 1.0);
    let saturnshine = ring.extent.z * planet_day * shine_solid * 0.25 * albedo * (1.0 - exp(-tau / mu));

    let radiance = color * (i_f * lit + saturnshine) * ring.planet.w;
    let alpha = 1.0 - exp(-tau / mu);
    // Premultiplied: background is attenuated by the ring's transmission.
    return vec4<f32>(radiance, alpha);
}
