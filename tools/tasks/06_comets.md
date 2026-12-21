# Task 06 — Comet comae and tails (`src/render/comets.rs`, `assets/shaders/comet_tail.wesl`)

Bodies with `kind == BodyKind::Comet` in the catalogue (context: catalog/mod.rs) get a coma and two tails whose size
depends on the heliocentric distance. Reuse the exact Bevy 0.20 material conventions shown in the context file
`src/render/sun.rs` (GlowMaterial: `AsBindGroup`, `#[uniform(0)]`, `AlphaMode::Add`, `specialize` with
POSITION only at location 0, `cull_mode = None`, `NoFrustumCulling`) and the WESL syntax of `assets/shaders/sun_glow.wesl`.
WGSL rules: no swizzle assignment (`v.xy += ...` is invalid: rebuild the vector), no `_` in numeric literals.

## Physics (simple, documented in comments)
- r = heliocentric distance in AU. Activity `A = clamp((3.0 / r)^4, 0, 400)` (water sublimation turns on inside ~3 AU),
  zero if r > 5 AU.
- Coma radius `Rc = 1.0e5 km * sqrt(A)` clamped to [0, 1.5e6 km].
- Ion (plasma) tail: straight, exactly anti-sunward, length `Li = 2.0e7 km * sqrt(A)` clamped to 1.5e8 km; narrow
  (half-width at the head 0.3·Rc, growing linearly to 0.06·Li at the end), colour blue `(0.35, 0.55, 1.0)`.
- Dust tail: curved, lies in the orbital plane, lagging behind the anti-sun direction. Direction at distance s along
  the tail: `d(s) = normalize(antisun + k * (s / Ld) * (-v_hat))`, k = 0.6, where `v_hat` is the comet's unit velocity
  (finite difference of positions: `(pos(jd + 0.01) - pos(jd - 0.01))` from `KeplerOrbit::position` + parent position;
  comets orbit the Sun so parent = Sun at origin). Length `Ld = 0.6 * Li`, wider (half-width grows to 0.15·Ld),
  colour warm white `(1.0, 0.92, 0.75)`.
- Brightness falls off along the tail as `exp(-3 s / L)` and across as a Gaussian `exp(-(x / w(s))^2 * 2)`.
- Overall intensity scale `I = 0.02 * A.min(40)` times the exposure scale `crate::render::bodies::exposure_scale(...)`
  divided by 4.5 (so it matches body lighting).

## Geometry
Build each tail as a ribbon mesh in Rust once (unit length along +X, 64 segments, 2 vertices per segment at y = ±1),
POSITION only. In the vertex shader, place vertices on the GPU from uniforms:
```
struct Tail {
    head: vec4<f32>,      // xyz: comet position relative to the camera, render space (km); w: length L (km)
    axis0: vec4<f32>,     // xyz: start direction (render space, unit); w: curvature k (0 for ion tail)
    lag: vec4<f32>,       // xyz: -v_hat in render space (unit); w: half-width at the end (km)
    color: vec4<f32>,     // rgb colour; w: intensity
    extra: vec4<f32>,     // x: half-width at the head (km), y,z,w unused
}
```
For vertex (u = position.x in [0,1], side = position.y = ±1): `s = u * L`; centreline point obtained by integrating
the direction analytically: `c(s) = head + L * (u * axis0 + 0.5 * k * u * u * lag)` (good enough: quadratic bend).
Tangent `t = normalize(axis0 + k * u * lag)`. Ribbon side vector must face the camera (camera at origin):
`side_dir = normalize(cross(t, normalize(c)))`. Width `w = mix(extra.x, lag.w, u)`. Vertex position
`p = c + side_dir * side * w`; `clip = view.clip_from_world * vec4(p, 1.0)`. Pass u and side to the fragment.
Fragment: `a = exp(-3.0 * u) * exp(-(side*side) * 2.0) * smoothstep(0.0, 0.03, u)`; output
`vec4(color.rgb * color.w * a, 0.0)` (additive).

Coma: a camera-facing quad like the sun glow (`center + (right * x + up * y) * Rc`, right/up from
`view.world_from_view`), fragment `exp(-r² * 4)` + `0.3 / (1 + r² * 60)` with radius normalised to 1 at the quad
edge, colour `(0.75, 0.9, 1.0)` (cyan-green C₂ emission), intensity like the tails ×3.
Use a second material type `ComaMaterial` with its own small WESL file `assets/shaders/comet_coma.wesl`
(uniform: `center_r: vec4` = xyz centre rel. camera in render space + w radius; `color: vec4`).

## Rust API
```rust
pub struct CometsPlugin; // MaterialPlugin::<TailMaterial>, MaterialPlugin::<ComaMaterial>,
                         // Startup spawn_comets (after the catalogue exists: it is inserted before App::run),
                         // PostUpdate update_comets .in_set(crate::render::RenderUpdateSet)
#[derive(Component)] pub struct CometPart { pub body: BodyId, pub kind: CometPartKind }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum CometPartKind { IonTail, DustTail, Coma }
```
update_comets: for every part compute the values above from `BodyStates` (`states.pos[id]` heliocentric km, ecliptic),
`CameraState.position`, `SimClock.jd`; render-space vectors via `crate::astro::frames::to_render(...)`. Hide parts
(`Visibility::Hidden`) when A == 0 or when the projected coma would be < 0.5 px. Write all uniforms every frame
(`materials.get_mut`). Use `Transform::default()` (positions come from uniforms) and `NoFrustumCulling`.

Add unit tests for the pure helpers you write: `activity(r_au) -> f32` (0 beyond 5 AU, monotonic decreasing between
0.5 and 3 AU), `coma_radius_km`, `ion_tail_length_km`.
