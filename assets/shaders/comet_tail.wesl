// Comet tails as clouds of soft sprites placed in 3D on the GPU, so they look right from every
// direction: from the side, foreshortened, or looking straight down the tail.
//
// Dust follows a Finson-Probstein picture: a grain released a time tau ago with radiation pressure
// ratio beta has drifted beta tau^2 away from the Sun and lags beta tau^3 behind along the orbit, which
// spreads the grains in a curved fan in the orbital plane. Ions stream straight away from the Sun
// in narrow rays rippled by the solar wind.

import bevy_pbr::render::mesh_view_bindings::view;

struct Tail {
    head: vec4<f32>,   // xyz: comet position rel. camera (render space, km); w: tail length L (km)
    axis: vec4<f32>,   // xyz: direction away from the Sun (render space, unit); w: 0 dust, 1 ions
    lag: vec4<f32>,    // xyz: opposite of the orbital motion (render space, unit); w: number of sprites
    color: vec4<f32>,  // rgb colour; w: surface brightness
    extra: vec4<f32>,  // x: time (days), y: radius of the coma (km)
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> tail: Tail;

struct Vertex {
    @location(0) a: vec3<f32>,  // random numbers in [0, 1)
    @location(1) b: vec3<f32>,  // random unit-sphere point
    @location(2) corner: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) q: vec2<f32>,
    @location(1) color: vec3<f32>,
};

const TAU: f32 = 6.28318530717959;

@vertex
fn vertex(v: Vertex) -> VOut {
    var out: VOut;
    let L = tail.head.w;
    let axis = tail.axis.xyz;
    let across = normalize(cross(axis, tail.lag.xyz) + vec3<f32>(1e-5, 2e-5, 0.0));
    let inplane = normalize(cross(across, axis));
    var offset: vec3<f32>;  // in units of L
    var sigma: f32;
    var light: f32;
    var tint = vec3<f32>(1.0);
    if (tail.axis.w < 0.5) {
        let tau = pow(v.a.x, 0.75);
        let beta = 0.12 + 0.88 * pow(v.a.y, 1.6);
        // Outbursts leave denser bands (synchrones) across the fan.
        let bands = 0.65 + 0.35 * sin(tau * 38.0 + 5.0 * sin(tau * 9.0));
        offset = axis * beta * tau * tau + tail.lag.xyz * 0.55 * beta * tau * tau * tau
            + v.b * (0.006 + 0.045 * tau * sqrt(beta));
        sigma = 0.007 + 0.040 * tau;
        light = 0.020 * bands * exp(-1.0 * tau) * smoothstep(0.0, 0.14, tau) * (1.0 - smoothstep(0.8, 1.0, tau));
        tint = mix(vec3<f32>(1.0, 0.80, 0.55), vec3<f32>(1.0), beta);
    } else {
        let u = v.a.x;
        // Eleven rays, each with its own small angle, wavy with a phase travelling outward.
        let ray = floor(v.a.y * 11.0);
        let h = fract(sin(vec3<f32>(ray + 1.0) * vec3<f32>(12.99, 78.23, 37.72)) * 43758.5);
        let spread = (h.xy - 0.5) * 0.075;
        let phase = (u * (5.0 + 4.0 * h.z) - tail.extra.x * 0.9 + h.x) * TAU;
        let wave = 0.006 * u * vec2<f32>(sin(phase), cos(phase * 0.83 + h.y * TAU));
        let lateral = spread * u + wave;
        offset = axis * u + inplane * lateral.x + across * lateral.y + v.b * (0.0015 + 0.006 * u);
        sigma = 0.0028 + 0.0085 * u;
        let knots = 0.6 + 0.4 * sin(u * 31.0 - tail.extra.x * 4.0 + h.z * TAU);
        light = 0.0042 * knots * (0.35 + 1.3 * h.y) * exp(-2.4 * u) * (1.0 - smoothstep(0.75, 1.0, u));
        tint = mix(vec3<f32>(0.75, 1.0, 1.05), vec3<f32>(1.0), smoothstep(0.0, 0.25, u));
    }
    let center = tail.head.xyz + offset * L;

    let forward = -normalize(view.world_from_view[2].xyz);
    let depth = dot(center, forward);
    let km_per_px = max(depth, 1.0) * 2.0 / (view.viewport.w * view.clip_from_view[1][1]);
    let size = sigma * L;
    let size_px = size / km_per_px;
    let drawn_px = max(size_px, 0.8);
    // Same light whatever the size; sprites right in front of the lens dissolve.
    var peak = tail.color.w * light / tail.lag.w / (sigma * sigma);
    peak *= (size_px / drawn_px) * (size_px / drawn_px);
    peak *= 1.0 - smoothstep(60.0, 140.0, size_px);

    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let world = center + (right * v.corner.x + up * v.corner.y) * drawn_px * km_per_px * 2.6;
    out.clip = view.clip_from_world * vec4<f32>(world, 1.0);
    if (depth <= 0.0 || peak < 1e-6) { out.clip = vec4<f32>(0.0); }
    out.q = v.corner * 2.6;
    out.color = tail.color.rgb * tint * peak;
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    let r2 = dot(in.q, in.q);
    // Gaussian that reaches exactly zero at the sprite's edge.
    let g = max(exp(-0.5 * r2) - 0.034, 0.0);
    return vec4<f32>(in.color * g, 0.0);
}
