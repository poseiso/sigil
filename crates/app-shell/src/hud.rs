use renderer_core::Renderer;

pub struct HudState {
    pub show_controls: bool,
    pub smoothed_fps: f32,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            show_controls: true,
            smoothed_fps: 60.0,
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

    pub fn draw(&mut self, ctx: &egui::Context, renderer: &mut Renderer) {
        egui::Area::new(egui::Id::new("sigil_top_bar"))
            .anchor(egui::Align2::LEFT_TOP, egui::vec2(12.0, 12.0))
            .show(ctx, |ui| {
                egui::Frame::window(ui.style())
                    .fill(egui::Color32::from_rgba_unmultiplied(18, 20, 26, 215))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Sigil");
                            ui.separator();
                            ui.label(format!("{:.0} FPS", self.smoothed_fps));
                            ui.separator();
                            if ui
                                .button(if self.show_controls {
                                    "Hide Panel"
                                } else {
                                    "Controls"
                                })
                                .clicked()
                            {
                                self.show_controls = !self.show_controls;
                            }
                        });
                    });
            });

        if !self.show_controls {
            return;
        }

        egui::Window::new("Scene & Camera")
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -12.0))
            .collapsible(false)
            .resizable(false)
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(egui::Color32::from_rgba_unmultiplied(18, 20, 26, 225))
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(renderer.adapter_summary())
                        .small()
                        .weak(),
                );
                ui.separator();

                ui.checkbox(&mut renderer.settings.auto_rotate, "Auto-rotate");
                ui.add_enabled(
                    renderer.settings.auto_rotate,
                    egui::Slider::new(&mut renderer.settings.rotation_speed, 0.0..=3.0)
                        .text("Speed"),
                );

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
                    ui.label("Tint");
                    ui.color_edit_button_rgb(&mut renderer.settings.base_tint);
                    ui.label("Bg");
                    ui.color_edit_button_rgb(&mut renderer.settings.clear_color);
                });

                ui.separator();
                if ui.button("Reset Camera").clicked() {
                    renderer.camera.reset();
                }
            });
    }
}
