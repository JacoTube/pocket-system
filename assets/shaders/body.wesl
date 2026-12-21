// Surface shader for planets, moons, dwarf planets and small bodies.
//
// All lighting is evaluated in BODY-FIXED coordinates (km, +Z = north pole, +X = prime meridian):
// the material uniform carries the Sun and the shadow casters in that frame, so it only changes
// when simulated time changes, and precision is independent of the camera's heliocentric position.

import bevy_pbr::render::mesh_functions::{get_world_from_local, get_local_from_world, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct Body {
    sun_local: vec4<f32>,      // xyz: Sun centre relative to body centre (body-fixed, km); w: solar radius (km)
    radii: vec4<f32>,          // xyz: semi-axes (km); w: mean radius
    light: vec4<f32>,          // x: solar irradiance factor (exposure-scaled), y: ambient, z: night-light gain, w: albedo gain
    photometry: vec4<f32>,     // x: model (0 lunar-lambert, 1 lambert, 2 minnaert), y: minnaert k, z: time (days), w: cloud drift
    maps: vec4<f32>,           // 1/0 flags: color, night, clouds, specular
    maps2: vec4<f32>,          // x: normal map, y: procedural, z: has rings, w: show surface under clouds (Venus radar)
    tint: vec4<f32>,           // rgb tint, a: procedural contrast
    procedural: vec4<f32>,     // x: crater density, y: seed, z: roughness, w: unused
    extinction: vec4<f32>,     // rgb: vertical optical depth of the atmosphere (sunlight reddening), a: has atmosphere
    occluders: array<vec4<f32>, 4>, // xyz centre (body-fixed km), w radius (0 = unused)
    planetshine: vec4<f32>,    // xyz direction to the parent (body-fixed), w: intensity
    ring: vec4<f32>,           // x: r0 km, y: dr km (at level 0), z: texture width, w: unused
    ring_level: vec4<f32>,     // x: first row of the level used for shadows, y: number of samples, z: level scale (2^k)
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> body: Body;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var color_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var color_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var night_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var night_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var cloud_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var cloud_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var spec_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var spec_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var normal_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var normal_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var ring_tex: texture_2d<f32>;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    // Body-fixed position in km.
    @location(0) p: vec3<f32>,
    // Body-fixed geometric normal.
    @location(1) n: vec3<f32>,
    // Camera position, body-fixed km (constant over the mesh).
    @location(2) cam: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let world_from_local = get_world_from_local(v.instance_index);
    out.clip = mesh_position_local_to_clip(world_from_local, vec4<f32>(v.position, 1.0));
    let r = body.radii.xyz;
    out.p = v.position * r;
    // Normals transform with the inverse scale.
    out.n = normalize(v.normal / r);
    let local_from_world = get_local_from_world(v.instance_index);
    out.cam = (local_from_world * vec4<f32>(view.world_position, 1.0)).xyz * r;
    return out;
}

// ---------------------------------------------------------------- noise

fn hash3(p: vec3<f32>) -> vec3<f32> {
    var q = vec3<f32>(dot(p, vec3<f32>(127.1, 311.7, 74.7)), dot(p, vec3<f32>(269.5, 183.3, 246.1)), dot(p, vec3<f32>(113.5, 271.9, 124.6)));
    return fract(sin(q) * 43758.5453123);
}

fn hash1(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash1(i);
    let b = hash1(i + vec3<f32>(1.0, 0.0, 0.0));
    let c = hash1(i + vec3<f32>(0.0, 1.0, 0.0));
    let d = hash1(i + vec3<f32>(1.0, 1.0, 0.0));
    let e = hash1(i + vec3<f32>(0.0, 0.0, 1.0));
    let f1 = hash1(i + vec3<f32>(1.0, 0.0, 1.0));
    let g = hash1(i + vec3<f32>(0.0, 1.0, 1.0));
    let h = hash1(i + vec3<f32>(1.0, 1.0, 1.0));
    return mix(mix(mix(a, b, u.x), mix(c, d, u.x), u.y), mix(mix(e, f1, u.x), mix(g, h, u.x), u.y), u.z);
}

fn fbm(p: vec3<f32>, octaves: i32) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < octaves; i++) {
        s += a * vnoise(q);
        q = q * 2.03 + vec3<f32>(1.7, 9.2, 3.1);
        a *= 0.5;
    }
    return s;
}

/// Procedural craters on a unit sphere: returns (albedo modulation, slope vector in tangent space).
/// Craters are Worley cells; each cell holds one crater with random radius.
fn craters(dir: vec3<f32>, scale: f32, seed: f32) -> vec4<f32> {
    let p = dir * scale + seed;
    let ip = floor(p);
    var albedo = 0.0;
    var grad = vec3<f32>(0.0);
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            for (var z = -1; z <= 1; z++) {
                let cell = ip + vec3<f32>(f32(x), f32(y), f32(z));
                let h = hash3(cell);
                if (h.z > 0.55) { continue; }
                let c = cell + h;
                let d = p - c;
                let r = 0.18 + 0.32 * h.x * h.x;
                let dist = length(d) / r;
                if (dist < 1.25) {
                    // Bowl with a raised rim: height profile h(d) = d² − 1 inside, rim bump outside.
                    var slope = 0.0;
                    if (dist < 1.0) {
                        slope = 2.0 * dist;
                        albedo -= 0.12 * (1.0 - dist);
                    } else {
                        slope = -6.0 * (dist - 1.0) * (1.25 - dist) * 4.0;
                        albedo += 0.10 * (1.25 - dist);
                    }
                    grad += normalize(d + 1e-6) * slope * 0.35;
                }
            }
        }
    }
    return vec4<f32>(albedo, grad);
}

// ---------------------------------------------------------------- helpers

fn equirect_uv(p: vec3<f32>) -> vec2<f32> {
    let lon = atan2(p.y, p.x);
    let lat = asin(clamp(p.z / length(p), -1.0, 1.0));
    return vec2<f32>(lon / TAU + 0.5, 0.5 - lat / PI);
}

/// Seam-free sampling of an equirectangular map: pick the u derivative from the
/// parameterisation without a discontinuity at this pixel.
fn sample_equirect(t: texture_2d<f32>, s: sampler, uv: vec2<f32>) -> vec4<f32> {
    let u2 = fract(uv.x + 0.5);
    var dx = vec2<f32>(dpdx(uv.x), dpdx(uv.y));
    var dy = vec2<f32>(dpdy(uv.x), dpdy(uv.y));
    let dx2 = dpdx(u2);
    let dy2 = dpdy(u2);
    if (abs(dx2) + abs(dy2) < abs(dx.x) + abs(dy.x)) {
        dx.x = dx2;
        dy.x = dy2;
    }
    return textureSampleGrad(t, s, uv, dx, dy);
}

/// Fraction of the solar disk visible past a spherical occluder.
fn eclipse(p: vec3<f32>, sun: vec3<f32>, sun_r: f32, occ: vec4<f32>) -> f32 {
    if (occ.w <= 0.0) { return 1.0; }
    let to_sun = sun - p;
    let to_occ = occ.xyz - p;
    let ds = length(to_sun);
    let doc = length(to_occ);
    if (doc >= ds || dot(to_sun, to_occ) <= 0.0) { return 1.0; }
    let a_s = asin(clamp(sun_r / ds, 0.0, 1.0));
    let a_o = asin(clamp(occ.w / doc, 0.0, 1.0));
    let sep = acos(clamp(dot(to_sun / ds, to_occ / doc), -1.0, 1.0));
    let full = 1.0 - min(a_o * a_o / (a_s * a_s), 1.0);
    return mix(full, 1.0, smoothstep(abs(a_o - a_s), a_o + a_s, sep));
}

/// Optical depth of the ring plane at radius r (km), from the packed mip level used for shadows.
fn ring_tau(r: f32) -> f32 {
    let dr = body.ring.y * body.ring_level.z;
    let x = (r - body.ring.x) / dr;
    let n = body.ring_level.y;
    if (x < 0.0 || x > n - 1.0) { return 0.0; }
    let w = i32(body.ring.z);
    let i0 = i32(floor(x));
    let f = x - floor(x);
    let i1 = min(i0 + 1, i32(n) - 1);
    let row = i32(body.ring_level.x);
    let a = textureLoad(ring_tex, vec2<i32>(i0 % w, row + i0 / w), 0).r;
    let b = textureLoad(ring_tex, vec2<i32>(i1 % w, row + i1 / w), 0).r;
    return mix(a, b, f);
}

fn lunar_lambert(mu0: f32, mu: f32, phase_deg: f32) -> f32 {
    // McEwen (1991) phase dependence of the limb-darkening parameter.
    let a = phase_deg;
    let l = clamp(1.0 - 0.019 * a + 2.42e-4 * a * a - 1.46e-6 * a * a * a, 0.0, 1.0);
    return 2.0 * l * mu0 / (mu0 + mu + 1e-4) + (1.0 - l) * mu0;
}

// ---------------------------------------------------------------- fragment

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let p = in.p;
    let dir = normalize(p);
    var n = normalize(in.n);
    let sun = body.sun_local.xyz;
    let L = normalize(sun - p);
    let V = normalize(in.cam - p);

    // ---- surface albedo
    var albedo = body.tint.rgb;
    let uv = equirect_uv(p);
    if (body.maps.x > 0.5 && body.maps2.w > 0.5) {
        albedo = sample_equirect(color_tex, color_smp, uv).rgb * body.tint.rgb;
    }
    if (body.maps2.y > 0.5) {
        // Procedural regolith: large-scale albedo patches + craters.
        let contrast = body.tint.a;
        let seed = body.procedural.y;
        let patches = fbm(dir * 3.0 + seed, 5);
        let fine = fbm(dir * 40.0 + seed * 1.7, 4);
        var a = 1.0 + contrast * (patches - 0.5) * 1.6 + 0.12 * (fine - 0.5);
        var grad = vec3<f32>(0.0);
        if (body.procedural.x > 0.0) {
            let c1 = craters(dir, 6.0 * body.procedural.x, seed);
            let c2 = craters(dir, 19.0 * body.procedural.x, seed + 17.0);
            let c3 = craters(dir, 61.0 * body.procedural.x, seed + 41.0);
            a += c1.x + 0.7 * c2.x + 0.4 * c3.x;
            grad = c1.yzw + 0.8 * c2.yzw + 0.6 * c3.yzw;
        }
        albedo = body.tint.rgb * max(a, 0.05);
        // Tilt the normal by the crater slopes (tangential component only).
        let g = grad - dir * dot(grad, dir);
        n = normalize(n - g * 0.6);
    }

    // ---- normal map (tangent space: x east, y north)
    if (body.maps2.x > 0.5) {
        let tn = sample_equirect(normal_tex, normal_smp, uv).xyz * 2.0 - 1.0;
        let east = normalize(vec3<f32>(-dir.y, dir.x, 0.0) + vec3<f32>(1e-6, 0.0, 0.0));
        let north = cross(n, east);
        n = normalize(east * tn.x * 0.6 + north * tn.y * 0.6 + n * tn.z);
    }

    let geo_mu0 = dot(normalize(in.n), L);
    let mu0 = max(dot(n, L), 0.0);
    let mu = max(dot(n, V), 0.0);

    // ---- shadows from other bodies and from the rings
    var shadow = 1.0;
    for (var i = 0; i < 4; i++) {
        shadow *= eclipse(p, sun, body.sun_local.w, body.occluders[i]);
    }
    if (body.maps2.z > 0.5 && abs(L.z) > 1e-4) {
        let t = -p.z / L.z;
        if (t > 0.0) {
            let hit = p + L * t;
            let tau = ring_tau(length(hit.xy));
            shadow *= exp(-tau / abs(L.z));
        }
    }

    // ---- sunlight reddening through the atmosphere
    var sun_color = vec3<f32>(1.0);
    if (body.extinction.a > 0.5) {
        let m = 1.0 / max(geo_mu0 + 0.15, 0.02);
        sun_color = exp(-body.extinction.rgb * min(m, 40.0));
    }

    // ---- reflectance
    let phase = degrees(acos(clamp(dot(L, V), -1.0, 1.0)));
    var refl = 0.0;
    let model = body.photometry.x;
    if (model < 0.5) {
        refl = lunar_lambert(mu0, mu, phase) / PI;
    } else if (model < 1.5) {
        refl = mu0 / PI;
    } else {
        let k = body.photometry.y;
        refl = pow(mu0, k) * pow(max(mu, 0.05), k - 1.0) / PI;
    }
    let irradiance = body.light.x * shadow;
    var color = albedo * body.light.w * refl * irradiance * sun_color;

    // ---- clouds (Earth: over the surface with shadows; Venus: the cloud deck itself)
    if (body.maps.z > 0.5) {
        let drift = body.photometry.z * body.photometry.w;
        let cuv = vec2<f32>(fract(uv.x - drift), uv.y);
        let c = sample_equirect(cloud_tex, cloud_smp, cuv);
        if (body.maps2.w > 0.5 && body.maps.x > 0.5 && body.maps.y > 0.5) {
            // Earth: cloud coverage from luminance, shadow cast toward the anti-sun direction.
            let cov = smoothstep(0.1, 0.9, dot(c.rgb, vec3<f32>(0.333)));
            let shadow_uv = equirect_uv(p - L * 12.0);
            let sh = smoothstep(0.1, 0.9, dot(sample_equirect(cloud_tex, cloud_smp, vec2<f32>(fract(shadow_uv.x - drift), shadow_uv.y)).rgb, vec3<f32>(0.333)));
            color *= 1.0 - 0.55 * sh;
            let cloud_refl = max(dot(normalize(in.n), L), 0.0) / PI;
            color = mix(color, vec3<f32>(0.95) * cloud_refl * irradiance * sun_color, cov);
        } else if (body.maps2.w < 0.5) {
            // Venus (clouds shown): the cloud deck is the visible surface.
            color = c.rgb * body.tint.rgb * body.light.w * refl * irradiance * sun_color;
        }
    }

    // ---- ocean glint
    if (body.maps.w > 0.5 && body.maps2.w > 0.5) {
        let water = sample_equirect(spec_tex, spec_smp, uv).r;
        let h = normalize(L + V);
        let nh = max(dot(normalize(in.n), h), 0.0);
        let rough = 0.12;
        let a2 = rough * rough;
        let d = a2 / (PI * pow(nh * nh * (a2 - 1.0) + 1.0, 2.0));
        let f = 0.02 + 0.98 * pow(1.0 - max(dot(h, V), 0.0), 5.0);
        color += water * d * f * 0.25 * max(geo_mu0, 0.0) * irradiance * sun_color;
    }

    // ---- night side: city lights
    if (body.maps.y > 0.5) {
        let night = sample_equirect(night_tex, night_smp, uv).rgb;
        let dark = smoothstep(0.05, -0.15, geo_mu0);
        color += night * night * body.light.z * dark;
    }

    // ---- planetshine and ambient
    let ps = body.planetshine;
    if (ps.w > 0.0) {
        color += albedo * body.light.w * max(dot(n, ps.xyz), 0.0) / PI * ps.w;
    }
    color += albedo * body.light.y;

    return vec4<f32>(color, 1.0);
}
