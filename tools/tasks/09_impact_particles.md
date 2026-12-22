# Task 09 — GPU impact particles (`src/impact/particles.rs` + `assets/shaders/impact_particles.wesl`)

Produce TWO files. A particle system whose motion is computed entirely in the vertex shader from launch
conditions and the current time, so the CPU builds the mesh once per impact and afterwards only updates a
uniform. Bevy 0.20.1. Follow the existing patterns shown below exactly (they compile today).

## Frame and units

All particle positions are in the BODY-FIXED frame of the target body, in km, origin at the body centre.
The entity carrying the mesh gets a Transform whose translation/rotation place the body (scale 1), so the
shader obtains world positions with `get_world_from_local(instance_index)` like `body.wesl` does. Times in
seconds of "impact time" (t = 0 is the moment of contact). Velocities in km/s.

## Rust side (`src/impact/particles.rs`)

```rust
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling, // re-export for users; may be unused here
    mesh::{Indices, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexFormat},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

/// rgb: linear albedo of the particle's dust/rock, a: opacity of its smoke/dust (0 = purely emissive).
pub const ATTRIBUTE_PARTICLE_LOOK: MeshVertexAttribute =
    MeshVertexAttribute::new("Particle_Look", 988_540_917, VertexFormat::Float32x4);
/// x: motion kind (0..=3 as f32), y: random seed in [0,1), z: drag time constant tau (s), w: unused.
pub const ATTRIBUTE_PARTICLE_MOTION: MeshVertexAttribute =
    MeshVertexAttribute::new("Particle_Motion", 988_540_918, VertexFormat::Float32x4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    /// Exact two-body (Kepler) motion about the body centre (universal variables). Escaping ejecta included.
    Ballistic = 0,
    /// Expanding gas: p = p0 + v0 * tau * (1 - exp(-age/tau)).
    Plume = 1,
    /// Does not move (flash, glow).
    Fixed = 2,
    /// Ballistic with linear air drag and constant local gravity pointing to the body centre:
    /// p = p0 + tau v0 (1 - e^(-age/tau)) + gvec tau (age - tau (1 - e^(-age/tau))), gvec = -normalize(p0) * GM / |p0|^2.
    Dragged = 3,
}

/// One particle's launch conditions and appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleSpec {
    pub pos_km: Vec3,      // launch position, body-fixed km
    pub vel_km_s: Vec3,    // launch velocity, km/s
    pub birth: f32,        // impact time of launch, s (may be negative: entry trail)
    pub life: f32,         // lifetime, s (> 0)
    pub size0_km: f32,     // sprite radius at birth, km
    pub size1_km: f32,     // sprite radius at end of life, km
    pub temp0_k: f32,      // initial temperature, K (<= 400 means "cold": no emission)
    pub cool_time: f32,    // cooling time scale, s (> 0)
    pub albedo: Vec3,      // linear albedo of the dust
    pub opacity: f32,      // 0..1
    pub kind: MotionKind,
    pub drag_tau: f32,     // s, used by Plume and Dragged (> 0)
    pub seed: f32,         // [0,1)
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct ParticleUniform {
    /// x: current impact time (s), y: body radius (km), z: body GM (km^3/s^2), w: global fade 0..1.
    pub time: Vec4,
    /// xyz: unit direction to the Sun (body-fixed), w: sunlight irradiance (same scale as the body material's light.x).
    pub sun: Vec4,
    /// x: emission scale, y: minimum sprite radius in pixels, z: opacity scale, w: 1 if the body is drawn
    /// (particles inside the body radius are hidden), 0 if the body was destroyed.
    pub params: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct ParticleMaterial {
    #[uniform(0)]
    pub u: ParticleUniform,
}
```
`impl Material for ParticleMaterial`: vertex and fragment shader `"shaders/impact_particles.wesl"`,
`alpha_mode` → `AlphaMode::Premultiplied`, `specialize` exactly like this (attribute → shader location):
```rust
let vertex_layout = layout.0.get_layout(&[
    Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
    Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
    Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
    Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
    Mesh::ATTRIBUTE_UV_1.at_shader_location(4),
    ATTRIBUTE_PARTICLE_LOOK.at_shader_location(5),
    ATTRIBUTE_PARTICLE_MOTION.at_shader_location(6),
])?;
descriptor.vertex.buffers = vec![vertex_layout];
descriptor.primitive.cull_mode = None;
if let Some(ds) = descriptor.depth_stencil.as_mut() { ds.depth_write_enabled = false; }
Ok(())
```

`pub fn build_particle_mesh(specs: &[ParticleSpec]) -> Mesh` — 4 vertices per particle (corners
`(-1,-1),(1,-1),(1,1),(-1,1)` in UV_0), indices `(0,1,2),(0,2,3)` + 4·i, `Indices::U32`, usage
`RenderAssetUsages::RENDER_WORLD`, TriangleList. Per vertex (same for the 4 corners):
POSITION = pos_km; NORMAL = vel_km_s; COLOR = [birth, life, size0_km, size1_km];
UV_1 = [temp0_k, cool_time]; LOOK = [albedo.x, albedo.y, albedo.z, opacity];
MOTION = [kind as u8 as f32, seed, drag_tau, 0.0]. An empty slice gives a valid empty mesh (no attributes
missing: insert empty vectors).

Tests (`#[cfg(test)]`): mesh of 3 specs has 12 vertices and 18 indices; the COLOR attribute of vertex 5
equals the second spec's [birth, life, size0, size1]; empty input → 0 vertices.

## Shader (`assets/shaders/impact_particles.wesl`)

Imports exactly like the existing shaders:
```wgsl
import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
struct ParticleUniform { time: vec4<f32>, sun: vec4<f32>, params: vec4<f32>, };
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: ParticleUniform;
```
Vertex input: `@builtin(instance_index) instance_index: u32`, locations 0..6 as above (vec3, vec3, vec2,
vec4, vec2, vec4, vec4). `view.clip_from_world`, `view.view_from_world`, `view.clip_from_view`,
`view.viewport` (zw = size in px) and `view.world_position` exist.

Vertex shader steps:
1. `age = u.time.x - birth`. If `age < 0` or `age > life`: output `clip = vec4(0)` (degenerate) and return.
2. Position `p` (km, body-fixed) by kind (k = round(motion.x)):
   - Fixed: `p = p0`.
   - Plume: `p = p0 + v0 * tau * (1 - exp(-age / tau))`.
   - Dragged: formula in `MotionKind::Dragged` above, with GM = u.time.z.
   - Ballistic: universal-variable Kepler propagation in NORMALISED units (μ = 1):
     `R = u.time.y`, `GM = u.time.z`, `vs = sqrt(GM / R)` (km/s), `ts = R / vs` (s).
     `r0v = p0 / R`, `v0v = v0 / vs`, `t = age / ts`. Then (Curtis, Algorithm 3.3–3.4):
     `r0 = length(r0v)`, `vr0 = dot(r0v, v0v) / r0`, `alpha = 2/r0 - dot(v0v, v0v)`.
     Solve `F(x) = r0*vr0*x*x*C(z) + (1 - alpha*r0)*x*x*x*S(z) + r0*x - t = 0`, `z = alpha*x*x`,
     `F'(x) = r0*vr0*x*(1 - alpha*x*x*S(z)) + (1 - alpha*r0)*x*x*C(z) + r0`,
     Newton from `x = t / r0` (12 iterations, stop early if |step| < 1e-6; clamp x to [0, 50]).
     Stumpff: `|z| < 1e-3`: `S = 1/6 - z/120`, `C = 1/2 - z/24`; `z > 0`: `s=sqrt(z)`, `S=(s - sin s)/(s*s*s)`,
     `C=(1 - cos s)/z`; `z < 0`: `s = sqrt(-z)` clamped to 20, `S=(sinh(s) - s)/(s*s*s)`, `C=(cosh(s) - 1)/(-z)`
     (write sinh/cosh with exp).
     Lagrange: `f = 1 - x*x/r0*C(z)`, `g = t - x*x*x*S(z)`, `p = (f*r0v + g*v0v) * R`.
3. If `u.params.w > 0.5` and `length(p) < 0.998 * R` (landed / inside the body): degenerate and return.
4. Sprite radius `size = mix(size0, size1, sqrt(age / life))` km.
5. World/view: `world = get_world_from_local(instance_index) * vec4(p, 1)`; `vp = view.view_from_world * world`;
   pixel radius at that depth: `px = size * view.clip_from_view[1][1] * 0.5 * view.viewport.w / max(-vp.z, 1e-3)`;
   if `px < u.params.y` grow `size *= u.params.y / max(px, 1e-6)` and remember `boost = px / u.params.y`
   (< 1, used to dim sub-pixel particles so tiny ones do not flash), else `boost = 1`.
   Offset in VIEW space: `vp.xy += uv * size`; `clip = view.clip_from_view * vp`.
6. Temperature: `T = max(temp0 / pow(1 + 3*age/cool, 1/3), 300)` if `temp0 > 400`, else 0.
   Emission `em = blackbody(T) * pow(T / 1500, 4) * u.params.x` (zero if T == 0).
   `fn blackbody(T)` (Tanner Helland fit, then sRGB→linear with pow 2.2), `t = T/100`:
   r = 1 if T <= 6600 else clamp(1.292936 * pow(t - 60, -0.1332047), 0, 1);
   g = clamp(0.3900816*log(t) - 0.6318414, 0, 1) if T <= 6600 else clamp(1.129891 * pow(t - 60, -0.0755148), 0, 1);
   b = 1 if T >= 6600, 0 if T <= 1900, else clamp(0.5432068*log(t - 10) - 1.1962541, 0, 1).
7. Sunlit dust: `L = u.sun.xyz` (body-fixed). Work in world space for the view direction:
   `Vw = normalize(view.world_position - world.xyz)` and `Lw = normalize((get_world_from_local(instance_index) * vec4(L, 0.0)).xyz)`.
   `phase = 0.35 + 0.65 * pow(max(dot(-Vw, Lw), 0), 6) * 3`; planet shadow (body-fixed, only if u.params.w > 0.5):
   `d = dot(p, L)`; shadowed if `d < 0 && length(p - d*L) < R`.
   `lit = albedo * u.sun.w * 0.30 * phase * (shadowed ? 0.02 : 1)`.
8. Fade: `fade = smoothstep(0, 0.04*life, age) * (1 - smoothstep(0.65*life, life, age)) * u.time.w * boost`.
9. Pass to the fragment: uv, lit, em, `a = look.a * u.params.z * fade`, `ef = fade`.

Fragment: `d2 = dot(uv, uv)`; `disc = exp(-d2 * 3.0) * (1 - smoothstep(0.75, 1.0, d2))`;
`alpha = clamp(a * disc, 0, 1)`; return premultiplied `vec4(lit * alpha + em * disc * ef, alpha)`.

Write clean WGSL: declare every variable with `let`/`var`, no recursion, f32 literals with a decimal point.
