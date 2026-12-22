// Explosion cloud: a ray-marched volume in a frame at the impact point (x east, y north, z up, km).
// The CPU gives its shape at the current time (cap, stem, ground surge, ejecta crown); noise turns the
// smooth shape into rolling billows, lit by the Sun with self-shadowing and by the fire inside.
// The air shock is a thin dome found analytically. Output is premultiplied.

import bevy_pbr::render::mesh_view_bindings::view;

struct Cloud {
    cam: vec4<f32>,    // xyz camera, w planet radius
    east: vec4<f32>,   // local axes in render space; w: bounding sphere centre (x, y, z)
    north: vec4<f32>,
    up: vec4<f32>,
    sun: vec4<f32>,    // xyz direction to the Sun, w irradiance
    bounds: vec4<f32>, // x radius of everything, y radius of the cloud, z emission scale, w seed
    cap: vec4<f32>,    // x height, y disc radius, z thickness radius, w flattening
    stem: vec4<f32>,   // x stem radius, y stem strength, z surge radius, w surge height
    crown: vec4<f32>,  // x base radius, y height, z thickness, w opacity
    gas: vec4<f32>,    // x length scale, y rolling angle, z density, w temperature K
    shock: vec4<f32>,  // x radius, y strength, z burst height, w real time s
    smoke: vec4<f32>,  // rgb albedo, w lightning rate
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: Cloud;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var noise_tex: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var noise_smp: sampler;

const PI: f32 = 3.14159265;
const MAX_STEPS: i32 = 110;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ray: vec3<f32>, // render space, not normalised
};

@vertex
fn vertex(@location(0) position: vec3<f32>) -> VOut {
    var out: VOut;
    let center_l = vec3<f32>(u.east.w, u.north.w, u.up.w) - u.cam.xyz;
    let center = u.east.xyz * center_l.x + u.north.xyz * center_l.y + u.up.xyz * center_l.z;
    let dist = length(center);
    let radius = u.bounds.x;
    let near = view.clip_from_view[3][2];
    if (dist < radius * 1.05) {
        // Inside the bounding sphere: cover the screen.
        let forward = -normalize(view.world_from_view[2].xyz);
        let right = normalize(view.world_from_view[0].xyz) / view.clip_from_view[0][0];
        let top = normalize(view.world_from_view[1].xyz) / view.clip_from_view[1][1];
        out.ray = forward + right * position.x + top * position.y;
        out.clip = vec4<f32>(position.xy, 0.9999, 1.0);
        return out;
    }
    // A square facing the camera around the silhouette of the sphere, at the depth of its near side.
    let w = center / dist;
    let r = normalize(cross(view.world_from_view[1].xyz, w));
    let t = cross(w, r);
    let half = radius * dist / sqrt(dist * dist - radius * radius);
    out.ray = center + (r * position.x + t * position.y) * half;
    out.clip = view.clip_from_world * vec4<f32>(out.ray, 1.0);
    out.clip.z = min(near / max(dist - radius, near), 0.9999) * out.clip.w;
    return out;
}

fn blackbody(T: f32) -> vec3<f32> {
    let t = max(T, 500.0) / 100.0;
    let r = select(1.0, clamp(1.292936 * pow(t - 60.0, -0.1332047), 0.0, 1.0), t > 66.0);
    let g = select(clamp(0.3900816 * log(t) - 0.6318414, 0.0, 1.0), clamp(1.129891 * pow(t - 60.0, -0.0755148), 0.0, 1.0), t > 66.0);
    let b = select(clamp(0.5432068 * log(max(t - 10.0, 0.01)) - 1.1962541, 0.0, 1.0), 1.0, t > 66.0);
    return pow(vec3<f32>(r, g, b), vec3<f32>(2.2));
}

fn hash1(n: f32) -> f32 {
    return fract(sin(n * 127.1) * 43758.5453);
}

fn sphere(o: vec3<f32>, d: vec3<f32>, c: vec3<f32>, r: f32) -> vec2<f32> {
    let oc = o - c;
    let b = dot(oc, d);
    // Precise for a huge sphere: distance of the ray from the centre.
    let q = oc - d * b;
    let h = r * r - dot(q, q);
    if (h < 0.0) { return vec2<f32>(1.0, -1.0); }
    let s = sqrt(h);
    return vec2<f32>(-b - s, -b + s);
}

/// Distance along the ray to the ground, or a very large number.
fn ground_hit(o: vec3<f32>, d: vec3<f32>) -> f32 {
    // |o + t d + R z|² = R² written without subtracting large squares.
    let R = u.cam.w;
    let b = dot(o, d) + R * d.z;
    let c = dot(o, o) + 2.0 * R * o.z;
    let h = b * b - c;
    if (h < 0.0 || b > 0.0) { return 1e12; }
    let t = c / (-b + sqrt(h));
    return select(1e12, t, t > 0.0);
}

/// Horizontal distance from the axis and altitude above the curved ground.
fn cylindrical(p: vec3<f32>) -> vec2<f32> {
    let R = u.cam.w;
    let rho2 = dot(p.xy, p.xy);
    let len = sqrt(rho2 + (p.z + R) * (p.z + R));
    return vec2<f32>(sqrt(rho2), (rho2 + p.z * p.z + 2.0 * R * p.z) / (len + R));
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

/// Signed distance to the smooth outline, km (negative inside).
fn outline(c: vec2<f32>) -> f32 {
    let S = u.gas.x;
    let q = vec2<f32>(max(c.x - u.cap.y, 0.0), (c.y - u.cap.x) / u.cap.w);
    var d = length(q) - u.cap.z;
    if (u.stem.y > 0.01) {
        // The stem widens at the foot and where it feeds the cap.
        let x = clamp(c.y / max(u.cap.x, 1e-3), 0.0, 1.0);
        let r = u.stem.x * (0.72 + 1.3 * pow(1.0 - x, 5.0) + 0.6 * x * x * x) * u.stem.y;
        let s = max(c.x - r, c.y - u.cap.x);
        d = smin(d, s, S * 0.22);
    }
    if (u.stem.w > 0.0) {
        let s = length(vec2<f32>(max(c.x - u.stem.z, 0.0), c.y * 1.0)) - u.stem.w * (0.45 + 0.75 * smoothstep(0.4, 1.0, c.x / max(u.stem.z, 1e-3)));
        d = smin(d, s, S * 0.10);
    }
    return d;
}

/// Noise coordinates that roll with the vortex ring of the cap, so billows turn inside out.
fn rolled(p: vec3<f32>, c: vec2<f32>) -> vec3<f32> {
    let ring = vec2<f32>(u.cap.y + 0.35 * u.cap.z, u.cap.x);
    let d = (c - ring) / max(u.cap.z, 1e-3);
    let angle = u.gas.y * exp(-0.7 * dot(d, d));
    let e = c - ring;
    let s = sin(angle);
    let k = cos(angle);
    let r = ring + vec2<f32>(k * e.x - s * e.y, s * e.x + k * e.y);
    let az = p.xy / max(c.x, 1e-4);
    return vec3<f32>(az * r.x, r.y - u.gas.y * 0.35 * u.gas.x);
}

/// Fine detail: billows on billows, sharper toward the edges.
fn billow(p: vec3<f32>, c: vec2<f32>, detail: bool) -> f32 {
    let q = rolled(p, c) / u.gas.x + vec3<f32>(u.bounds.w, u.bounds.w * 1.7, 0.0);
    let a = textureSampleLevel(noise_tex, noise_smp, q * 0.30, 0.0);
    var n = a.r * 0.62 + a.a * 0.38;
    if (detail) {
        let b = textureSampleLevel(noise_tex, noise_smp, q * 0.62 + (a.aaa - 0.5) * 0.10, 0.0);
        let f = textureSampleLevel(noise_tex, noise_smp, q * 1.9 + (b.aaa - 0.5) * 0.08, 0.0);
        n = a.r * 0.40 + a.a * 0.16 + b.g * 0.26 + f.b * 0.18;
    }
    return n;
}

struct Medium {
    density: f32,
    glow: f32,  // relative temperature 0-1
        crown: f32, // fraction made of ejecta rather than smoke
    relief: f32, // 0 in the crevices between the billows, 1 on their tops
}

fn crown_density(p: vec3<f32>, c: vec2<f32>) -> f32 {
    if (u.crown.w <= 0.0 || c.y > u.crown.y || c.y < 0.0) { return 0.0; }
    let k = c.y / max(u.crown.y, 1e-3);
    // Slightly flaring cone.
    let r = u.crown.x + u.crown.y * (0.62 * k + 0.25 * k * k);
    let d = abs(c.x - r) / (u.crown.z * (0.35 + 1.3 * k));
    if (d > 1.0) { return 0.0; }
    let az = p.xy / max(c.x, 1e-4);
    // Filaments: noise stretched along the direction of flight, ragged at the top.
    let n = textureSampleLevel(noise_tex, noise_smp, vec3<f32>(az * 1.35, k * 0.22 + u.bounds.w), 0.0);
    let m = textureSampleLevel(noise_tex, noise_smp, vec3<f32>(az * 4.1, k * 0.5 - u.bounds.w), 0.0);
    let ragged = n.r * 0.55 + m.g * 0.45;
    return u.crown.w * (1.0 - d * d) * smoothstep(0.12, 0.62, ragged) * (1.0 - smoothstep(0.35, 0.55 + 0.75 * ragged, k));
}

fn medium(p: vec3<f32>, c: vec2<f32>, d: f32, detail: bool) -> Medium {
    var m: Medium;
    let S = u.gas.x;
    let n = billow(p, c, detail);
    // Noise carves the outline: billows bulge out, gaps cut in.
    // Large lumps make the cloud lopsided, like every real one.
    let lump = textureSampleLevel(noise_tex, noise_smp, p / S * 0.11 + vec3<f32>(u.bounds.w * 0.37), 0.0).a;
    let depth = -d / S + (n - 0.44) * 0.95 + (lump - 0.5) * 0.9;
    m.density = smoothstep(0.0, 0.10, depth) * u.gas.z;
    // Hot inside, cooled skin; the cap keeps its heat longest.
    let core = smoothstep(0.02, 0.55, depth + 0.35 * (0.5 - n));
    let in_cap = exp(-pow(length(vec2<f32>(max(c.x - u.cap.y, 0.0), c.y - u.cap.x)) / max(u.cap.z * 1.15, 1e-3), 2.0));
    // While it is still a fireball even the skin shines.
    let young = smoothstep(2600.0, 5200.0, u.gas.w);
    m.glow = clamp(mix(0.46, 0.9, young) + mix(0.54, 0.1, young) * core, 0.0, 1.0) * (0.55 + 0.45 * in_cap);
    m.relief = smoothstep(0.30, 0.66, n);
    let cd = crown_density(p, c);
    m.crown = cd / max(cd + m.density, 1e-4);
    m.density += cd * 0.8;
    return m;
}

fn ign(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let w = normalize(in.ray);
    let d = vec3<f32>(dot(w, u.east.xyz), dot(w, u.north.xyz), dot(w, u.up.xyz));
    let o = u.cam.xyz;
    let ground = ground_hit(o, d);
    let S = u.gas.x;
    let sun = u.sun.xyz;
    // Sunlight reaches the cloud unless the planet is in the way.
    let sun_at = smoothstep(-0.16, 0.06, sun.z + 0.35 * sqrt(2.0 * max(u.cap.x, 0.0) / u.cam.w));
    let sun_low = 1.0 - smoothstep(-0.05, 0.35, sun.z);
    let sun_color = mix(vec3<f32>(1.0, 0.97, 0.92), vec3<f32>(1.0, 0.55, 0.28), sun_low) * u.sun.w * sun_at;

    var color = vec3<f32>(0.0);
    var trans = 1.0;

    // ---- cloud
    let center = vec3<f32>(u.east.w, u.north.w, u.up.w);
    var hit = sphere(o, d, center, u.bounds.y);
    if (u.gas.z > 0.0 && hit.y > max(hit.x, 0.0)) {
        var t = max(hit.x, 0.0);
        let t_end = min(hit.y, ground);
        // Resolve the billows, but not beyond a pixel or two.
        let fine = max(S * 0.045, (hit.y - t) / 160.0);
        t += fine * ign(in.clip.xy);
        let hot = min(pow(u.gas.w / 1500.0, 4.0) * u.bounds.z, 34.0);
        let mu = dot(d, sun);
        let phase = 0.55 + 0.45 * mu * mu + 1.6 * pow(max(mu, 0.0), 12.0);
        let sky = vec3<f32>(0.30, 0.36, 0.46) * u.sun.w * (0.012 + 0.028 * sun_at + 0.16 * max(sun.z + 0.1, 0.0));

        // Lightning: a few random discharges per second inside the ash.
        let beat = u.shock.w * 2.3;
        let id = floor(beat);
        let phase_l = fract(beat);
        let on = step(1.0 - u.smoke.w, hash1(id + 0.5)) * exp(-phase_l * 9.0) * (0.6 + 0.4 * sin(phase_l * 90.0));
        let la = hash1(id + 1.3) * 2.0 * PI;
        let lr = hash1(id + 2.7) * (u.cap.y + 0.3 * u.cap.z);
        let lp = vec3<f32>(cos(la) * lr, sin(la) * lr, u.cap.x * (0.45 + 0.6 * hash1(id + 4.1)));

        for (var i = 0; i < MAX_STEPS; i++) {
            if (t >= t_end || trans < 0.012) { break; }
            let p = o + d * t;
            let c = cylindrical(p);
            let sd = outline(c);
            let near_crown = u.crown.w > 0.0 && c.y < u.crown.y && abs(c.x - u.crown.x - u.crown.y * 0.45 * c.y / max(u.crown.y, 1e-3)) < u.crown.y * 0.45 + u.crown.z * 2.0;
            // Outside the reach of the noise: skip ahead.
            if (sd > 0.75 * S && !near_crown) {
                t += max((sd - 0.68 * S) * 0.8, fine);
                continue;
            }
            let m = medium(p, c, sd, true);
            if (m.density > 0.003) {
                // Self-shadowing: march toward the Sun with growing steps.
                var od = 0.0;
                if (sun_at > 0.0) {
                    var ls = S * 0.10;
                    var lt = ls * 0.6;
                    for (var j = 0; j < 5; j++) {
                        let lp2 = p + sun * lt;
                        let lc = cylindrical(lp2);
                        let ld = outline(lc);
                        if (ld < 0.6 * S) {
                            let lm = medium(lp2, lc, ld, false);
                            od += lm.density * ls;
                        }
                        ls *= 1.7;
                        lt += ls;
                    }
                }
                let k = 11.0 / S;
                let shadow = exp(-od * k * 0.55) * 0.85 + exp(-od * k * 0.10) * 0.15;
                let albedo = mix(u.smoke.rgb, u.smoke.rgb * vec3<f32>(0.80, 0.74, 0.68), m.crown);
                // Darker toward the bottom and in the crevices.
                let open = 0.45 + 0.55 * smoothstep(0.0, 1.0, c.y / max(u.cap.x + u.cap.z, 1e-3));
                var light = albedo * (sun_color * shadow * phase * 0.62 + sky * open);
                // Fire glows through the gaps.
                let T = u.gas.w * m.glow;
                let e = pow(m.glow, 3.4) * hot * 1.8 * (1.0 - m.crown);
                light += blackbody(T) * e;
                // The fire below lights the inside of the crown and the surge.
                let up_glow = exp(-length(p - vec3<f32>(0.0, 0.0, u.cap.x)) / (u.cap.z + 0.6 * S));
                light += albedo * blackbody(u.gas.w * 0.8) * min(hot, 12.0) * 0.10 * up_glow;
                // The molten crater and the burning ground light the underside for as long as the cloud lasts.
                let bp = p - vec3<f32>(p.xy * 0.25, 0.16 * S);
                let bc = cylindrical(bp);
                let open_below = exp(-1.9 * medium(bp, bc, outline(bc), false).density);
                let foot = exp(-c.y / (0.45 * S)) * exp(-c.x / (1.3 * S)) + 0.6 * exp(-c.y / (1.5 * S));
                light += (albedo + 0.05) * blackbody(1750.0) * u.bounds.z * 8.0 * foot * open_below * (0.25 + 1.5 * m.relief * m.relief);
                let ld = length(p - lp) / S;
                light += vec3<f32>(0.62, 0.70, 1.0) * on * u.bounds.z * 1.4 * exp(-ld * 5.5) / (0.06 + ld);

                let a = 1.0 - exp(-m.density * k * fine);
                color += light * a * trans;
                trans *= 1.0 - a;
            }
            t += fine * (1.0 + 0.8 * (1.0 - trans));
        }
    }

    // ---- shock dome: condensation where the blast front compresses the air
    if (u.shock.y > 0.0) {
        let sc = vec3<f32>(0.0, 0.0, u.shock.z);
        let h = sphere(o, d, sc, u.shock.x);
        if (h.y > 0.0) {
            for (var k = 0; k < 2; k++) {
                let t = select(h.y, h.x, k == 0);
                if (t <= 0.0 || t > ground) { continue; }
                let p = o + d * t;
                let n = normalize(p - sc);
                let c = cylindrical(p);
                let slant = 1.0 / max(abs(dot(n, d)), 0.07);
                let q = n * 2.2 + vec3<f32>(u.bounds.w);
                let v = textureSampleLevel(noise_tex, noise_smp, q, 0.0);
                let wisps = 0.35 + 1.1 * smoothstep(0.25, 0.7, v.a * 0.6 + v.g * 0.4);
                // The air thins with height, and moisture sits low.
                // Far out only the foot of the front, in the
                // dense air, is left: a dome reaching into space would look like a glass bubble.
                let air = exp(-max(c.y, 0.0) / clamp(u.shock.x * 0.12, 9.0, 18.0))
                    * (1.0 - smoothstep(150.0, 900.0, u.shock.x));
                let od = 0.045 * slant * u.shock.y * air * wisps;
                let a = (1.0 - exp(-od)) * trans;
                color += vec3<f32>(0.95, 0.97, 1.0) * (sun_color * 0.30 + vec3<f32>(0.004)) * a;
                trans -= a * 0.55;
            }
        }
    }
    if (trans > 0.9995) { discard; }
    return vec4<f32>(color, 1.0 - trans);
}
