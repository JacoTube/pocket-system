// Impact particles: motion is evaluated here from launch conditions (exact two-body orbits for ejecta,
// drag laws for gas and entry debris), so the CPU only updates one uniform per frame.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;

struct ParticleUniform {
    time: vec4<f32>,
    sun: vec4<f32>,
    params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: ParticleUniform;

// ---------------------------------------------------------------- Stumpff helpers

fn stumpff_s(z: f32) -> f32 {
    if (abs(z) < 1.0e-3) {
        return 0.16666667 - z * 0.00833333;
    } else if (z > 0.0) {
        let s = sqrt(z);
        return (s - sin(s)) / (s * s * s);
    } else {
        let s = min(sqrt(-z), 20.0);
        let es = exp(s);
        let ems = exp(-s);
        let sinh_s = (es - ems) * 0.5;
        return (sinh_s - s) / (s * s * s);
    }
}

fn stumpff_c(z: f32) -> f32 {
    if (abs(z) < 1.0e-3) {
        return 0.5 - z * 0.04166667;
    } else if (z > 0.0) {
        let s = sqrt(z);
        return (1.0 - cos(s)) / z;
    } else {
        let s = min(sqrt(-z), 20.0);
        let es = exp(s);
        let ems = exp(-s);
        let cosh_s = (es + ems) * 0.5;
        return (cosh_s - 1.0) / (-z);
    }
}

// ---------------------------------------------------------------- Blackbody colour

fn blackbody(T: f32) -> vec3<f32> {
    if (T <= 0.0) {
        return vec3<f32>(0.0);
    }
    let t = T / 100.0;
    var r: f32;
    var g: f32;
    var b: f32;

    if (T <= 6600.0) {
        r = 1.0;
        g = clamp(0.3900816 * log(t) - 0.6318414, 0.0, 1.0);
    } else {
        r = clamp(1.292936 * pow(t - 60.0, -0.1332047), 0.0, 1.0);
        g = clamp(1.129891 * pow(t - 60.0, -0.0755148), 0.0, 1.0);
    }

    if (T >= 6600.0) {
        b = 1.0;
    } else if (T <= 1900.0) {
        b = 0.0;
    } else {
        b = clamp(0.5432068 * log(t - 10.0) - 1.1962541, 0.0, 1.0);
    }

    // Tanner Helland fit is in sRGB; convert to linear.
    return vec3<f32>(pow(r, 2.2), pow(g, 2.2), pow(b, 2.2));
}

// ---------------------------------------------------------------- Vertex

struct VertexInput {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv_0: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) uv_1: vec2<f32>,
    @location(5) look: vec4<f32>,
    @location(6) motion: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) lit: vec3<f32>,
    @location(2) em: vec3<f32>,
    @location(3) a: f32,
    @location(4) ef: f32,
    // View-space position on the sprite (km) and sprite radius, for the soft contact with the ground.
    @location(5) vpos: vec3<f32>,
    @location(6) @interpolate(flat) size: f32,
    // Body centre and direction to the Sun, view space.
    @location(7) @interpolate(flat) center: vec3<f32>,
    @location(8) @interpolate(flat) sun_v: vec3<f32>,
    @location(9) @interpolate(flat) seed: f32,
};

@vertex
fn vertex(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = vec4<f32>(0.0);
    out.uv = input.uv_0;
    out.lit = vec3<f32>(0.0);
    out.em = vec3<f32>(0.0);
    out.a = 0.0;
    out.ef = 0.0;
    out.size = 1.0;
    out.seed = input.motion.y;

    let birth = input.color.x;
    let life = input.color.y;
    let size0 = input.color.z;
    let size1 = input.color.w;
    let age = u.time.x - birth;

    // Cull particles outside their lifetime.
    if (age < 0.0 || age > life) {
        return out;
    }

    let p0 = input.position;
    let v0 = input.normal;
    let R = u.time.y;
    let GM = u.time.z;
    let k = round(input.motion.x);

    // ---- Compute body-fixed position p (km) based on motion kind.
    var p: vec3<f32>;
    var entry_glow = 0.0;

    if (k < 0.5) {
        // Ballistic: universal-variable Kepler propagation in normalised units.
        let vs = sqrt(GM / R);
        let ts = R / vs;
        let r0v = p0 / R;
        let v0v = v0 / vs;
        let t_norm = age / ts;

        let r0 = length(r0v);
        let vr0 = dot(r0v, v0v) / max(r0, 1.0e-8);
        let alpha = 2.0 / max(r0, 1.0e-8) - dot(v0v, v0v);

        // Newton iteration from x = t / r0.
        var x = t_norm / max(r0, 1.0e-8);
        for (var i: u32 = 0u; i < 12u; i++) {
            let z = alpha * x * x;
            let S = stumpff_s(z);
            let C = stumpff_c(z);

            let F = r0 * vr0 * x * x * C + (1.0 - alpha * r0) * x * x * x * S + r0 * x - t_norm;
            let Fp = r0 * vr0 * x * (1.0 - alpha * x * x * S) + (1.0 - alpha * r0) * x * x * C + r0;

            let step = F / max(Fp, 1.0e-8);
            x = x - step;
            x = clamp(x, 0.0, 50.0);
            if (abs(step) < 1.0e-6) {
                break;
            }
        }

        let z = alpha * x * x;
        let S = stumpff_s(z);
        let C = stumpff_c(z);
        let f = 1.0 - x * x / max(r0, 1.0e-8) * C;
        let g = t_norm - x * x * x * S;
        p = (f * r0v + g * v0v) * R;

        // Ejecta falling back at orbital speeds burn up on re-entry like countless shooting stars:
        // this is the global heat pulse that follows very large impacts.
        let top = u.time.w;
        let h_now = length(p) - R;
        if (top > 0.0 && age > 30.0 && h_now < top && h_now > 0.0) {
            // Speed at the top of the atmosphere from energy conservation.
            let v2 = max(dot(v0, v0) - 2.0 * GM * (1.0 / length(p0) - 1.0 / (R + top)), 0.0);
            entry_glow = smoothstep(1.5, 5.0, sqrt(v2)) * smoothstep(0.0, 0.3, h_now / top) * (1.0 - smoothstep(0.7, 1.0, h_now / top));
        }

    } else if (k < 1.5) {
        // Plume: exponential drag deceleration.
        let tau = max(input.motion.z, 1.0e-3);
        let drag_time = tau * (1.0 - exp(-age / tau));
        // Hot gas keeps rising once the initial expansion stalls (motion.w: buoyant speed), slowing
        // as it cools and entrains air.
        let rise = input.motion.w * (age - drag_time) / (1.0 + age / max(15.0 * input.motion.w * R * R / GM, 1.0e-3));
        // The rising cloud entrains air and spreads with height: a mushroom cap.
        let surf_g = GM / (R * R);
        let r_fire = max(input.motion.w * input.motion.w * 4.9 / surf_g, 1.0e-4);
        let up = normalize(p0);
        let spread = v0 - up * dot(v0, up);
        p = p0 + v0 * drag_time + spread * drag_time * 0.4 * rise / r_fire + up * rise;

    } else if (k < 2.5) {
        // Fixed: no motion.
        p = p0;

    } else {
        // Dragged: linear drag + constant gravity toward body centre.
        let tau = max(input.motion.z, 1.0e-3);
        let r0_len = max(length(p0), 1.0e-6);
        let gvec = -p0 / r0_len * (GM / (r0_len * r0_len));
        let drag_term = tau * (1.0 - exp(-age / tau));
        p = p0 + v0 * drag_term + gvec * tau * (age - drag_term);
    }

    // ---- Hide particles inside the body (if body is drawn).
    if (u.params.w > 0.5 && length(p) < 0.998 * R) {
        return out;
    }

    // ---- Sprite size with sqrt interpolation.
    let t_frac = clamp(age / max(life, 1.0e-6), 0.0, 1.0);
    var size = mix(size0, size1, sqrt(t_frac));

    // ---- World and view transforms.
    let world_mat = get_world_from_local(input.instance_index);
    let world_pos = world_mat * vec4<f32>(p, 1.0);
    var vp = view.view_from_world * world_pos;

    // Pixel radius at this depth.
    let px = size * view.clip_from_view[1][1] * 0.5 * view.viewport.w / max(-vp.z, 1.0e-3);

    // Boost sub-pixel particles and track dimming factor.
    var boost: f32;
    if (px < u.params.y) {
        let ratio = u.params.y / max(px, 1.0e-6);
        size = size * ratio;
        boost = px / u.params.y;
    } else {
        boost = 1.0;
    }

    // Offset in view space and project.
    vp = vec4<f32>(vp.xy + input.uv_0 * size, vp.z, vp.w);
    // Depth is tested nearer to the camera by a sprite radius (scaling about the eye keeps the screen
    // position), so the ground does not slice the sprite; the fragment shader fades it out instead.
    let dist = length(vp.xyz);
    let pull = max(1.0 - 0.9 * size / max(dist, 1.0e-6), 0.02);
    out.clip_position = view.clip_from_view * vec4<f32>(vp.xyz * pull, 1.0);
    out.vpos = vp.xyz;
    out.size = size;
    out.center = (view.view_from_world * world_mat * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
    out.sun_v = normalize((view.view_from_world * world_mat * vec4<f32>(u.sun.xyz, 0.0)).xyz);

    // ---- Temperature and emission.
    let temp0 = input.uv_1.x;
    let cool = max(input.uv_1.y, 1.0e-3);
    var T: f32;
    if (temp0 > 400.0) {
        T = max(temp0 / pow(1.0 + 3.0 * age / cool, 0.33333333), 300.0);
    } else {
        T = 0.0;
    }
    var em: vec3<f32>;
    if (T > 0.0) {
        let Stefan = pow(T / 1500.0, 4.0);
        // Clamped: thousands of overlapping sprites must not overflow the half-float HDR target.
        em = blackbody(T) * min(Stefan * u.params.x, 30.0);
    } else {
        em = vec3<f32>(0.0);
    }
    em += blackbody(2400.0) * min(6.0 * u.params.x, 4.0) * entry_glow;

    // ---- Sunlit dust scattering.
    let albedo = input.look.xyz;
    let L_body = u.sun.xyz;
    let Vw = normalize(view.world_position - world_pos.xyz);
    let Lw = normalize((world_mat * vec4<f32>(L_body, 0.0)).xyz);

    // Forward-scattering phase function.
    let cos_angle = max(dot(-Vw, Lw), 0.0);
    let phase = 0.35 + 0.65 * pow(cos_angle, 6.0) * 3.0;

    // Planet shadow (body-fixed frame).
    var shadow: f32;
    if (u.params.w > 0.5) {
        let d = dot(p, L_body);
        if (d < 0.0 && length(p - d * L_body) < R) {
            shadow = 0.02;
        } else {
            shadow = 1.0;
        }
    } else {
        shadow = 1.0;
    }

    let lit = albedo * u.sun.w * 0.30 * phase * shadow * (0.8 + 0.4 * input.motion.y);

    // ---- Fade envelope.
    let fade_in = smoothstep(0.0, min(0.04 * life, 0.05), age);
    let fade_out = 1.0 - smoothstep(0.65 * life, life, age);
    let fade = fade_in * fade_out * boost;

    // ---- Outputs to fragment.
    out.uv = input.uv_0;
    out.lit = lit;
    out.em = em;
    out.a = input.look.w * u.params.z * fade;
    out.ef = fade;

    return out;
}

// ---------------------------------------------------------------- Fragment

struct FragmentInput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) lit: vec3<f32>,
    @location(2) em: vec3<f32>,
    @location(3) a: f32,
    @location(4) ef: f32,
    // View-space position on the sprite (km) and sprite radius, for the soft contact with the ground.
    @location(5) vpos: vec3<f32>,
    @location(6) @interpolate(flat) size: f32,
    // Body centre and direction to the Sun, view space.
    @location(7) @interpolate(flat) center: vec3<f32>,
    @location(8) @interpolate(flat) sun_v: vec3<f32>,
    @location(9) @interpolate(flat) seed: f32,
};

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), w.x),
        mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), w.x),
        w.y,
    );
}

@fragment
fn fragment(input: FragmentInput) -> @location(0) vec4<f32> {
    let d2 = dot(input.uv, input.uv);
    if (d2 >= 1.0) { discard; }

    // Soft contact with the ground: compare with the distance to the body's sphere along this ray.
    var soft = 1.0;
    if (u.params.w > 0.5) {
        let t = length(input.vpos);
        let rd = input.vpos / t;
        let b = dot(rd, input.center);
        let dc = length(input.center);
        let disc_s = b * b - (dc - u.time.y) * (dc + u.time.y);
        if (disc_s > 0.0 && b > 0.0) {
            let ground = b - sqrt(disc_s);
            soft = smoothstep(-0.7, 0.5, (ground - t) / input.size);
        }
    }
    if (soft <= 0.0) { discard; }

    var disc = exp(-d2 * 3.0) * (1.0 - smoothstep(0.7, 1.0, d2)) * soft;
    if (input.a <= 0.0) {
        // Transparent glowing gas, sparks and flashes: purely additive.
        // A steep core with long wings, so that even a blinding flash has no visible edge.
        let edge = 1.0 - d2;
        let glare = edge * edge * edge / pow(1.0 + 20.0 * d2, 1.5);
        return vec4<f32>(input.em * glare * soft * input.ef, 0.0);
    }
    // Billowing smoke and optically thick fire: noise-eroded edges, lit like a puff by the Sun.
    let q = input.uv * 2.3 + vec2<f32>(input.seed * 91.0, input.seed * 47.0);
    let n = noise2(q) * 0.65 + noise2(q * 2.7) * 0.35;
    disc *= smoothstep(0.15, 0.75, n + 0.45 * (1.0 - d2));
    let normal = vec3<f32>(input.uv + (n - 0.5) * 0.8, sqrt(max(1.0 - d2, 0.0)));
    let shade = 0.35 + 0.9 * max(dot(normalize(normal), input.sun_v), 0.0);
    let alpha = clamp(input.a * disc, 0.0, 1.0);
    let glow = input.em * (0.55 + 0.9 * n);
    return vec4<f32>((input.lit * shade + glow) * alpha, alpha);
}
