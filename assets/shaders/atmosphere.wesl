// Single-scattering atmosphere (Rayleigh + Mie + ozone-like absorption), ray-marched in the
// body-fixed frame of the planet. The shell mesh only provides pixel coverage: the ray is
// intersected analytically with the planet and the top of the atmosphere, so it works both
// from space and from inside the atmosphere (sky from the ground).
//
// Output is premultiplied: rgb = in-scattered radiance, alpha = 1 − mean transmittance, so the
// surface behind is dimmed and reddened consistently (aerial perspective).

import bevy_pbr::render::mesh_functions::{get_world_from_local, get_local_from_world, mesh_position_local_to_clip};
import bevy_pbr::render::mesh_view_bindings::view;

struct Atmo {
    sun_local: vec4<f32>,  // xyz: Sun relative to the planet (body-fixed km), w: solar radius km
    radii: vec4<f32>,      // xyz: planet semi-axes km, w: mean radius km
    rayleigh: vec4<f32>,   // rgb: β_R at the surface (1/km), w: scale height km
    mie: vec4<f32>,        // rgb: β_M · colour (1/km), w: scale height km
    absorb: vec4<f32>,     // rgb: absorption at the surface (1/km), w: Mie asymmetry g
    params: vec4<f32>,     // x: irradiance, y: top height km, z: shell scale (top/mean), w: intensity
    dust: vec4<f32>,       // veil after an impact: rgb tint of the scattered light, w cover
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> atmo: Atmo;

const PI: f32 = 3.14159265358979;
const VIEW_STEPS: i32 = 24;
const SUN_STEPS: i32 = 6;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    // Fragment position in the scaled (spherical) frame, km.
    @location(0) p: vec3<f32>,
    @location(1) cam: vec3<f32>,
};

/// Body-fixed ellipsoid → sphere of the mean radius.
fn to_sphere(v: vec3<f32>) -> vec3<f32> {
    return v * (atmo.radii.w / atmo.radii.xyz);
}

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let m = get_world_from_local(v.instance_index);
    out.clip = mesh_position_local_to_clip(m, vec4<f32>(v.position, 1.0));
    // The mesh is a unit sphere scaled by (radii + top) on the CPU; local → body-fixed km.
    let shell = atmo.radii.xyz + vec3<f32>(atmo.params.y);
    out.p = to_sphere(v.position * shell);
    let cam_local = (get_local_from_world(v.instance_index) * vec4<f32>(view.world_position, 1.0)).xyz;
    out.cam = to_sphere(cam_local * shell);
    // From inside, only the far half of the shell is drawn, and the ground hides most of it. The
    // fragment shader already ends the ray at the ground, so draw it in front of everything
    // (reversed depth: 1 is nearest) to get the haze between the camera and the ground.
    let top = atmo.radii.w + atmo.params.y;
    if (dot(out.cam, out.cam) <= top * top && out.clip.w > 0.0) {
        out.clip.z = out.clip.w * 0.9999;
    }
    return out;
}

/// Ray–sphere intersection: returns (t_near, t_far); t_near > t_far when missed.
fn sphere_hit(o: vec3<f32>, d: vec3<f32>, r: f32) -> vec2<f32> {
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    let h = b * b - c;
    if (h < 0.0) { return vec2<f32>(1.0, -1.0); }
    let s = sqrt(h);
    return vec2<f32>(-b - s, -b + s);
}

fn densities(p: vec3<f32>) -> vec2<f32> {
    let h = max(length(p) - atmo.radii.w, 0.0);
    return vec2<f32>(exp(-h / atmo.rayleigh.w), exp(-h / atmo.mie.w));
}

fn extinction(d: vec2<f32>) -> vec3<f32> {
    return atmo.rayleigh.rgb * d.x + atmo.mie.rgb * 1.11 * d.y + atmo.absorb.rgb * d.x;
}

/// Optical depth from p toward the Sun to the top of the atmosphere; large when the planet blocks it.
fn sun_depth(p: vec3<f32>, l: vec3<f32>, top: f32) -> vec3<f32> {
    let planet = sphere_hit(p, l, atmo.radii.w);
    if (planet.x < planet.y && planet.x > 0.0) {
        return vec3<f32>(1e4);
    }
    let t_top = sphere_hit(p, l, top).y;
    let ds = t_top / f32(SUN_STEPS);
    var od = vec3<f32>(0.0);
    for (var i = 0; i < SUN_STEPS; i++) {
        let q = p + l * ((f32(i) + 0.5) * ds);
        od += extinction(densities(q)) * ds;
    }
    return od;
}

fn ign(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fragment(in: VOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let top = atmo.radii.w + atmo.params.y;
    let cam = in.cam;
    let outside = dot(cam, cam) > top * top;
    // Draw each pixel once: front faces from outside, back faces from inside.
    if (front != outside) { discard; }

    let d = normalize(in.p - cam);
    let shell = sphere_hit(cam, d, top);
    if (shell.x > shell.y) { discard; }
    var t0 = max(shell.x, 0.0);
    var t1 = shell.y;
    let planet = sphere_hit(cam, d, atmo.radii.w);
    if (planet.x < planet.y && planet.x > 0.0) {
        t1 = min(t1, planet.x);
    }
    if (t1 <= t0) { discard; }

    let sun = atmo.sun_local.xyz;
    let l = normalize(sun);
    let mu = dot(d, l);
    let phase_r = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
    let g = atmo.absorb.w;
    let g2 = g * g;
    let phase_m = 3.0 / (8.0 * PI) * ((1.0 - g2) * (1.0 + mu * mu)) / ((2.0 + g2) * pow(max(1.0 + g2 - 2.0 * g * mu, 1e-4), 1.5));

    // From low altitude the haze over the ground would drown everything: use the air of a very clear day.
    let clarity = mix(0.35, 1.0, smoothstep(0.2, 3.0, (length(cam) - atmo.radii.w) / atmo.params.y));
    let ds = (t1 - t0) / f32(VIEW_STEPS);
    let jitter = ign(in.clip.xy);
    var od_view = vec3<f32>(0.0);
    var rayleigh = vec3<f32>(0.0);
    var mie = vec3<f32>(0.0);
    for (var i = 0; i < VIEW_STEPS; i++) {
        let t = t0 + (f32(i) + jitter) * ds;
        let p = cam + d * t;
        let dens = densities(p);
        let ext = extinction(dens) * ds * clarity;
        let od_sun = sun_depth(p, l, top);
        let tr = exp(-(od_view + ext * 0.5 + od_sun));
        rayleigh += tr * dens.x * ds * clarity;
        mie += tr * dens.y * ds * clarity;
        od_view += ext;
    }
    // Multiple scattering, approximated: in optically thick hazes (Titan, Venus) light diffuses
    // many times, so part of the radiance is isotropic and grows with the vertical optical depth.
    let tau_v = dot(atmo.rayleigh.rgb * atmo.rayleigh.w + atmo.mie.rgb * 1.11 * atmo.mie.w, vec3<f32>(1.0 / 3.0));
    let ms = min(tau_v, 4.0);
    let iso = 1.0 / (4.0 * PI);
    let phase_r_eff = phase_r + iso * ms;
    let phase_m_eff = mix(phase_m, iso, min(ms * 0.25, 0.6)) * (1.0 + ms);
    let inscatter = (rayleigh * atmo.rayleigh.rgb * phase_r_eff + mie * atmo.mie.rgb * phase_m_eff) * atmo.params.x * atmo.params.w
        * mix(vec3<f32>(1.0), atmo.dust.rgb, atmo.dust.w);
    let transmittance = exp(-od_view);
    let alpha = 1.0 - dot(transmittance, vec3<f32>(1.0 / 3.0));
    return vec4<f32>(inscatter, alpha);
}
