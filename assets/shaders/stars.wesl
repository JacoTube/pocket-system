// Star point-sprite shader.
// Renders each star as a billboard quad using the ecliptic direction from POSITION,
// with UV_0 providing corner offsets and COLOR carrying rgb + flux-derived alpha.

import bevy_pbr::render::mesh_view_bindings::view;

struct StarUniform {
    params: vec4<f32>, // x: brightness, y: px/radian, z: min radius px, w: visible
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: StarUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) rgb: vec3<f32>,
    @location(2) flux: f32,
    @location(3) spread: f32,
};

@vertex
fn vertex(v: VertexInput) -> VOut {
    var out: VOut;

    // Convert ecliptic direction to render space (x, z, -y).
    let dir = vec3<f32>(v.position.x, v.position.z, -v.position.y);

    // Project at infinity using w = 0.
    var clip = view.clip_from_world * vec4<f32>(dir, 0.0);

    // Point-spread radius in pixels.
    let f = v.color.a * u.params.x;
    let r_px = clamp(u.params.z + 1.6 * pow(max(f, 0.0), 0.25), 0.0, 12.0);
    // Never sharper than the pixel grid can sample (core sigma 0.7 px), or stars twinkle as the
    // camera turns; the light is spread over the larger spot instead.
    let r_draw = max(r_px, 3.0);

    // Offset by corner UV to form the quad in screen space.
    clip = vec4<f32>(clip.xy + v.uv * r_draw * 2.0 / view.viewport.zw * clip.w, clip.z, clip.w);

    // Force depth to 0 (infinitely far) so everything else occludes stars.
    clip.z = 0.0;

    out.clip_pos = clip;
    out.uv = v.uv;
    out.rgb = v.color.rgb;
    out.flux = f;
    out.spread = pow(r_px / r_draw, 1.5);
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    // Discard when stars are hidden.
    if (u.params.w < 0.5) {
        discard;
    }

    let d2 = dot(in.uv, in.uv);
    let core = exp(-d2 * 9.0);
    let halo = 0.08 / (1.0 + d2 * 40.0) * smoothstep(1.0, 0.6, sqrt(d2));

    let I = in.flux * 0.9;

    // For faint stars keep core size and scale brightness linearly.
    // For bright stars use logarithmic compression to avoid blow-out.
    var intensity: f32;
    if (I < 1.0) {
        intensity = min(I, 1.0);
    } else {
        intensity = 1.0 + log2(I);
    }

    let out_rgb = in.rgb * (core * intensity + halo * I) * 2.0 * in.spread;

    return vec4<f32>(out_rgb, 0.0);
}
