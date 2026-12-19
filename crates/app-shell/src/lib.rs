mod hud;
mod input;

use std::sync::Arc;
use std::time::Instant;

use renderer_core::Renderer;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::hud::HudState;
use crate::input::CameraInput;

struct ActiveWindowState {
    window: Arc<Window>,
    renderer: Renderer,
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    last_frame: Instant,
}

pub struct SigilApp {
    state: Option<ActiveWindowState>,
    input: CameraInput,
    hud: HudState,
}

impl Default for SigilApp {
    fn default() -> Self {
        Self {
            state: None,
            input: CameraInput::default(),
            hud: HudState::default(),
        }
    }
}

impl SigilApp {
    fn init_window(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("Sigil — WebGPU Sandbox")
            .with_inner_size(winit::dpi::LogicalSize::new(1120.0, 720.0));

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create winit window"),
        );

        let size = window.inner_size();
        let renderer = futures_lite::future::block_on(Renderer::new(
            Arc::clone(&window),
            size.width.max(1),
            size.height.max(1),
        ))
        .expect("Failed to initialize Sigil wgpu renderer");

        log::info!(
            "Sigil renderer ready: {} ({}x{})",
            renderer.adapter_summary(),
            size.width,
            size.height
        );

        let egui_ctx = egui::Context::default();
        configure_dark_theme(&egui_ctx);

        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(renderer.device().limits().max_texture_dimension_2d as usize),
        );

        let egui_renderer = egui_wgpu::Renderer::new(
            renderer.device(),
            renderer.surface_format(),
            egui_wgpu::RendererOptions {
                depth_stencil_format: None,
                msaa_samples: 1,
                dithering: true,
                predictable_texture_filtering: false,
            },
        );

        self.state = Some(ActiveWindowState {
            window,
            renderer,
            egui_ctx,
            egui_winit,
            egui_renderer,
            last_frame: Instant::now(),
        });
    }
}

impl ApplicationHandler for SigilApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_none() {
            self.init_window(event_loop);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Release the surface on Android suspend so resume recreates it cleanly.
        #[cfg(target_os = "android")]
        {
            self.state = None;
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };

        let egui_response = state.egui_winit.on_window_event(&state.window, &event);
        if egui_response.repaint {
            state.window.request_redraw();
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                state.renderer.resize(new_size.width, new_size.height);
                state.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.input.set_shift(mods.state().shift_key());
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button,
                ..
            } if !egui_response.consumed => {
                self.input.on_mouse_button(button, btn_state);
            }
            WindowEvent::CursorMoved { position, .. } if !egui_response.consumed => {
                if self
                    .input
                    .on_cursor_moved(position.x, position.y, &mut state.renderer.camera)
                {
                    state.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !egui_response.consumed => {
                self.input.on_mouse_wheel(delta, &mut state.renderer.camera);
                state.window.request_redraw();
            }
            WindowEvent::Touch(touch) if !egui_response.consumed => {
                if self.input.on_touch(&touch, &mut state.renderer.camera) {
                    state.window.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "model.glb".to_string());
                match std::fs::read(&path) {
                    Ok(bytes) => match state.renderer.load_gltf_bytes(&name, &bytes) {
                        Ok(()) => {
                            log::info!("Loaded glTF model: {name}");
                            self.hud.set_model_status(format!("Loaded {name}"));
                        }
                        Err(err) => {
                            log::error!("Failed to parse {name}: {err}");
                            self.hud.set_model_status(format!("Load failed: {err}"));
                        }
                    },
                    Err(err) => {
                        log::error!("Failed to read {}: {err}", path.display());
                        self.hud.set_model_status(format!("Read error: {err}"));
                    }
                }
                state.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - state.last_frame).as_secs_f32().min(0.1);
                state.last_frame = now;

                self.hud.record_frame_time(dt);
                state.renderer.update(dt);

                let mut pending_shader: Option<String> = None;
                let raw_input = state.egui_winit.take_egui_input(&state.window);
                let full_output = state.egui_ctx.run_ui(raw_input, |ctx| {
                    pending_shader = self.hud.draw(ctx, &mut state.renderer);
                });

                if let Some(wgsl) = pending_shader {
                    let result =
                        futures_lite::future::block_on(state.renderer.try_reload_shader(&wgsl));
                    self.hud.set_shader_result(result);
                }

                state
                    .egui_winit
                    .handle_platform_output(&state.window, full_output.platform_output);

                let clipped_primitives = state
                    .egui_ctx
                    .tessellate(full_output.shapes, full_output.pixels_per_point);

                let (width, height) = state.renderer.size();
                let screen_desc = egui_wgpu::ScreenDescriptor {
                    size_in_pixels: [width.max(1), height.max(1)],
                    pixels_per_point: full_output.pixels_per_point,
                };

                let egui_renderer = &mut state.egui_renderer;
                let textures_delta = full_output.textures_delta;

                if let Err(err) = state.renderer.render_with_overlay(|device, queue, encoder, view| {
                    for (id, delta) in &textures_delta.set {
                        egui_renderer.update_texture(device, queue, *id, delta);
                    }
                    egui_renderer.update_buffers(
                        device,
                        queue,
                        encoder,
                        &clipped_primitives,
                        &screen_desc,
                    );

                    let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("egui-overlay-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });

                    egui_renderer.render(
                        &mut render_pass.forget_lifetime(),
                        &clipped_primitives,
                        &screen_desc,
                    );

                    for id in &textures_delta.free {
                        egui_renderer.free_texture(id);
                    }
                }) {
                    log::error!("Frame render error: {err}");
                }

                state.window.request_redraw();
            }
            _ => {}
        }
    }
}

fn configure_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_shadow = egui::epaint::Shadow::NONE;
    ctx.set_visuals(visuals);
}

pub fn run_with_event_loop(event_loop: EventLoop<()>) {
    let mut app = SigilApp::default();
    if let Err(err) = event_loop.run_app(&mut app) {
        log::error!("Event loop terminated with error: {err}");
    }
}

pub fn run_desktop() {
    let event_loop = EventLoop::new().expect("Failed to create winit event loop");
    run_with_event_loop(event_loop);
}
