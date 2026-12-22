use bevy::{
    asset::RenderAssetUsages,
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

/// Which kind of motion the vertex shader applies to a particle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    /// Exact two-body (Kepler) motion about the body centre (universal variables). Escaping ejecta included.
    Ballistic = 0,
    /// Expanding gas: p = p0 + v0 * tau * (1 - exp(-age/tau)).
    Plume = 1,
    /// Does not move (flash, glow).
    Fixed = 2,
    /// Ballistic with linear air drag and constant local gravity pointing to the body centre.
    Dragged = 3,
}

/// One particle's launch conditions and appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleSpec {
    /// Launch position in body-fixed km.
    pub pos_km: Vec3,
    /// Launch velocity in km/s.
    pub vel_km_s: Vec3,
    /// Impact time of launch in seconds (may be negative for entry trail).
    pub birth: f32,
    /// Lifetime in seconds (> 0).
    pub life: f32,
    /// Sprite radius at birth in km.
    pub size0_km: f32,
    /// Sprite radius at end of life in km.
    pub size1_km: f32,
    /// Initial temperature in K (<= 400 means "cold": no emission).
    pub temp0_k: f32,
    /// Cooling time scale in seconds (> 0).
    pub cool_time: f32,
    /// Linear albedo of the dust.
    pub albedo: Vec3,
    /// Opacity 0..1.
    pub opacity: f32,
    /// Motion kind.
    pub kind: MotionKind,
    /// Drag time constant in seconds (used by Plume and Dragged, > 0).
    pub drag_tau: f32,
    /// Random seed in [0,1).
    pub seed: f32,
    /// Buoyant rise speed after the initial expansion, km/s (Plume only).
    pub rise: f32,
}

/// Uniform block for the impact-particle shader.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct ParticleUniform {
    /// x: current impact time (s), y: body radius (km), z: body GM (km^3/s^2), w: top of the atmosphere (km, 0 = none).
    pub time: Vec4,
    /// xyz: unit direction to the Sun (body-fixed), w: sunlight irradiance.
    pub sun: Vec4,
    /// x: emission scale, y: minimum sprite radius in pixels, z: opacity scale, w: 1 if body drawn, 0 if destroyed.
    pub params: Vec4,
}

/// Material for rendering impact-particle point sprites with GPU-side motion.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct ParticleMaterial {
    #[uniform(0)]
    pub u: ParticleUniform,
}

impl Material for ParticleMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/impact_particles.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/impact_particles.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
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
        if let Some(ds) = descriptor.depth_stencil.as_mut() {
            ds.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// Build a triangle-list mesh from particle specs (4 vertices per particle).
pub fn build_particle_mesh(specs: &[ParticleSpec]) -> Mesh {
    let n = specs.len();
    let vert_count = n * 4;
    let idx_count = n * 6;

    // Pre-allocate attribute buffers.
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(vert_count);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(vert_count);
    let mut uvs0: Vec<[f32; 2]> = Vec::with_capacity(vert_count);
    let mut colors: Vec<[f32; 4]> = Vec::with_capacity(vert_count);
    let mut uvs1: Vec<[f32; 2]> = Vec::with_capacity(vert_count);
    let mut looks: Vec<[f32; 4]> = Vec::with_capacity(vert_count);
    let mut motions: Vec<[f32; 4]> = Vec::with_capacity(vert_count);
    let mut indices: Vec<u32> = Vec::with_capacity(idx_count);

    // Corner offsets in UV_0 space.
    const CORNERS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

    for (i, spec) in specs.iter().enumerate() {
        let base = (i * 4) as u32;
        // Per-particle constant attributes.
        let color = [spec.birth, spec.life, spec.size0_km, spec.size1_km];
        let uv1 = [spec.temp0_k, spec.cool_time];
        let look = [spec.albedo.x, spec.albedo.y, spec.albedo.z, spec.opacity];
        let motion = [spec.kind as u8 as f32, spec.seed, spec.drag_tau, spec.rise];

        for corner in &CORNERS {
            positions.push([spec.pos_km.x, spec.pos_km.y, spec.pos_km.z]);
            normals.push([spec.vel_km_s.x, spec.vel_km_s.y, spec.vel_km_s.z]);
            uvs0.push(*corner);
            colors.push(color);
            uvs1.push(uv1);
            looks.push(look);
            motions.push(motion);
        }

        // Two triangles per particle.
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs0);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uvs1);
    mesh.insert_attribute(ATTRIBUTE_PARTICLE_LOOK, looks);
    mesh.insert_attribute(ATTRIBUTE_PARTICLE_MOTION, motions);
    if !indices.is_empty() {
        mesh.insert_indices(Indices::U32(indices));
    }
    mesh
}

// ---------------------------------------------------------------- Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn make_spec(birth: f32) -> ParticleSpec {
        ParticleSpec {
            pos_km: Vec3::new(1.0, 2.0, 3.0),
            vel_km_s: Vec3::new(4.0, 5.0, 6.0),
            birth,
            life: 10.0 + birth,
            size0_km: 0.5,
            size1_km: 2.0,
            temp0_k: 1500.0,
            cool_time: 3.0,
            albedo: Vec3::new(0.3, 0.4, 0.5),
            opacity: 0.8,
            kind: MotionKind::Ballistic,
            drag_tau: 1.5,
            seed: 0.42,
            rise: 0.0,
        }
    }

    #[test]
    fn mesh_of_three_specs_has_correct_counts() {
        let specs = vec![make_spec(0.0), make_spec(1.0), make_spec(2.0)];
        let mesh = build_particle_mesh(&specs);
        assert_eq!(mesh.count_vertices(), 12);
        assert_eq!(mesh.indices().unwrap().len(), 18);
    }

    #[test]
    fn color_attribute_of_vertex_5_matches_second_spec() {
        let specs = vec![make_spec(0.0), make_spec(1.0), make_spec(2.0)];
        let mesh = build_particle_mesh(&specs);
        // Vertex 5 is the second vertex of the second particle (index 4..7).
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else {
            panic!("COLOR must be Float32x4");
        };
        let expected = [1.0_f32, 11.0, 0.5, 2.0]; // birth=1, life=10+1=11, size0=0.5, size1=2.0
        for j in 0..4 {
            assert!(
                (colors[5][j] - expected[j]).abs() < 1e-6,
                "color[5][{j}] = {}, expected {}",
                colors[5][j],
                expected[j]
            );
        }
    }

    #[test]
    fn empty_input_gives_zero_vertices() {
        let mesh = build_particle_mesh(&[]);
        assert_eq!(mesh.count_vertices(), 0);
    }
}
