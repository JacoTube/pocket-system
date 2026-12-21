# Task 05 — Sky (stars + Milky Way) and GPU small-body belts

Produce exactly these files:
- `src/render/sky.rs`
- `assets/shaders/stars.wesl`
- `assets/shaders/milky_way.wesl`
- `src/render/belts.rs`
- `assets/shaders/belt.wesl`

Context files show `point_meshes.rs` (mesh layouts — do not change), `data/stars.rs`, `data/small_bodies.rs`,
`state.rs`, `sim/mod.rs`, and `assets/shaders/body.wesl` as a reference for WESL syntax in this project.

## Conventions (critical)
- Render space: camera sits at the origin (floating origin). Units: km. Render axes from ecliptic `(x,y,z)` are
  `(x, z, -y)` (see `crate::astro::frames::to_render`). Ecliptic directions in the star mesh are ecliptic J2000 unit
  vectors — convert them in the shader with `vec3(d.x, d.z, -d.y)`.
- Camera projection is Bevy's infinite reverse-Z perspective: depth 0 = infinitely far. Sky objects must output
  `clip.z = 0.0` (i.e. after computing `clip`, set `clip.z = 0.0`) so that everything else occludes them.
  Compute sky clip positions from directions with `w = 0`: `let clip = view.clip_from_world * vec4<f32>(dir, 0.0);`
  — this is exact for points at infinity and independent of the camera translation.
- Bevy 0.20 WESL (verified):
```wgsl
import bevy_pbr::render::mesh_view_bindings::view;   // view.clip_from_world, view.world_from_view,
                                                       // view.view_from_world, view.clip_from_view,
                                                       // view.world_position, view.viewport (x,y,w,h px)
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: MyUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smp: sampler;
```
  Vertex inputs: `@location(0) position: vec3<f32>`, `@location(1) normal`, `@location(2) uv: vec2<f32>`,
  `@location(3) color: vec4<f32>` — but only those you declare in `specialize` exist (see below).
- Bevy 0.20 Rust (verified):
```rust
use bevy::{
    camera::visibility::NoFrustumCulling,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::ShaderRef,
};
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct StarMaterial { #[uniform(0)] pub u: StarUniform }
impl Material for StarMaterial {
    fn vertex_shader() -> ShaderRef { "shaders/stars.wesl".into() }
    fn fragment_shader() -> ShaderRef { "shaders/stars.wesl".into() }
    fn alpha_mode(&self) -> AlphaMode { AlphaMode::Add }
    fn specialize(_p: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor,
                  layout: &MeshVertexBufferLayoutRef, _k: MaterialPipelineKey<Self>)
        -> Result<(), SpecializedMeshPipelineError> {
        let vertex_layout = layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ])?;
        descriptor.vertex.buffers = vec![vertex_layout];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}
// Register: app.add_plugins(MaterialPlugin::<StarMaterial>::default());
// Spawn: commands.spawn((Mesh3d(h), MeshMaterial3d(m), Transform::default(), NoFrustumCulling, SkyStars));
```
  Uniform structs: `#[derive(Clone, Copy, Debug, Default, ShaderType)]` with only `Vec4` / `f32` fields; declare the same
  struct in WESL with the same field order.
- Image loading with a non-sRGB flag is not needed here. Milky Way texture: `asset_server.load("textures/milky_way.jpg")`
  (equirectangular, **galactic** coordinates: longitude 0 at the image centre, increasing to the LEFT, latitude +90 at top).

## sky.rs
```rust
pub struct SkyPlugin;               // registers MaterialPlugin::<StarMaterial> and ::<MilkyWayMaterial>,
                                    // Startup system spawn_sky, Update system update_sky.
#[derive(Component)] pub struct SkyStars;
#[derive(Component)] pub struct SkyMilkyWay;
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct StarUniform { pub params: Vec4 }   // x: brightness multiplier, y: px per radian (viewport height / (2 tan(fov/2))),
                                              // z: minimum star radius in px (1.2), w: visible (1/0)
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct MilkyWayUniform { pub params: Vec4 } // x: brightness, y: visible, z,w unused
```
spawn_sky: read `crate::asset_path("data/stars.bin")` with `std::fs::read`, parse with
`crate::data::stars::parse_stars`, build `crate::render::point_meshes::star_mesh(&stars)`; on error log with `error!`
and skip stars. Milky Way: a UV sphere `Sphere::new(1.0).mesh().uv(128, 64)` with `MilkyWayMaterial { u, texture }`
(texture binding 1, sampler binding 2), `NoFrustumCulling`, cull_mode None in `specialize` (with
POSITION at location 0 only).
update_sky: set `params.x = settings.star_brightness`, `params.w/y = visible flags` from `ViewSettings`
(`show_stars`, `show_milky_way`), and `params.y` from the primary window height and `CameraState.fov_y`. Only call
`materials.get_mut` when a value actually changed (keep the last values in a `Local`).

### stars.wesl
Vertex: `dir_ecl = position`; `dir = vec3(dir_ecl.x, dir_ecl.z, -dir_ecl.y)`; `clip = view.clip_from_world * vec4(dir, 0.0)`.
Point-spread sprite: flux `f = color.a * u.params.x`. Radius in px: `r_px = u.params.z + 1.6 * pow(f, 0.25)` clamped to
12. Offset the clip position by the corner `uv` (±1): `clip.xy += uv * r_px * 2.0 / view.viewport.zw * clip.w`. Then
`clip.z = 0.0`. Pass to the fragment `uv`, `color.rgb`, and the intensity `f`.
Fragment: `d2 = dot(uv, uv)`; `core = exp(-d2 * 9.0)`; `halo = 0.08 / (1.0 + d2 * 40.0) * smoothstep(1.0, 0.6, sqrt(d2))`;
intensity `I = f * 0.9`. For faint stars (I < 1) keep the core size and scale its brightness: `out = rgb * (core *
min(I, 1.0) + halo * I) * 2.0`; for bright stars brightness grows only as `1 + log2(I)` to avoid blow-out.
Discard if `u.params.w < 0.5` (skip in vertex by moving the vertex to `vec4(0,0,0,1)` with zero size, simpler:
in fragment `discard`). Output `vec4(out, 0.0)` (additive blending ignores alpha).

### milky_way.wesl
Vertex: `dir_ecl = position` (unit), `dir = vec3(dir_ecl.x, dir_ecl.z, -dir_ecl.y)`, clip from `w = 0`, `clip.z = 0.0`;
pass `dir_ecl` to the fragment.
Fragment: convert ecliptic → equatorial: rotate about X by +ε (ε = 0.409092804 rad): `eq = (x, y cosε − z sinε,
y sinε + z cosε)`. Equatorial → galactic with the IAU matrix (rows):
```
[-0.0548755604, -0.8734370902, -0.4838350155]
[ 0.4941094279, -0.4448296300,  0.7469822445]
[-0.8676661490, -0.1980763734,  0.4559837762]
```
`g = M * eq`; `l = atan2(g.y, g.x)`, `b = asin(g.z)`; uv: `u = 0.5 - l / (2π)`, `v = 0.5 - b / π`.
Sample with `textureSampleLevel(tex, smp, uv, 0.0)` (no mips → avoid seam derivatives). Colour: the photo is sRGB
already decoded to linear by the sampler; output `rgb * u.params.x * 0.035` (it is a faint background), discard if
`params.y < 0.5`. Output alpha 1, `AlphaMode::Opaque` (default) — it is the background.

## belts.rs
```rust
pub struct BeltsPlugin; // MaterialPlugin::<BeltMaterial>, Startup spawn_belts, Update update_belts
#[derive(Component)] pub struct Belt { pub kind: BeltKind }
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum BeltKind { Asteroids, Tnos }
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct BeltUniform {
    pub cam_au: Vec4,   // xyz: camera heliocentric ECLIPTIC position in AU (f32), w: time (days since J2000, TDB)
    pub params: Vec4,   // x: brightness, y: px per radian, z: point radius px (1.3), w: visible
    pub sun: Vec4,      // x: exposure scale (unused by default = 1), y,z,w unused
}
```
Files: `data/asteroids.bin` and `data/tnos.bin` via `crate::asset_path`, parsed with
`crate::data::small_bodies::parse_small_bodies`, mesh from `crate::render::point_meshes::small_body_mesh`.
`specialize` layout: POSITION→0, NORMAL→1, UV_0→2, COLOR→3; `AlphaMode::Add`; cull_mode None.
update_belts: every frame set `cam_au = CameraState.position / AU_KM` (as f32) and `w = (clock.jd - 2451545.0) as f32`,
`params.y` like the stars, `params.w` from `ViewSettings::show_asteroids` / `show_kuiper_belt`.

### belt.wesl
Vertex inputs: `position = (a_au, e, i)`, `normal = (node, argp, M0)`, `uv` = corner (±1), `color = (n rad/day,
epoch − J2000 days, class code, H)`.
1. `M = M0 + n * (t − epoch)`, wrap with `M - 2π floor(M / 2π)`.
2. Solve Kepler `E − e sinE = M` with 8 Newton iterations starting at `E = M + e sin M` (for e ≥ 0.8 start at π).
3. Perifocal: `xp = a (cosE − e)`, `yp = a sqrt(1−e²) sinE`.
4. Rotate to ecliptic with Ω, i, ω (standard 3-1-3):
```
x = (cosΩ cosω − sinΩ sinω cos i) xp + (−cosΩ sinω − sinΩ cosω cos i) yp
y = (sinΩ cosω + cosΩ sinω cos i) xp + (−sinΩ sinω + cosΩ cosω cos i) yp
z = (sinω sin i) xp + (cosω sin i) yp
```
5. Relative to the camera in AU: `rel = r − cam_au.xyz`; to km: `rel_km = rel * 149597870.7`; render-space position
   `p = vec3(rel_km.x, rel_km.z, −rel_km.y)`; `clip = view.clip_from_world * vec4(p, 1.0)`.
6. Brightness: `r_sun = length(r)`, `delta = length(rel)` (AU); apparent magnitude
   `m = H + 5 log10(r_sun · max(delta, 1e-4))` (phase ignored). `flux = pow(10.0, −0.4 * (m − 10.0)) * params.x`,
   clamped to [0.002, 4]. Additionally fade by class: colour per class code (0 NEO/Atira–Amor `(1.0,0.55,0.4)`,
   main belt and Hungaria/Hilda/Trojan `(0.85,0.78,0.65)`, Centaur `(0.6,0.9,0.8)`, TNO/scattered `(0.65,0.75,1.0)`;
   look up the codes in `SmallBodyClass::to_code` in the context file and use a `switch`/`if` chain).
7. Sprite: `clip.xy += uv * params.z * 2.0 / view.viewport.zw * clip.w`. If `params.w < 0.5` set `clip = vec4(0.0)`
   (degenerate, culled).
Fragment: `d2 = dot(uv, uv)`; `a = exp(−d2 * 4.0) * smoothstep(1.0, 0.7, d2)`; output `vec4(color * flux * a, 0.0)`.

Precision note to keep in mind (do not change): f32 AU positions are accurate to ~40 km at 3 AU; points only.

Add unit tests in belts.rs for a Rust reference of the Kepler/rotation formula (`fn propagate(...) -> Vec3`): a circular
orbit (e=0, i=0, Ω=ω=0, M0=0, n given) at t = quarter period must be at (0, a, 0) within 1e-5; and a test that i = 90°,
Ω = 0, ω = 0, E = π/2 gives z = a.
