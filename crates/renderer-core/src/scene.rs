use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec2, Vec3};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
}

impl Vertex {
    const ATTRIBS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x3,
    ];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// Built-in procedural 3D showcase models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinModel {
    TorusKnot,
    UvSphere,
    CrystalPrism,
}

impl BuiltinModel {
    pub const ALL: [Self; 3] = [Self::TorusKnot, Self::UvSphere, Self::CrystalPrism];

    pub fn label(self) -> &'static str {
        match self {
            Self::TorusKnot => "Torus Knot",
            Self::UvSphere => "UV Sphere",
            Self::CrystalPrism => "Crystal Prism",
        }
    }
}

/// RGBA8 texture image ready to upload to `wgpu`.
#[derive(Debug, Clone)]
pub struct TextureData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl TextureData {
    pub fn white_1x1() -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        }
    }
}

/// PBR material factors extracted from glTF or preset defaults.
#[derive(Debug, Clone)]
pub struct MaterialData {
    pub base_color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub albedo_texture: TextureData,
}

impl Default for MaterialData {
    fn default() -> Self {
        Self {
            base_color: [0.85, 0.88, 0.96],
            metallic: 0.65,
            roughness: 0.25,
            albedo_texture: TextureData::white_1x1(),
        }
    }
}

/// CPU-side 3D model bundle (geometry + primary PBR material).
#[derive(Debug, Clone)]
pub struct ModelData {
    pub name: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material: MaterialData,
}

impl ModelData {
    pub fn from_builtin(model: BuiltinModel) -> Self {
        match model {
            BuiltinModel::TorusKnot => Self::torus_knot(160, 32),
            BuiltinModel::UvSphere => Self::uv_sphere(64, 32),
            BuiltinModel::CrystalPrism => Self::crystal_prism(),
        }
    }

    /// High-resolution (p=2, q=3) parametric Torus Knot — ideal default geometry for
    /// inspecting PBR reflections, curvature, Fresnel, and custom WGSL shaders.
    pub fn torus_knot(tubular_segments: u32, radial_segments: u32) -> Self {
        let p = 2.0_f32;
        let q = 3.0_f32;
        let major_radius = 0.58_f32;
        let minor_radius = 0.24_f32;
        let tube_radius = 0.16_f32;

        let curve_point = |t: f32| -> Vec3 {
            let r = major_radius + minor_radius * (q * t).cos();
            Vec3::new(r * (p * t).cos(), minor_radius * (q * t).sin(), r * (p * t).sin())
        };

        let mut vertices =
            Vec::with_capacity(((tubular_segments + 1) * (radial_segments + 1)) as usize);
        let mut indices = Vec::with_capacity((tubular_segments * radial_segments * 6) as usize);

        for i in 0..=tubular_segments {
            let u = i as f32 / tubular_segments as f32;
            let t = u * std::f32::consts::TAU;
            let eps = 1e-3;
            let pos = curve_point(t);
            let next = curve_point(t + eps);
            let prev = curve_point(t - eps);

            let tangent = (next - prev).normalize_or_zero();
            let up_hint = if tangent.y.abs() > 0.95 {
                Vec3::X
            } else {
                Vec3::Y
            };
            let binormal = tangent.cross(up_hint).normalize_or_zero();
            let normal_frame = binormal.cross(tangent).normalize_or_zero();

            for j in 0..=radial_segments {
                let v = j as f32 / radial_segments as f32;
                let phi = v * std::f32::consts::TAU;
                let n = (normal_frame * phi.cos() + binormal * phi.sin()).normalize_or_zero();
                let vert_pos = pos + n * tube_radius;

                // Subtle iridescent vertex tint matching Sigil's cyan/violet/coral palette
                let wave = (t * 1.5 + phi * 0.5).sin() * 0.5 + 0.5;
                let color = [
                    0.55 + 0.35 * wave,
                    0.78 + 0.15 * (1.0 - wave),
                    0.95 - 0.25 * wave,
                ];

                vertices.push(Vertex {
                    position: vert_pos.to_array(),
                    normal: n.to_array(),
                    uv: [u * 6.0, v],
                    color,
                });
            }
        }

        let stride = radial_segments + 1;
        for i in 0..tubular_segments {
            for j in 0..radial_segments {
                let a = i * stride + j;
                let b = (i + 1) * stride + j;
                let c = (i + 1) * stride + (j + 1);
                let d = i * stride + (j + 1);
                indices.extend_from_slice(&[a, d, b, b, d, c]);
            }
        }

        let mut model = Self {
            name: "Torus Knot".to_string(),
            vertices,
            indices,
            material: MaterialData {
                base_color: [0.92, 0.95, 1.0],
                metallic: 0.72,
                roughness: 0.22,
                albedo_texture: TextureData::white_1x1(),
            },
        };
        model.normalize_bounds();
        model
    }

    /// Smooth UV sphere for classic PBR material-ball testing.
    pub fn uv_sphere(segments: u32, rings: u32) -> Self {
        let mut vertices = Vec::with_capacity(((segments + 1) * (rings + 1)) as usize);
        let mut indices = Vec::with_capacity((segments * rings * 6) as usize);

        for y in 0..=rings {
            let v = y as f32 / rings as f32;
            let theta = v * std::f32::consts::PI;
            let sin_t = theta.sin();
            let cos_t = theta.cos();

            for x in 0..=segments {
                let u = x as f32 / segments as f32;
                let phi = u * std::f32::consts::TAU;
                let n = Vec3::new(sin_t * phi.cos(), cos_t, sin_t * phi.sin());
                let pos = n * 0.9;
                vertices.push(Vertex {
                    position: pos.to_array(),
                    normal: n.to_array(),
                    uv: [u, v],
                    color: [1.0, 1.0, 1.0],
                });
            }
        }

        let stride = segments + 1;
        for y in 0..rings {
            for x in 0..segments {
                let a = y * stride + x;
                let b = (y + 1) * stride + x;
                let c = (y + 1) * stride + (x + 1);
                let d = y * stride + (x + 1);
                indices.extend_from_slice(&[a, d, b, b, d, c]);
            }
        }

        Self {
            name: "UV Sphere".to_string(),
            vertices,
            indices,
            material: MaterialData {
                base_color: [0.95, 0.76, 0.48],
                metallic: 0.85,
                roughness: 0.20,
                albedo_texture: TextureData::white_1x1(),
            },
        }
    }

    /// Faceted double-pyramid crystal prism inspired by Sigil's emblem.
    pub fn crystal_prism() -> Self {
        let sides = 6_usize;
        let radius = 0.68_f32;
        let half_h = 0.42_f32;
        let tip_h = 0.98_f32;

        let top_tip = Vec3::new(0.0, tip_h, 0.0);
        let bot_tip = Vec3::new(0.0, -tip_h, 0.0);

        let mut upper = Vec::with_capacity(sides);
        let mut lower = Vec::with_capacity(sides);
        for i in 0..sides {
            let a = (i as f32 / sides as f32) * std::f32::consts::TAU;
            upper.push(Vec3::new(radius * a.cos(), half_h, radius * a.sin()));
            lower.push(Vec3::new(radius * a.cos(), -half_h, radius * a.sin()));
        }

        let palette = [
            [0.42, 0.85, 0.98],
            [0.48, 0.90, 0.76],
            [0.64, 0.68, 0.98],
            [0.98, 0.66, 0.44],
            [0.90, 0.56, 0.72],
            [0.52, 0.78, 0.96],
        ];

        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let mut push_tri = |a: Vec3, b: Vec3, c: Vec3, color: [f32; 3]| {
            let n = (b - a).cross(c - a).normalize_or_zero();
            let base = vertices.len() as u32;
            for (p, uv) in [(a, [0.0, 0.0]), (b, [1.0, 0.0]), (c, [0.5, 1.0])] {
                vertices.push(Vertex {
                    position: p.to_array(),
                    normal: n.to_array(),
                    uv,
                    color,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        };

        for i in 0..sides {
            let j = (i + 1) % sides;
            let c = palette[i % palette.len()];
            // Upper cap
            push_tri(top_tip, upper[j], upper[i], c);
            // Side quad (2 tris)
            push_tri(upper[i], upper[j], lower[j], c);
            push_tri(upper[i], lower[j], lower[i], c);
            // Lower cap
            push_tri(bot_tip, lower[i], lower[j], c);
        }

        Self {
            name: "Crystal Prism".to_string(),
            vertices,
            indices,
            material: MaterialData {
                base_color: [0.95, 0.97, 1.0],
                metallic: 0.55,
                roughness: 0.16,
                albedo_texture: TextureData::white_1x1(),
            },
        }
    }

    /// Load a `.glb` or self-contained `.gltf` byte slice with full scene node transforms,
    /// PBR material factors, embedded base-color texture, and automatic bounding-box normalization.
    pub fn from_gltf_bytes(name: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        let (document, buffers, images) =
            gltf::import_slice(bytes).map_err(|e| format!("glTF import failed: {e}"))?;

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut material = MaterialData::default();
        let mut captured_material = false;

        let visit_node = |node: &gltf::Node<'_>,
                              parent_xform: Mat4,
                              vertices: &mut Vec<Vertex>,
                              indices: &mut Vec<u32>,
                              material: &mut MaterialData,
                              captured_material: &mut bool| {
            fn recurse(
                node: &gltf::Node<'_>,
                parent_xform: Mat4,
                buffers: &[gltf::buffer::Data],
                images: &[gltf::image::Data],
                vertices: &mut Vec<Vertex>,
                indices: &mut Vec<u32>,
                material: &mut MaterialData,
                captured_material: &mut bool,
            ) {
                let local = Mat4::from_cols_array_2d(&node.transform().matrix());
                let world = parent_xform * local;
                let normal_mat = Mat3::from_mat4(world).inverse().transpose();

                if let Some(mesh) = node.mesh() {
                    for primitive in mesh.primitives() {
                        if primitive.mode() != gltf::mesh::Mode::Triangles {
                            continue;
                        }

                        let pbr = primitive.material().pbr_metallic_roughness();
                        if !*captured_material {
                            let f = pbr.base_color_factor();
                            material.base_color = [f[0], f[1], f[2]];
                            material.metallic = pbr.metallic_factor();
                            material.roughness = pbr.roughness_factor();
                            if let Some(info) = pbr.base_color_texture() {
                                let img_idx = info.texture().source().index();
                                if let Some(img) = images.get(img_idx) {
                                    material.albedo_texture = gltf_image_to_rgba(img);
                                }
                            }
                            *captured_material = true;
                        }

                        let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
                        let Some(positions_iter) = reader.read_positions() else {
                            continue;
                        };
                        let positions: Vec<[f32; 3]> = positions_iter.collect();
                        let normals: Vec<[f32; 3]> = reader
                            .read_normals()
                            .map(|it| it.collect())
                            .unwrap_or_default();
                        let uvs: Vec<[f32; 2]> = reader
                            .read_tex_coords(0)
                            .map(|tc| tc.into_f32().collect())
                            .unwrap_or_default();
                        let colors: Vec<[f32; 3]> = reader
                            .read_colors(0)
                            .map(|c| c.into_rgb_f32().collect())
                            .unwrap_or_default();

                        let base = vertices.len() as u32;
                        for (i, pos) in positions.iter().enumerate() {
                            let wp = world.transform_point3(Vec3::from_array(*pos));
                            let wn = normals
                                .get(i)
                                .map(|n| (normal_mat * Vec3::from_array(*n)).normalize_or_zero())
                                .unwrap_or(Vec3::Y);
                            let uv = uvs.get(i).copied().unwrap_or(Vec2::ZERO.to_array());
                            let col = colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0]);
                            vertices.push(Vertex {
                                position: wp.to_array(),
                                normal: wn.to_array(),
                                uv,
                                color: col,
                            });
                        }

                        let start_idx = indices.len();
                        if let Some(read_indices) = reader.read_indices() {
                            indices.extend(read_indices.into_u32().map(|idx| base + idx));
                        } else {
                            let count = positions.len() as u32;
                            indices.extend(base..(base + count));
                        }

                        // Compute smooth fallback normals when the glTF omitted NORMAL attributes.
                        if normals.is_empty() {
                            let mut accum = vec![Vec3::ZERO; positions.len()];
                            for tri in indices[start_idx..].chunks_exact(3) {
                                let i0 = (tri[0] - base) as usize;
                                let i1 = (tri[1] - base) as usize;
                                let i2 = (tri[2] - base) as usize;
                                if i0 < positions.len()
                                    && i1 < positions.len()
                                    && i2 < positions.len()
                                {
                                    let p0 = Vec3::from_array(vertices[tri[0] as usize].position);
                                    let p1 = Vec3::from_array(vertices[tri[1] as usize].position);
                                    let p2 = Vec3::from_array(vertices[tri[2] as usize].position);
                                    let face_n = (p1 - p0).cross(p2 - p0);
                                    accum[i0] += face_n;
                                    accum[i1] += face_n;
                                    accum[i2] += face_n;
                                }
                            }
                            for (i, n) in accum.into_iter().enumerate() {
                                vertices[base as usize + i].normal =
                                    n.normalize_or(Vec3::Y).to_array();
                            }
                        }
                    }
                }

                for child in node.children() {
                    recurse(
                        &child,
                        world,
                        buffers,
                        images,
                        vertices,
                        indices,
                        material,
                        captured_material,
                    );
                }
            }

            recurse(
                node,
                parent_xform,
                &buffers,
                &images,
                vertices,
                indices,
                material,
                captured_material,
            );
        };

        if let Some(scene) = document.default_scene().or_else(|| document.scenes().next()) {
            for node in scene.nodes() {
                visit_node(
                    &node,
                    Mat4::IDENTITY,
                    &mut vertices,
                    &mut indices,
                    &mut material,
                    &mut captured_material,
                );
            }
        }

        if vertices.is_empty() || indices.is_empty() {
            return Err("glTF contained no triangle mesh primitives".to_string());
        }

        let mut model = Self {
            name: name.into(),
            vertices,
            indices,
            material,
        };
        model.normalize_bounds();
        Ok(model)
    }

    /// Center geometry at the origin and scale its largest extent to radius ~1.0
    /// so any imported or procedural model frames nicely in the camera.
    pub fn normalize_bounds(&mut self) {
        if self.vertices.is_empty() {
            return;
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in &self.vertices {
            let p = Vec3::from_array(v.position);
            min = min.min(p);
            max = max.max(p);
        }
        let center = (min + max) * 0.5;
        let extent = (max - min).max_element();
        let scale = if extent > 1e-5 { 1.85 / extent } else { 1.0 };

        for v in &mut self.vertices {
            let p = (Vec3::from_array(v.position) - center) * scale;
            v.position = p.to_array();
        }
    }
}

fn gltf_image_to_rgba(img: &gltf::image::Data) -> TextureData {
    let rgba = match img.format {
        gltf::image::Format::R8G8B8A8 => img.pixels.clone(),
        gltf::image::Format::R8G8B8 => img
            .pixels
            .chunks_exact(3)
            .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
            .collect(),
        gltf::image::Format::R8 => img
            .pixels
            .iter()
            .flat_map(|&l| [l, l, l, 255])
            .collect(),
        gltf::image::Format::R8G8 => img
            .pixels
            .chunks_exact(2)
            .flat_map(|la| [la[0], la[0], la[0], la[1]])
            .collect(),
        _ => return TextureData::white_1x1(),
    };
    TextureData {
        width: img.width.max(1),
        height: img.height.max(1),
        rgba,
    }
}

/// GPU-resident mesh buffers + bound albedo texture.
pub struct GpuModel {
    pub name: String,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub vertex_count: u32,
    pub albedo_view: wgpu::TextureView,
}

impl GpuModel {
    pub fn from_data(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &ModelData,
    ) -> Self {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-vertices", data.name)),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}-indices", data.name)),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let tex = &data.material.albedo_texture;
        let size = wgpu::Extent3d {
            width: tex.width.max(1),
            height: tex.height.max(1),
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("{}-albedo", data.name)),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &tex.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size.width),
                rows_per_image: Some(size.height),
            },
            size,
        );
        let albedo_view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            name: data.name.clone(),
            vertex_buffer,
            index_buffer,
            index_count: data.indices.len() as u32,
            vertex_count: data.vertices.len() as u32,
            albedo_view,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_models_have_valid_topology_and_normalized_bounds() {
        for preset in BuiltinModel::ALL {
            let model = ModelData::from_builtin(preset);
            assert!(!model.vertices.is_empty());
            assert!(!model.indices.is_empty());
            assert!(model
                .indices
                .iter()
                .all(|&idx| (idx as usize) < model.vertices.len()));

            for v in &model.vertices {
                let p = Vec3::from_array(v.position);
                assert!(p.is_finite());
                assert!(p.length() < 2.2, "{} vertex out of bounds: {:?}", model.name, p);
            }

            // Verify triangle winding matches outward vertex normals (CCW front faces).
            let mut aligned = 0usize;
            let mut total = 0usize;
            for tri in model.indices.chunks_exact(3) {
                let v0 = &model.vertices[tri[0] as usize];
                let v1 = &model.vertices[tri[1] as usize];
                let v2 = &model.vertices[tri[2] as usize];
                let p0 = Vec3::from_array(v0.position);
                let p1 = Vec3::from_array(v1.position);
                let p2 = Vec3::from_array(v2.position);
                let face = (p1 - p0).cross(p2 - p0);
                if face.length_squared() < 1e-10 {
                    continue;
                }
                let avg_n = (Vec3::from_array(v0.normal)
                    + Vec3::from_array(v1.normal)
                    + Vec3::from_array(v2.normal))
                .normalize_or_zero();
                total += 1;
                if face.dot(avg_n) > 0.0 {
                    aligned += 1;
                }
            }
            assert_eq!(
                aligned, total,
                "{} has inverted triangle winding ({aligned}/{total} outward)",
                model.name
            );
        }
    }
}
