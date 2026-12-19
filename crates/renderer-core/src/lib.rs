pub mod camera;
pub mod gpu;
pub mod pipeline;
pub mod scene;

use glam::{Mat4, Vec3};

pub use camera::OrbitCamera;
pub use pipeline::{DEFAULT_PBR_WGSL, IRIDESCENT_SHADER_WGSL, NORMALS_SHADER_WGSL};
pub use scene::{BuiltinModel, GpuModel, MaterialData, ModelData, TextureData, Vertex};

use gpu::GpuContext;
use pipeline::{FrameUniforms, ScenePipeline};

/// Interactive scene and PBR material parameters controlled by any UI shell.
#[derive(Debug, Clone)]
pub struct SceneSettings {
    pub clear_color: [f32; 3],
    pub base_tint: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub exposure: f32,
    pub light_azimuth: f32,
    pub light_elevation: f32,
    pub auto_rotate: bool,
    pub rotation_speed: f32,
}

impl Default for SceneSettings {
    fn default() -> Self {
        Self {
            clear_color: [0.06, 0.07, 0.11],
            base_tint: [0.92, 0.95, 1.0],
            metallic: 0.72,
            roughness: 0.22,
            exposure: 1.05,
            light_azimuth: 0.75,
            light_elevation: 0.85,
            auto_rotate: true,
            rotation_speed: 0.45,
        }
    }
}

/// UI- and platform-agnostic WebGPU renderer facade.
pub struct Renderer {
    gpu: GpuContext,
    pipeline: ScenePipeline,
    model: GpuModel,
    active_builtin: Option<BuiltinModel>,
    pub camera: OrbitCamera,
    pub settings: SceneSettings,
    model_angle: f32,
    elapsed_seconds: f32,
}

impl Renderer {
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let gpu = GpuContext::new(target, width, height).await?;
        let default_builtin = BuiltinModel::TorusKnot;
        let data = ModelData::from_builtin(default_builtin);
        let mut settings = SceneSettings::default();
        settings.base_tint = data.material.base_color;
        settings.metallic = data.material.metallic;
        settings.roughness = data.material.roughness;

        let model = GpuModel::from_data(&gpu.device, &gpu.queue, &data);
        let pipeline = ScenePipeline::new(&gpu.device, gpu.config.format, &model.albedo_view);

        Ok(Self {
            gpu,
            pipeline,
            model,
            active_builtin: Some(default_builtin),
            camera: OrbitCamera::default(),
            settings,
            model_angle: 0.0,
            elapsed_seconds: 0.0,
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

    pub fn model_name(&self) -> &str {
        &self.model.name
    }

    pub fn model_stats(&self) -> (u32, u32) {
        (self.model.vertex_count, self.model.index_count / 3)
    }

    pub fn active_builtin(&self) -> Option<BuiltinModel> {
        self.active_builtin
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    pub fn update(&mut self, dt_seconds: f32) {
        self.elapsed_seconds += dt_seconds;
        if self.settings.auto_rotate {
            self.model_angle = (self.model_angle + dt_seconds * self.settings.rotation_speed)
                % std::f32::consts::TAU;
        }
    }

    pub fn load_builtin(&mut self, preset: BuiltinModel) {
        let data = ModelData::from_builtin(preset);
        self.apply_model_data(&data);
        self.active_builtin = Some(preset);
    }

    pub fn load_gltf_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let data = ModelData::from_gltf_bytes(name, bytes)?;
        self.apply_model_data(&data);
        self.active_builtin = None;
        self.camera.reset();
        Ok(())
    }

    fn apply_model_data(&mut self, data: &ModelData) {
        self.model = GpuModel::from_data(&self.gpu.device, &self.gpu.queue, data);
        self.pipeline
            .rebind_albedo(&self.gpu.device, &self.model.albedo_view);
        self.settings.base_tint = data.material.base_color;
        self.settings.metallic = data.material.metallic;
        self.settings.roughness = data.material.roughness;
    }

    /// Safely compile and attach a WGSL shader to the active 3D model.
    pub async fn try_reload_shader(&mut self, wgsl_source: &str) -> Result<(), String> {
        self.pipeline
            .try_reload_shader(&self.gpu.device, self.gpu.config.format, wgsl_source)
            .await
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
        let eye = self.camera.eye_position();
        let model = Mat4::from_rotation_y(self.model_angle)
            * Mat4::from_rotation_x(self.model_angle * 0.25);

        let az = self.settings.light_azimuth;
        let el = self.settings.light_elevation;
        let light_dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos()).normalize();

        let uniforms = FrameUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            model: model.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            light_dir: [light_dir.x, light_dir.y, light_dir.z, 0.0],
            base_color: [
                self.settings.base_tint[0],
                self.settings.base_tint[1],
                self.settings.base_tint[2],
                1.0,
            ],
            pbr_params: [
                self.settings.metallic,
                self.settings.roughness,
                self.settings.exposure,
                self.elapsed_seconds,
            ],
        };
        self.gpu.queue.write_buffer(
            &self.pipeline.uniform_buffer,
            0,
            bytemuck::bytes_of(&uniforms),
        );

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
            pass.set_vertex_buffer(0, self.model.vertex_buffer.slice(..));
            pass.set_index_buffer(self.model.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.model.index_count, 0, 0..1);
        }

        overlay(&self.gpu.device, &self.gpu.queue, &mut encoder, &view);

        self.gpu.queue.submit(std::iter::once(encoder.finish()));
        surface_texture.present();
        Ok(())
    }
}
