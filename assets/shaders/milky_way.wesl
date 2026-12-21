// Milky Way background shader.
// Renders an equirectangular galactic-coordinate texture on a sphere at infinity.

import bevy_pbr::render::mesh_view_bindings::view;

struct MilkyWayUniform {
    params: vec4<f32>, // x: brightness, y: visible, z/w: unused
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: MilkyWayUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smp: sampler;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;

// Obliquity of the ecliptic (J2000) in radians.
const EPSILON: f32 = 0.409092804;

struct VertexInput {
    @location(0) position: vec3<f32>,
};

struct VOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) dir_ecl: vec3<f32>,
};

@vertex
fn vertex(v: VertexInput) -> VOut {
    var out: VOut;

    // Convert ecliptic direction to render space.
    let dir = vec3<f32>(v.position.x, v.position.z, -v.position.y);

    // Project at infinity.
    var clip = view.clip_from_world * vec4<f32>(dir, 0.0);
    clip.z = 0.0;

    out.clip_pos = clip;
    out.dir_ecl = v.position;
    return out;
}

@fragment
fn fragment(in: VOut) -> @location(0) vec4<f32> {
    if (u.params.y < 0.5) {
        discard;
    }

    // Rotate ecliptic → equatorial about X by +ε.
    let ce = cos(EPSILON);
    let se = sin(EPSILON);
    let eq = vec3<f32>(
        in.dir_ecl.x,
        in.dir_ecl.y * ce - in.dir_ecl.z * se,
        in.dir_ecl.y * se + in.dir_ecl.z * ce,
    );

    // Equatorial → galactic (IAU J2000 matrix).
    let g = vec3<f32>(
        -0.0548755604 * eq.x + -0.8734370902 * eq.y + -0.4838350155 * eq.z,
         0.4941094279 * eq.x + -0.4448296300 * eq.y +  0.7469822445 * eq.z,
        -0.8676661490 * eq.x + -0.1980763734 * eq.y +  0.4559837762 * eq.z,
    );

    // Galactic longitude and latitude.
    let l = atan2(g.y, g.x);
    let b = asin(clamp(g.z, -1.0, 1.0));

    // Equirectangular UV: u = 0.5 − l/(2π), v = 0.5 − b/π.
    let uv = vec2<f32>(0.5 - l / TAU, 0.5 - b / PI);

    let c = textureSampleLevel(tex, smp, uv, 0.0).rgb;

    return vec4<f32>(c * u.params.x * 0.035, 1.0);
}
