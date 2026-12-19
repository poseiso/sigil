use std::collections::HashMap;

use renderer_core::OrbitCamera;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase};

/// Unified mouse + multi-touch gesture handler for orbiting, panning, and zooming.
#[derive(Default)]
pub struct CameraInput {
    left_down: bool,
    right_down: bool,
    shift_down: bool,
    last_cursor: Option<(f64, f64)>,
    touches: HashMap<u64, (f64, f64)>,
    last_pinch_dist: Option<f64>,
    last_pinch_center: Option<(f64, f64)>,
}

impl CameraInput {
    pub fn set_shift(&mut self, pressed: bool) {
        self.shift_down = pressed;
    }

    pub fn on_mouse_button(&mut self, button: MouseButton, state: ElementState) {
        let pressed = state == ElementState::Pressed;
        match button {
            MouseButton::Left => self.left_down = pressed,
            MouseButton::Right | MouseButton::Middle => self.right_down = pressed,
            _ => {}
        }
        if !self.left_down && !self.right_down {
            self.last_cursor = None;
        }
    }

    pub fn on_cursor_moved(&mut self, x: f64, y: f64, camera: &mut OrbitCamera) -> bool {
        let mut changed = false;
        if let Some((lx, ly)) = self.last_cursor {
            let dx = (x - lx) as f32;
            let dy = (y - ly) as f32;
            if self.right_down || (self.left_down && self.shift_down) {
                camera.pan(dx, dy);
                changed = true;
            } else if self.left_down {
                camera.orbit(dx * 0.008, dy * 0.008);
                changed = true;
            }
        }
        if self.left_down || self.right_down {
            self.last_cursor = Some((x, y));
        }
        changed
    }

    pub fn on_mouse_wheel(&mut self, delta: MouseScrollDelta, camera: &mut OrbitCamera) {
        let scroll = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) * 0.02,
        };
        let factor = (1.0 - scroll * 0.1).clamp(0.5, 1.5);
        camera.zoom(factor);
    }

    pub fn on_touch(&mut self, touch: &Touch, camera: &mut OrbitCamera) -> bool {
        let pos = (touch.location.x, touch.location.y);
        match touch.phase {
            TouchPhase::Started => {
                self.touches.insert(touch.id, pos);
                self.reset_pinch();
                false
            }
            TouchPhase::Moved => {
                let prev = self.touches.insert(touch.id, pos);
                if self.touches.len() == 1 {
                    if let Some((lx, ly)) = prev {
                        camera.orbit((pos.0 - lx) as f32 * 0.007, (pos.1 - ly) as f32 * 0.007);
                        return true;
                    }
                    false
                } else if self.touches.len() >= 2 {
                    let mut iter = self.touches.values().copied();
                    if let (Some(a), Some(b)) = (iter.next(), iter.next()) {
                        let dist = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                        let center = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);

                        if let Some(prev_dist) = self.last_pinch_dist {
                            if dist > 1.0 {
                                camera.zoom((prev_dist / dist) as f32);
                            }
                        }
                        if let Some((cx, cy)) = self.last_pinch_center {
                            camera.pan((center.0 - cx) as f32, (center.1 - cy) as f32);
                        }

                        self.last_pinch_dist = Some(dist);
                        self.last_pinch_center = Some(center);
                        return true;
                    }
                    false
                } else {
                    false
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.touches.remove(&touch.id);
                self.reset_pinch();
                false
            }
        }
    }

    fn reset_pinch(&mut self) {
        self.last_pinch_dist = None;
        self.last_pinch_center = None;
    }
}
