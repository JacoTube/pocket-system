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
    procedural: vec4<f32>,     // x: crater density, y: seed, z: roughness, w: solid surface (close-up detail)
    extinction: vec4<f32>,     // rgb: vertical optical depth of the atmosphere (sunlight reddening), a: has atmosphere
    occluders: array<vec4<f32>, 4>, // xyz centre (body-fixed km), w radius (0 = unused)
    planetshine: vec4<f32>,    // xyz direction to the parent (body-fixed), w: intensity
    ring: vec4<f32>,           // x: r0 km, y: dr km (at level 0), z: texture width, w: unused
    ring_level: vec4<f32>,     // x: first row of the level used for shadows, y: number of samples, z: level scale (2^k)
    craters: array<vec4<f32>, 4>,  // xyz unit centre, w final radius km (0 = none)
    crater_a: array<vec4<f32>, 4>, // x age s, y depth km, z rim height km, w transient radius km
    crater_b: array<vec4<f32>, 4>, // x formation time s, y melt glow, z blast speed km/s, w blast max radius km
    crater_c: array<vec4<f32>, 4>, // x fire radius km, y seismic magnitude, z surface gravity km/s², w ray seed
    crater_d: array<vec4<f32>, 4>, // fireball: x radius km, y time of maximum s, z height km
    crater_e: array<vec4<f32>, 4>, // dust: x optical depth of the veil, y, z half-widths in longitude, latitude (rad), w drift (rad)
    crater_f: array<vec4<f32>, 4>, // x regrowth 0-1, y burn scar 0-1, z lights back 0-1, w water depth km (0 = land)
    global_fx: vec4<f32>,          // x re-entry glow, y firestorm, z magma ocean, w emission scale
    climate: vec4<f32>,            // x soot fraction of the dust, y temperature change K, z dead vegetation, w lights
    cloud_shadow: vec4<f32>,       // explosion cloud: xyz centre (km), w radius (0 = none)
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


// ---------------------------------------------------------------- impacts

/// Blackbody colour (Tanner Helland fit), linear RGB, unit peak channel.
fn blackbody(T: f32) -> vec3<f32> {
    let t = T / 100.0;
    var r = 1.0;
    var g = 0.0;
    var b = 1.0;
    if (T > 6600.0) {
        r = clamp(1.292936 * pow(t - 60.0, -0.1332047), 0.0, 1.0);
        g = clamp(1.129891 * pow(t - 60.0, -0.0755148), 0.0, 1.0);
    } else {
        g = clamp(0.3900816 * log(t) - 0.6318414, 0.0, 1.0);
        if (T <= 1900.0) {
            b = 0.0;
        } else {
            b = clamp(0.5432068 * log(t - 10.0) - 1.1962541, 0.0, 1.0);
        }
    }
    return pow(vec3<f32>(r, g, b), vec3<f32>(2.2));
}

/// Thermal glow of a surface at temperature T (K), relative to the exposure.
fn incandescence(T: f32) -> vec3<f32> {
    if (T < 750.0) { return vec3<f32>(0.0); }
    return blackbody(T) * pow(T / 1500.0, 4.0) * body.global_fx.w;
}

/// Crater height profile (km) at normalised radius x = s / R for depth d, rim height hr.
/// Complex craters (shallow) get a flat floor and a central peak.
fn crater_height(x: f32, d: f32, hr: f32, complex: f32) -> f32 {
    if (x < 1.0) {
        let floor_r = mix(0.0, 0.55, complex);
        let k = smoothstep(floor_r, 1.0, x);
        var h = mix(-d, hr, k * k);
        h += complex * d * 0.45 * exp(-(x / 0.11) * (x / 0.11));
        return h;
    }
    // Ejecta blanket thickness falls off as r^-3 (Collins et al. 2005, Eq. 43).
    return hr * pow(x, -3.0) * (1.0 - smoothstep(3.0, 4.0, x));
}

struct ImpactFx {
    albedo_mul: f32,
    albedo_add: vec3<f32>,
    tilt: vec3<f32>,
    emission: vec3<f32>,
    cover: f32,        // fraction of the ground hidden by fresh rock (ejecta, breccia)
    light: vec3<f32>,  // light of the fireballs falling on the ground
    clear: f32,        // fraction of the cloud deck blown away or evaporated
    dark: f32,         // fraction of the city lights destroyed
    flooded: f32,      // sea water over fresh crater floor
};

/// Combined appearance of all impact scars at body-fixed direction `dir`.
fn impact_fx(dir: vec3<f32>, night: f32, water: f32) -> ImpactFx {
    var fx: ImpactFx;
    fx.albedo_mul = 1.0;
    fx.albedo_add = vec3<f32>(0.0);
    fx.tilt = vec3<f32>(0.0);
    fx.emission = vec3<f32>(0.0);
    fx.cover = 0.0;
    fx.clear = 0.0;
    fx.light = vec3<f32>(0.0);
    fx.dark = 0.0;
    fx.flooded = 0.0;
    let R = body.radii.w;
    for (var i = 0; i < 4; i++) {
        let c = body.craters[i];
        let a = body.crater_a[i];
        let b = body.crater_b[i];
        let cc = body.crater_c[i];
        let later = body.crater_f[i];
        let age = a.x;
        if (c.w <= 0.0 || age < 0.0) { continue; }
        let cosang = clamp(dot(dir, c.xyz), -1.0, 1.0);
        // Surface distance from the centre, km (from the chord: acos loses all precision nearby).
        let s = 2.0 * asin(min(0.5 * length(dir - c.xyz), 1.0)) * R;
        let toward = normalize(c.xyz - dir * cosang + vec3<f32>(1e-7, 0.0, 0.0));
        let tf = max(b.x, 1e-3);
        let rf = c.w;
        let rt = a.w;

        // The fireball lights up everything above its horizon.
        let fb = body.crater_d[i];
        if (fb.x > 0.0 && age < fb.y * 60.0) {
            let h = fb.z;
            let d_h = sqrt(2.0 * R * h + h * h);
            let t_f = 7000.0 / pow(1.0 + 3.0 * age / (fb.y * 0.35), 0.3333);
            let d2 = s * s + h * h;
            let power = min(incandescence(t_f), vec3<f32>(30.0)) * (fb.x * fb.x) / d2;
            fx.light += min(power, vec3<f32>(20.0)) * (h / sqrt(d2) * 0.8 + 0.2) * (1.0 - smoothstep(d_h * 0.6, d_h * 1.6, s))
                * smoothstep(0.0, 0.05 * fb.y, age);
        }

        // Air blast front: a pale ring of lofted dust and condensation moving at the shock speed.
        if (b.z > 0.0) {
            // For an airburst the front first has to come down from the burst altitude.
            let reach = b.z * age;
            let rb = sqrt(max(reach * reach - fb.w * fb.w, 0.0));
            if (rb > 0.0 && rb < b.w) {
                // Sharp leading edge, ragged dusty tail behind it.
                let rough = fbm(dir * (R / max(rb * 0.10, 1.0)), 4);
                let front = rb * (1.0 + 0.03 * (rough - 0.47));
                let lead = 1.0 - smoothstep(front - 0.03 * rb, front + 0.01 * rb + 1.0, s);
                let tail = exp(-max(front - s, 0.0) / (0.10 * rb + 3.0));
                fx.albedo_add += vec3<f32>(0.16, 0.15, 0.14) * lead * tail * smoothstep(0.2, 0.75, rough) * (1.0 - rb / b.w);
                // Behind the front: flattened, dust-covered ground.
                fx.albedo_mul *= 1.0 - 0.18 * (1.0 - smoothstep(rb * 0.85, rb, s)) * (1.0 - rb / b.w);
            }
        }
        // The blast and the fire put out the lights for years.
        let ruined = max(cc.x, b.w * 0.3);
        if (ruined > 0.0) {
            fx.dark = max(fx.dark, (1.0 - smoothstep(0.5, 1.0, s / ruined)) * (1.0 - later.z) * smoothstep(0.0, ruined / 0.4 + 1.0, age));
        }
        // Forests blown down, trunks pointing away from the explosion; they need decades to grow back.
        if (b.w > 0.0 && body.maps.w > 0.5 && s < b.w * 0.6) {
            let across = normalize(cross(c.xyz, toward));
            let trunks = vnoise(across * 70.0 + vec3<f32>(cc.w)) * 0.6 + vnoise(dir * (R / max(b.w * 0.03, 0.2))) * 0.4;
            let felled = 1.0 - smoothstep(0.30, 0.52, s / b.w + (fbm(dir * (R / max(b.w * 0.15, 1.0)), 4) - 0.47) * 0.35);
            let passed = smoothstep(s, s + 0.1 * b.w + 0.1, sqrt(max(b.z * age * b.z * age - fb.w * fb.w, 0.0)));
            fx.cover = max(fx.cover, 0.62 * felled * passed * (0.45 + 0.75 * trunks) * later.y * (1.0 - water));
        }
        // Tsunami: long waves at sqrt(g h), a train of crests with foam, fading as they spread out.
        if (later.w > 0.0 && water > 0.1 && age < 1.0e5) {
            let front = rt + sqrt(cc.z * max(later.w, 0.2)) * age;
            let lam = max(rt * 1.1, 14.0);
            let x = (front - s) / lam;
            if (x > -0.6 && x < 5.0) {
                let wob = fbm(dir * (R / max(front * 0.2, 5.0)), 3) - 0.47;
                let height = exp(-0.55 * max(x, 0.0)) * smoothstep(-0.5, 0.2, x) * clamp(pow(8.0 * rt / max(front, rt), 0.6), 0.0, 1.0);
                let wave = sin((x + wob * 0.5) * TAU);
                fx.tilt += toward * cos((x + wob * 0.5) * TAU) * height * 0.5 * water;
                fx.albedo_add += vec3<f32>(0.42, 0.50, 0.54) * height * smoothstep(0.35, 1.0, wave) * water;
            }
        }
        // Seismic surface waves (5 km/s): a travelling ripple in the shading.
        if (cc.y > 0.0) {
            let rs = 5.0 * age;
            let lam = 40.0 + rs * 0.01;
            let env = exp(-((s - rs) / (3.0 * lam)) * ((s - rs) / (3.0 * lam)));
            let amp = clamp((cc.y - 5.0) / 5.0, 0.0, 1.0) * 0.06 * env;
            fx.tilt += toward * amp * sin((s - rs) / lam * TAU);
        }
        // Thermal radiation: scorched ground and wildfires inside the ignition radius.
        if (cc.x > 0.0 && s < cc.x) {
            // Patchy: hills, water and gaps in the vegetation stop the fire here and there.
            let patchy = fbm(dir * (R / max(cc.x * 0.12, 1.0)), 4);
            let burn = 1.0 - smoothstep(0.35, 0.95, s / cc.x + (patchy - 0.47) * 1.2);
            fx.albedo_mul *= 1.0 - 0.62 * burn * smoothstep(0.0, 20.0, age) * later.y * (1.0 - water);
            // Fire fronts: thin winding lines that creep outwards, over a bed of embers.
            let grow = vec3<f32>(0.25 * log(1.0 + age / 600.0));
            let lines = abs(fbm(dir * (R / max(cc.x * 0.07, 0.6)) + grow, 5) - 0.47);
            let broken = smoothstep(0.42, 0.62, fbm(dir * (R / max(cc.x * 0.035, 0.4)) + vec3<f32>(cc.w, 2.3, 7.1), 4));
            let line = (1.0 - smoothstep(0.004, 0.045, lines)) * broken;
            let embers = pow(vnoise(dir * (R / max(cc.x * 0.012, 0.15)) + vec3<f32>(age * 0.002)), 3.0);
            let life = smoothstep(2.0, 40.0, age) * (1.0 - smoothstep(0.6 * 86400.0, 4.0 * 86400.0, age));
            fx.emission += incandescence(1350.0 + 250.0 * embers) * (1.6 * line * (0.35 + embers) + 0.40 * embers * broken) * burn * life
                * mix(0.35, 1.6, night) * (1.0 - water);
        }

        // Clouds vanish behind the blast front and inside the fireball.
        if (b.z > 0.0) {
            let swept = min(b.z * age, max(rt * 5.0, b.w * 0.25));
            fx.clear = max(fx.clear, 1.0 - smoothstep(swept * 0.8, swept, s));
        }

        // Crater radius: the transient cavity grows (r ∝ t^0.4), then collapses to the final crater.
        var cur = rf;
        var forming = 0.0;
        if (age < tf) {
            cur = rt * pow(age / tf, 0.4);
            forming = 1.0;
        } else if (age < 2.0 * tf) {
            cur = mix(rt, rf, smoothstep(tf, 2.0 * tf, age));
        }
        cur = max(cur, 1e-3);
        if (rf < 0.01) { continue; }
        // Ragged outline: scalloped, slumped walls instead of a perfect circle.
        let nq = dir * (R / rf);
        let ragged = (fbm(nq * 2.2 + cc.w, 4) - 0.47) * 0.42;
        let x = max(s / cur + ragged * smoothstep(0.15, 0.9, s / cur), 0.0);

        if (a.y <= 0.0) {
            // Gas giant: a sooty stain in the cloud tops, sheared at the edges.
            // The winds shear it apart over the following years.
            let stain = (1.0 - smoothstep(0.35, 1.0, x + ragged * 1.5)) * (1.0 - smoothstep(1.0e7, 9.0e7, age));
            fx.albedo_mul *= 1.0 - 0.75 * stain * smoothstep(0.0, tf, age);
            continue;
        }

        let is_complex = select(0.0, 1.0, a.y < 0.24 * rf);
        if (x < 5.0) {
            // Slope from a central difference of the profile, plus hummocky relief that dies out away
            // from the rim.
            let dx = 0.02;
            let dh = crater_height(x + dx, a.y, a.z, is_complex) - crater_height(max(x - dx, 0.0), a.y, a.z, is_complex);
            fx.tilt += toward * clamp(dh / (2.0 * dx * cur) * 2.6, -1.0, 1.0);
            let e = 0.05;
            let q = nq * 9.0;
            let h0 = fbm(q, 4);
            let grad = vec3<f32>(fbm(q + vec3<f32>(e, 0.0, 0.0), 4), fbm(q + vec3<f32>(0.0, e, 0.0), 4), fbm(q + vec3<f32>(0.0, 0.0, e), 4)) - h0;
            fx.tilt -= grad / e * 0.03 * (1.0 - smoothstep(1.2, 4.0, x));
        }

        // Azimuth around the crater centre for the rays.
        let e1 = normalize(cross(c.xyz, vec3<f32>(0.31, 0.53, 0.79)));
        let e2 = cross(c.xyz, e1);
        let az = atan2(dot(dir, e2), dot(dir, e1));
        if (x < 1.0) {
            fx.cover = 1.0;
            // Dark melt-coated floor, steep shadowed walls.
            fx.albedo_mul *= mix(0.34, 1.0, smoothstep(0.55, 0.85, x)) * (1.0 - 0.35 * smoothstep(0.78, 0.9, x) * (1.0 - smoothstep(0.92, 1.0, x)));
        } else {
            // Fallout reaches distance s after the 45° ballistic flight time: s = rt + g t² / 2.
            let landed = rt + 0.5 * cc.z * max(age - 0.3 * tf, 0.0) * max(age - 0.3 * tf, 0.0);
            // Ejecta thickness (km), Collins et al. 2005 Eq. 47: D^4 / (112 s^3).
            let te = pow(2.0 * rt, 4.0) / (112.0 * s * s * s);
            let ray_n = vnoise(vec3<f32>(cos(az), sin(az), cc.w) * 9.0) * 0.6 + vnoise(vec3<f32>(cos(az), sin(az), cc.w) * 31.0) * 0.4;
            // Rays concentrate the fallout; the mean follows the thickness law.
            let te_ray = te * exp((ray_n - 0.5 + 0.35 * (fbm(nq * 1.3, 4) - 0.47)) * 7.0 * smoothstep(1.2, 4.0, x));
            // Soil and plants return where the fallout is thin; at sea it sinks within weeks.
            let cov = clamp(log(te_ray / 2e-4) / log(200.0), 0.0, 1.0)
                * (1.0 - later.x * 0.70 * smoothstep(1.8, 4.5, x)) * (1.0 - water * smoothstep(3.0e5, 5.0e6, age))
                // On airless worlds the far fallout churns up and mixes with the soil: the old relief shows through.
                * (1.0 - select(0.0, 0.45, b.z <= 0.0) * smoothstep(1.5, 4.0, x));
            fx.cover = max(fx.cover, cov * (1.0 - smoothstep(landed * 0.8, landed, s)));
            // The rim itself is overturned rock from the start.
            fx.cover = max(fx.cover, 1.0 - smoothstep(1.15, 1.6, x));
            fx.albedo_mul *= 1.0 + 0.45 * (1.0 - smoothstep(1.0, 1.7, x));
        }

        // The sea pours back into the crater, muddy for years.
        if (later.w > 0.0) {
            let back = smoothstep(3.0, 14.0, age / tf) * (1.0 - smoothstep(0.85, 1.25, x - 0.25 * smoothstep(0.02, 0.5, later.w)));
            fx.flooded = max(fx.flooded, back);
        }

        else if (later.x > 0.3 && rf > 1.0 && is_complex > 0.5) {
            // Rain collects in the moat between the central uplift and the walls, like at Manicouagan.
            let moat = smoothstep(0.42, 0.50, x) * (1.0 - smoothstep(0.66, 0.74, x));
            fx.flooded = max(fx.flooded, moat * smoothstep(0.3, 0.7, later.x));
        }

        // Incandescence: the growing cavity glows white-hot; afterwards the melt sheet cools and a
        // dark crust forms, leaving glowing cracks.
        if (x < 1.3) {
            let mottle = fbm(nq * 5.0 + vec3<f32>(age / tf * 0.15), 5);
            let edge = 1.0 - smoothstep(0.55, 1.0, x);
            var T = 0.0;
            if (forming > 0.5) {
                T = (4200.0 - 1400.0 * age / tf) * (0.55 + 0.75 * mottle) * mix(0.55, 1.0, edge);
            } else {
                let t_cool = 900.0 * max(rf / 10.0, 1.0);
                let dtc = age - tf;
                T = (2700.0 * b.y / sqrt(1.0 + dtc / t_cool)) * (0.5 + 0.85 * mottle) * mix(0.45, 1.0, edge);
                // Crust plates separated by glowing cracks.
                let plates = abs(fbm(nq * 7.0 + cc.w, 5) - 0.47);
                let cracks = 1.0 - smoothstep(0.0, 0.05, plates);
                T *= mix(1.0, 0.42 + 0.5 * cracks, smoothstep(0.0, t_cool * 0.6, dtc));
            }
            // Only the melt pooled on the floor stays hot; the rim shows scattered hot debris.
            fx.emission += incandescence(T) * (1.0 - smoothstep(0.8, 1.25, x + ragged)) * (1.0 - 0.97 * fx.flooded);
        }
    }
    return fx;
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

    // ---- close-up detail finer than the maps: faint natural mottling, faded out before it aliases
    if (body.procedural.w > 0.5) {
        let px_km = max(length(fwidth(p)), 1e-6);
        var detail = 0.0;
        var scale = 4.0;
        var weight = 0.5;
        for (var i = 0; i < 5; i++) {
            detail += (vnoise(p / scale) - 0.5) * weight * (1.0 - smoothstep(0.12, 0.35, px_km / scale));
            scale *= 0.42;
            weight *= 0.85;
        }
        albedo *= 1.0 + 0.45 * detail;
    }

    // ---- normal map (tangent space: x east, y north)
    if (body.maps2.x > 0.5) {
        let tn = sample_equirect(normal_tex, normal_smp, uv).xyz * 2.0 - 1.0;
        let east = normalize(vec3<f32>(-dir.y, dir.x, 0.0) + vec3<f32>(1e-6, 0.0, 0.0));
        let north = cross(n, east);
        n = normalize(east * tn.x * 0.6 + north * tn.y * 0.6 + n * tn.z);
    }

    var water = 0.0;
    if (body.maps.w > 0.5) { water = sample_equirect(spec_tex, spec_smp, uv).r; }

    // ---- impact winter: dead vegetation, snow, sea ice
    let climate = body.climate;
    if (climate.z > 0.002) {
        let lum = dot(albedo, vec3<f32>(0.3, 0.55, 0.15));
        let green = smoothstep(-0.01, 0.05, albedo.g - 0.5 * (albedo.r + albedo.b) + 0.01);
        let patchy = smoothstep(0.0, 1.0, climate.z * 1.6 - 0.6 * fbm(dir * 60.0, 4));
        let bare = mix(vec3<f32>(0.115, 0.078, 0.050), vec3<f32>(1.1, 0.86, 0.60) * lum, 0.55);
        albedo = mix(albedo, bare, patchy * (0.35 + 0.65 * green) * (1.0 - water) * (1.0 - smoothstep(0.35, 0.6, lum)));
    }
    var frozen = 0.0;
    if (climate.y < -0.4) {
        let relief = fbm(dir * 24.0, 5);
        // Zonal mean temperature with a jagged snow line; highlands turn white first.
        let t_here = 27.0 - 47.0 * dir.z * dir.z + climate.y * (0.75 + 0.5 * abs(dir.z)) + (relief - 0.47) * 26.0;
        let onset = smoothstep(-0.4, -3.0, climate.y);
        let snow = smoothstep(1.5, -5.0, t_here) * onset * (1.0 - water);
        let floes = smoothstep(0.02, 0.10, abs(fbm(dir * 90.0, 4) - 0.47));
        let ice = smoothstep(-7.0, -14.0, t_here) * onset * water * mix(0.55, 1.0, floes);
        frozen = ice;
        albedo = mix(albedo, vec3<f32>(0.80, 0.84, 0.88), snow * 0.94);
        albedo = mix(albedo, vec3<f32>(0.62, 0.70, 0.76), ice * 0.9);
    }

    // ---- impact scars
    let night_side = smoothstep(0.05, -0.1, dot(normalize(in.n), L));
    let ifx = impact_fx(dir, night_side, water);
    let tilt_t = ifx.tilt - dir * dot(ifx.tilt, dir);
    n = normalize(n + tilt_t);
    // Fresh pulverised rock hides soil, vegetation and water alike.
    let rock = vec3<f32>(0.30, 0.26, 0.22) * (0.75 + 0.5 * vnoise(dir * 900.0));
    albedo = mix(albedo, rock, ifx.cover) * ifx.albedo_mul + ifx.albedo_add;
    // Turbid sea water, clearing to a pale lagoon over the fresh rim.
    albedo = mix(albedo, mix(vec3<f32>(0.085, 0.095, 0.080), vec3<f32>(0.03, 0.09, 0.11), vnoise(dir * 500.0)), ifx.flooded * 0.92);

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

    // The explosion cloud blocks the Sun.
    if (body.cloud_shadow.w > 0.0) {
        let to = body.cloud_shadow.xyz - p;
        let along = dot(to, L);
        if (along > 0.0) {
            let miss = length(to - L * along) / body.cloud_shadow.w;
            shadow *= 1.0 - 0.8 * (1.0 - smoothstep(0.55, 1.15, miss + 0.35 * (vnoise(p / (body.cloud_shadow.w * 0.35)) - 0.5)));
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
            let cov = smoothstep(0.1, 0.9, dot(c.rgb, vec3<f32>(0.333))) * (1.0 - ifx.clear);
            let shadow_uv = equirect_uv(p - L * 12.0);
            let sh = smoothstep(0.1, 0.9, dot(sample_equirect(cloud_tex, cloud_smp, vec2<f32>(fract(shadow_uv.x - drift), shadow_uv.y)).rgb, vec3<f32>(0.333)));
            color *= 1.0 - 0.55 * sh * (1.0 - ifx.clear);
            let cloud_refl = max(dot(normalize(in.n), L), 0.0) / PI;
            color = mix(color, vec3<f32>(0.95) * cloud_refl * irradiance * sun_color, cov);
        } else if (body.maps2.w < 0.5) {
            // Venus (clouds shown): the cloud deck is the visible surface.
            color = c.rgb * body.tint.rgb * body.light.w * refl * irradiance * sun_color;
        }
    }

    // ---- ocean glint
    if (body.maps.w > 0.5 && body.maps2.w > 0.5) {
        let wet = water * (1.0 - ifx.cover * (1.0 - ifx.flooded)) * (1.0 - frozen);
        let h = normalize(L + V);
        let nh = max(dot(normalize(in.n), h), 0.0);
        let rough = 0.12;
        let a2 = rough * rough;
        let d = a2 / (PI * pow(nh * nh * (a2 - 1.0) + 1.0, 2.0));
        let f = 0.02 + 0.98 * pow(1.0 - max(dot(h, V), 0.0), 5.0);
        color += wet * d * f * 0.25 * max(geo_mu0, 0.0) * irradiance * sun_color;
    }

    // ---- night side: city lights
    if (body.maps.y > 0.5) {
        let night = sample_equirect(night_tex, night_smp, uv).rgb;
        let dark = smoothstep(0.05, -0.15, geo_mu0);
        color += night * night * body.light.z * dark * (1.0 - ifx.cover) * (1.0 - ifx.dark) * climate.w;
    }

    // ---- planetshine and ambient
    let ps = body.planetshine;
    if (ps.w > 0.0) {
        color += albedo * body.light.w * max(dot(n, ps.xyz), 0.0) / PI * ps.w;
    }
    color += albedo * body.light.y;

    // ---- dust veil: carried around the globe by the winds, then over the poles
    var tau = 0.0;
    for (var i = 0; i < 4; i++) {
        let v = body.crater_e[i];
        if (v.x <= 0.002) { continue; }
        let c = body.craters[i];
        // Filaments: the plume is stretched along the latitude circles and folded by the eddies.
        // While the plume is small, so are its eddies.
        let fine = clamp(0.6 / v.y, 1.0, 12.0);
        let q = vec3<f32>(dir.xy * 3.0, dir.z * 9.0) * fine + c.w;
        let eddies = vec2<f32>(fbm(q, 4), fbm(q + vec3<f32>(5.3, 1.7, 9.1), 4)) - 0.47;
        let lat = asin(clamp(dir.z, -1.0, 1.0)) + eddies.x * min(0.55, v.z * 1.6);
        let lat0 = asin(clamp(c.z, -1.0, 1.0));
        // Winds blow faster at some latitudes than others.
        var dlon = atan2(dir.y, dir.x) - atan2(c.y, c.x) - v.w * (0.7 + 0.6 * cos(4.0 * (lat - lat0))) + eddies.y * min(1.2, v.y * 1.5);
        dlon -= TAU * round(dlon / TAU);
        let x = dlon * mix(cos(lat0), 1.0, smoothstep(0.3, 2.0, v.y)) / v.y;
        let y = (lat - lat0) / v.z;
        let streaks = 0.45 + 1.15 * smoothstep(0.22, 0.72, fbm(vec3<f32>(dir.xy * 5.0, dir.z * 21.0) * fine + eddies.xyx * 3.0, 5));
        tau += v.x * exp(-(x * x + y * y)) * mix(streaks, 1.0, smoothstep(4.0, 40.0, v.x));
    }
    if (tau > 0.003) {
        let through = 1.0 / (1.0 + 0.2 * tau);
        let cover = 1.0 - exp(-0.35 * tau);
        let dust = mix(vec3<f32>(0.235, 0.165, 0.105), vec3<f32>(0.050, 0.042, 0.036), climate.x);
        let day = max(geo_mu0 + 0.12, 0.0) / 1.12;
        let folds = fbm(dir * 2.5 + vec3<f32>(4.4), 4) - 0.47;
        let structure = 0.45 + 1.15 * fbm(vec3<f32>(dir.xy * 4.0, dir.z * 15.0) + folds * 3.5, 5);
        let veil = dust * structure * day * body.light.x / PI * sqrt(sun_color);
        color = mix(color * through, veil, cover);
    }

    // ---- global consequences of giant impacts
    // They spread around the globe from the impact: rock vapour and hot ejecta at orbital speeds.
    var gfx = body.global_fx;
    if (gfx.x + gfx.y + gfx.z > 0.0) {
        var veil = 0.0;
        var melt = 0.0;
        for (var i = 0; i < 4; i++) {
            let c = body.craters[i];
            let age = body.crater_a[i].x;
            if (c.w <= 0.0 || age <= 0.0) { continue; }
            let s = 2.0 * asin(min(0.5 * length(dir - c.xyz), 1.0)) * body.radii.w + (fbm(dir * 7.0, 4) - 0.47) * 0.25 * body.radii.w;
            let front = body.crater_a[i].w * 2.0 + 5.0 * age;
            veil = max(veil, 1.0 - smoothstep(front * 0.5, front, s));
            let hot = front + 25.0 * age;
            melt = max(melt, 1.0 - smoothstep(hot * 0.5, hot, s));
        }
        gfx = vec4<f32>(gfx.xy * veil, gfx.z * melt, gfx.w);
    }
    if (gfx.x > 0.0) {
        // Ejecta falling back all over the world: the sky itself glows, dotted with shooting stars.
        let drift = vec3<f32>(9.4) + body.crater_a[0].x * 1e-4;
        let sheets = smoothstep(0.30, 0.68, fbm(dir * 26.0 + drift + 2.0 * fbm(dir * 9.0 - drift, 4), 6));
        let sparks = pow(vnoise(dir * 1500.0 + vec3<f32>(body.crater_a[0].x * 0.05)), 14.0);
        color *= 1.0 - 0.6 * gfx.x;
        color += incandescence(1250.0 + 450.0 * sheets) * gfx.x * (0.5 + 2.6 * sheets + 9.0 * sparks);
    }
    if (gfx.y > 0.0) {
        // Global firestorm from re-entering ejecta: patchy orange glow on the land.
        let region = smoothstep(0.35, 0.6, fbm(dir * 12.0 + vec3<f32>(3.1), 4));
        let f = region * smoothstep(0.52, 0.72, fbm(dir * 170.0 + vec3<f32>(1.7), 5));
        color += incandescence(1250.0 + 400.0 * f) * f * mix(0.6, 2.6, smoothstep(0.1, -0.1, geo_mu0)) * (1.0 - water) * gfx.y;
    }
    if (gfx.z > 0.0) {
        // Magma ocean: the whole surface molten, a thin crust breaking into glowing plates.
        let nn = fbm(dir * 9.0 + vec3<f32>(7.7), 4);
        let cracks = 1.0 - smoothstep(0.0, 0.06, abs(nn - 0.5));
        let T = mix(1400.0, 2100.0, cracks);
        color = mix(color, color * 0.25, gfx.z) + incandescence(T) * gfx.z * mix(0.25, 1.0, cracks);
    }
    color += ifx.emission + (albedo + vec3<f32>(0.02)) * ifx.light;

    return vec4<f32>(color, 1.0);
}
