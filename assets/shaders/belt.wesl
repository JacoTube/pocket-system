// Small-body belt point-sprite shader with GPU Keplerian propagation.
// Each vertex carries orbital elements; the shader computes position and brightness per frame.

import bevy_pbr::render::mesh_view_bindings::view;

struct BeltUniform {
    cam_au: vec4<f32>,  // xyz: camera heliocentric ecliptic pos (AU), w: time (days since J2000)
    params: vec4<f32>,  // x: brightness, y: px/radian, z: point radius px, w: visible
    sun: vec4<f32>,     // x: exposure scale, yzw: unused
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: BeltUniform;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;
const AU_KM: f32 = 149597870.7;

struct VertexInput {
    @location(0) position: vec3<f32>,  // (a_au, e, i_rad)
    @location(1) normal: vec3<f32>,    // (node_rad, arg_peri_rad, M0_rad)
    @location(2) uv: vec2<f32>,        // corner offsets (±1)
    @location(3) color: vec4<f32>,     // (n rad/day, epoch−J2000 days, class_code, H_mag)
};

struct VOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) flux: f32,
};

@vertex
fn vertex(v: VertexInput) -> VOut {
    var out: VOut;

    // ---- Unpack orbital elements
    let a = v.position.x;
    let e = v.position.y;
    let i_inc = v.position.z;
    let omega_node = v.normal.x;
    let argp = v.normal.y;
    let m0 = v.normal.z;

    // ---- Mean motion and time offset
    let n = v.color.x;           // rad/day
    let epoch_offset = v.color.y; // days since J2000 at epoch
    let class_code = v.color.z;
    let h_mag = v.color.w;

    let t = u.cam_au.w; // current time in days since J2000
    let dt = t - epoch_offset;

    // ---- Mean anomaly at time t, wrapped to [0, 2π)
    var m = m0 + n * dt;
    m = m - TAU * floor(m / TAU);

    // ---- Solve Kepler's equation: E − e sinE = M (8 Newton iterations)
    var ecc_anom: f32;
    if (e >= 0.8) {
        ecc_anom = PI;
    } else {
        ecc_anom = m + e * sin(m);
    }
    for (var iter = 0; iter < 8; iter++) {
        let f_val = ecc_anom - e * sin(ecc_anom) - m;
        let fp = 1.0 - e * cos(ecc_anom);
        if (abs(fp) < 1e-7) { break; }
        ecc_anom = ecc_anom - f_val / fp;
    }

    // ---- Perifocal coordinates (AU)
    let cos_e = cos(ecc_anom);
    let sin_e = sin(ecc_anom);
    let xp = a * (cos_e - e);
    let yp = a * sqrt(max(1.0 - e * e, 0.0)) * sin_e;

    // ---- Rotate to ecliptic (3-1-3: Ω, i, ω)
    let co = cos(omega_node);
    let so = sin(omega_node);
    let ci = cos(i_inc);
    let si = sin(i_inc);
    let cw = cos(argp);
    let sw = sin(argp);

    let x_ecl = (co * cw - so * sw * ci) * xp + (-co * sw - so * cw * ci) * yp;
    let y_ecl = (so * cw + co * sw * ci) * xp + (-so * sw + co * cw * ci) * yp;
    let z_ecl = (sw * si) * xp + (cw * si) * yp;

    // ---- Position relative to camera in AU, then km, then render space
    let rel_au = vec3<f32>(x_ecl, y_ecl, z_ecl) - u.cam_au.xyz;
    let rel_km = rel_au * AU_KM;
    let p_render = vec3<f32>(rel_km.x, rel_km.z, -rel_km.y);

    // ---- Clip position (w=1 for finite point)
    var clip = view.clip_from_world * vec4<f32>(p_render, 1.0);

    // ---- Brightness: apparent magnitude m = H + 5 log10(r_sun · delta)
    let r_sun = length(vec3<f32>(x_ecl, y_ecl, z_ecl));
    let delta = max(length(rel_au), 1e-4);
    // Display brightness: intrinsic magnitude H with a gentle distance falloff (a physical
    // 1/(r²Δ²) law would make the belt invisible from anywhere but inside it).
    var flux = pow(10.0, -0.4 * (h_mag - 14.0)) * pow(4.0 / max(delta, 0.05), 0.7) * 0.16;
    flux = clamp(flux, 0.0, 2.5) * u.params.x;

    // ---- Colour per class code
    var col: vec3<f32>;
    if (class_code < 0.5) {
        // Main Belt (0)
        col = vec3<f32>(0.85, 0.78, 0.65);
    } else if (class_code < 1.5) {
        // Inner Main Belt (1)
        col = vec3<f32>(0.85, 0.78, 0.65);
    } else if (class_code < 2.5) {
        // Outer Main Belt (2)
        col = vec3<f32>(0.85, 0.78, 0.65);
    } else if (class_code < 3.5) {
        // Mars Crosser (3)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 4.5) {
        // Apollo (4)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 5.5) {
        // Aten (5)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 6.5) {
        // Amor (6)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 7.5) {
        // Atira (7)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 8.5) {
        // Jupiter Trojan (8)
        col = vec3<f32>(0.85, 0.78, 0.65);
    } else if (class_code < 9.5) {
        // Centaur (9)
        col = vec3<f32>(0.6, 0.9, 0.8);
    } else if (class_code < 10.5) {
        // Trans-Neptunian (10)
        col = vec3<f32>(0.65, 0.75, 1.0);
    } else if (class_code < 11.5) {
        // Parabolic Asteroid (11)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else if (class_code < 12.5) {
        // Hyperbolic (12)
        col = vec3<f32>(1.0, 0.55, 0.4);
    } else {
        // Other / u32::MAX cast to f32 is very large
        col = vec3<f32>(0.65, 0.75, 1.0);
    }

    // ---- Sprite: a Gaussian spot wide enough (sigma >= 0.7 px) for the pixel grid to sample it
    // evenly. Anything sharper twinkles as it crosses pixel boundaries while the camera moves.
    let sigma = 0.70 + 0.22 * sqrt(min(flux, 1.0));
    clip = vec4<f32>(clip.xy + v.uv * (sigma * 3.0) * 2.0 / view.viewport.zw * clip.w, clip.z, clip.w);

    // ---- If not visible, degenerate the quad (culled by zero area)
    if (u.params.w < 0.5) {
        clip = vec4<f32>(0.0);
    }

    out.clip_pos = clip;
    out.uv = v.uv;
    out.color = col;
    out.flux = flux;
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.uv, in.uv);
    let a = 0.30 * exp(-4.5 * d2);

    return vec4<f32>(in.color * in.flux * a, 0.0);
}
