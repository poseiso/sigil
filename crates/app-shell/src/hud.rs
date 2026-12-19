use renderer_core::{
    BuiltinModel, DEFAULT_PBR_WGSL, IRIDESCENT_SHADER_WGSL, NORMALS_SHADER_WGSL, Renderer,
};

pub struct HudState {
    pub show_controls: bool,
    pub show_shader_editor: bool,
    pub smoothed_fps: f32,
    pub shader_source: String,
    pub shader_status: Option<Result<String, String>>,
    pub model_status: Option<String>,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            show_controls: true,
            show_shader_editor: false,
            smoothed_fps: 60.0,
            shader_source: DEFAULT_PBR_WGSL.to_string(),
            shader_status: Some(Ok("Default PBR shader active".to_string())),
            model_status: None,
        }
    }
}

impl HudState {
    pub fn record_frame_time(&mut self, dt_seconds: f32) {
        if dt_seconds > 1e-5 {
            let instant_fps = 1.0 / dt_seconds;
            self.smoothed_fps = self.smoothed_fps * 0.9 + instant_fps * 0.1;
        }
    }

    pub fn set_model_status(&mut self, msg: impl Into<String>) {
        self.model_status = Some(msg.into());
    }

    pub fn set_shader_result(&mut self, res: Result<(), String>) {
        self.shader_status = Some(match res {
            Ok(()) => Ok("Compiled & attached to model".to_string()),
            Err(err) => Err(err),
        });
    }

    /// Draw the HUD and return an optional WGSL shader string to compile & attach.
    pub fn draw(&mut self, ctx: &egui::Context, renderer: &mut Renderer) -> Option<String> {
        let mut pending_shader: Option<String> = None;

        // Clear Android's status bar / camera cutout on mobile; compact padding on desktop.
        let top_inset = if cfg!(target_os = "android") {
            46.0
        } else {
            12.0
        };

        egui::Area::new(egui::Id::new("sigil_top_bar"))
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, top_inset))
            .show(ctx, |ui| {
                egui::Frame::window(ui.style())
                    .fill(egui::Color32::from_rgba_unmultiplied(16, 18, 26, 220))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Sigil");
                            ui.separator();
                            ui.label(format!("{:.0} FPS", self.smoothed_fps));
                            ui.separator();
                            if ui
                                .selectable_label(self.show_controls, "Scene")
                                .clicked()
                            {
                                self.show_controls = !self.show_controls;
                                if cfg!(target_os = "android") && self.show_controls {
                                    self.show_shader_editor = false;
                                }
                            }
                            if ui
                                .selectable_label(self.show_shader_editor, "Shader")
                                .clicked()
                            {
                                self.show_shader_editor = !self.show_shader_editor;
                                if cfg!(target_os = "android") && self.show_shader_editor {
                                    self.show_controls = false;
                                }
                            }
                        });
                    });
            });

        if self.show_controls {
            egui::Window::new("Scene & PBR")
                .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -24.0))
                .collapsible(false)
                .resizable(false)
                .frame(
                    egui::Frame::window(&ctx.global_style())
                        .fill(egui::Color32::from_rgba_unmultiplied(16, 18, 26, 228))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ctx, |ui| {
                    let (verts, tris) = renderer.model_stats();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {} tris ({} verts)",
                            renderer.model_name(),
                            tris,
                            verts
                        ))
                        .small(),
                    );
                    ui.label(
                        egui::RichText::new(renderer.adapter_summary())
                            .small()
                            .weak(),
                    );

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Model:");
                        let current = renderer.active_builtin();
                        for preset in BuiltinModel::ALL {
                            if ui
                                .selectable_label(current == Some(preset), preset.label())
                                .clicked()
                            {
                                renderer.load_builtin(preset);
                                self.model_status = None;
                            }
                        }
                    });
                    if let Some(status) = &self.model_status {
                        ui.label(egui::RichText::new(status).small().weak());
                    } else if !cfg!(target_os = "android") {
                        ui.label(
                            egui::RichText::new("Tip: drop a .glb / .gltf file onto this window")
                                .small()
                                .weak(),
                        );
                    }

                    ui.separator();
                    ui.add(
                        egui::Slider::new(&mut renderer.settings.metallic, 0.0..=1.0)
                            .text("Metallic"),
                    );
                    ui.add(
                        egui::Slider::new(&mut renderer.settings.roughness, 0.05..=1.0)
                            .text("Roughness"),
                    );
                    ui.add(
                        egui::Slider::new(&mut renderer.settings.exposure, 0.4..=2.2)
                            .text("Exposure"),
                    );

                    ui.separator();
                    ui.checkbox(&mut renderer.settings.auto_rotate, "Auto-rotate");
                    ui.add(
                        egui::Slider::new(
                            &mut renderer.settings.light_azimuth,
                            -std::f32::consts::PI..=std::f32::consts::PI,
                        )
                        .text("Light yaw"),
                    );
                    ui.add(
                        egui::Slider::new(&mut renderer.settings.light_elevation, -0.5..=1.5)
                            .text("Light pitch"),
                    );

                    ui.horizontal(|ui| {
                        ui.label("Albedo");
                        ui.color_edit_button_rgb(&mut renderer.settings.base_tint);
                        ui.label("Bg");
                        ui.color_edit_button_rgb(&mut renderer.settings.clear_color);
                        if ui.button("Reset Cam").clicked() {
                            renderer.camera.reset();
                        }
                    });
                });
        }

        if self.show_shader_editor {
            egui::Window::new("WGSL Shader Editor")
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -24.0))
                .default_width(360.0)
                .collapsible(false)
                .resizable(true)
                .frame(
                    egui::Frame::window(&ctx.global_style())
                        .fill(egui::Color32::from_rgba_unmultiplied(16, 18, 26, 236))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Presets:");
                        if ui.button("PBR").clicked() {
                            self.shader_source = DEFAULT_PBR_WGSL.to_string();
                            pending_shader = Some(self.shader_source.clone());
                        }
                        if ui.button("Iridescent").clicked() {
                            self.shader_source = IRIDESCENT_SHADER_WGSL.to_string();
                            pending_shader = Some(self.shader_source.clone());
                        }
                        if ui.button("Normals").clicked() {
                            self.shader_source = NORMALS_SHADER_WGSL.to_string();
                            pending_shader = Some(self.shader_source.clone());
                        }
                    });

                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.shader_source)
                                    .code_editor()
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(14),
                            );
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Apply Shader").clicked() {
                            pending_shader = Some(self.shader_source.clone());
                        }
                        if let Some(status) = &self.shader_status {
                            match status {
                                Ok(msg) => {
                                    ui.label(
                                        egui::RichText::new(msg)
                                            .small()
                                            .color(egui::Color32::from_rgb(110, 220, 150)),
                                    );
                                }
                                Err(err) => {
                                    ui.label(
                                        egui::RichText::new(err)
                                            .small()
                                            .color(egui::Color32::from_rgb(245, 110, 110)),
                                    );
                                }
                            }
                        }
                    });
                });
        }

        pending_shader
    }
}
