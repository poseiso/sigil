pub mod camera;
pub mod gpu;
pub mod pipeline;
pub mod scene;

use glam::{Mat4, Vec3};

pub use camera::OrbitCamera;
pub use pipeline::DEFAULT_SHADER_WGSL;
pub use scene::{GpuMesh, MeshData, Vertex};

use gpu::GpuContext;
use pipeline::{FrameUniforms, ScenePipeline};

/// Interactive scene parameters controlled by any UI shell (egui, Compose, Web, etc.).
#[derive(Debug, Clone)]
pub struct SceneSettings {
    pub clear_color: [f32; 3],
    pub base_tint: [f32; 3],
    pub light_azimuth: f32,
    pub light_elevation: f32,
    pub auto_rotate: bool,
    pub rotation_speed: f32,
}

impl Default for SceneSettings {
    fn default() -> Self {
        Self {
            clear_color: [0.08, 0.09, 0.12],
            base_tint: [1.0, 1.0, 1.0],
            light_azimuth: 0.8,
            light_elevation: 0.9,
            auto_rotate: true,
            rotation_speed: 0.65,
        }
    }
}

/// UI- and platform-agnostic WebGPU renderer facade.
pub struct Renderer {
    gpu: GpuContext,
    pipeline: ScenePipeline,
    mesh: GpuMesh,
    pub camera: OrbitCamera,
    pub settings: SceneSettings,
    model_angle: f32,
}

impl Renderer {
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let gpu = GpuContext::new(target, width, height).await?;
        let pipeline = ScenePipeline::new(&gpu.device, gpu.config.format);
        let mesh = GpuMesh::from_data(&gpu.device, "default-cube", &MeshData::cube());

        Ok(Self {
            gpu,
            pipeline,
            mesh,
            camera: OrbitCamera::default(),
            settings: SceneSettings::default(),
            model_angle: 0.0,
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.gpu.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.gpu.queue
    }

    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.gpu.config.format
    }

    pub fn size(&self) -> (u32, u32) {
        (self.gpu.config.width, self.gpu.config.height)
    }

    pub fn adapter_summary(&self) -> String {
        format!("{} ({})", self.gpu.adapter_name, self.gpu.backend_name)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    pub fn update(&mut self, dt_seconds: f32) {
        if self.settings.auto_rotate {
            self.model_angle = (self.model_angle + dt_seconds * self.settings.rotation_speed)
                % std::f32::consts::TAU;
        }
    }

    pub fn load_gltf_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let data = MeshData::from_gltf_bytes(bytes)?;
        self.mesh = GpuMesh::from_data(&self.gpu.device, "gltf-mesh", &data);
        Ok(())
    }

    pub fn reload_shader(&mut self, wgsl_source: &str) {
        self.pipeline
            .reload_shader(&self.gpu.device, self.gpu.config.format, wgsl_source);
    }

    /// Render the 3D scene and let an optional external overlay (such as `egui-wgpu`)
    /// record draw commands onto the same swapchain view before presentation.
    pub fn render_with_overlay<F>(&mut self, overlay: F) -> Result<(), String>
    where
        F: FnOnce(&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::TextureView),
    {
        let surface_texture = match self.gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.gpu.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("wgpu surface validation error".to_string());
            }
        };

        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let aspect = self.gpu.config.width as f32 / self.gpu.config.height.max(1) as f32;
        let view_proj = self.camera.view_proj(aspect);
        let model = Mat4::from_rotation_y(self.model_angle)
            * Mat4::from_rotation_x(self.model_angle * 0.35);

        let az = self.settings.light_azimuth;
        let el = self.settings.light_elevation;
        let light_dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos()).normalize();

        let uniforms = FrameUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            light_dir: [light_dir.x, light_dir.y, light_dir.z, 0.0],
            base_color: [
                self.settings.base_tint[0],
                self.settings.base_tint[1],
                self.settings.base_tint[2],
                1.0,
            ],
        };
        self.gpu
            .queue
            .write_buffer(&self.pipeline.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));

        let mut encoder =
            self.gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame-encoder"),
                });

        {
            let clear = self.settings.clear_color;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.gpu.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_pipeline(&self.pipeline.render_pipeline);
            pass.set_bind_group(0, &self.pipeline.bind_group, &[]);
            pass.set_vertex_buffer(0, self.mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(self.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.mesh.index_count, 0, 0..1);
        }

        overlay(&self.gpu.device, &self.gpu.queue, &mut encoder, &view);

        self.gpu.queue.submit(std::iter::once(encoder.finish()));
        surface_texture.present();
        Ok(())
    }
}
