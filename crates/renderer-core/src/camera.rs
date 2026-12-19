use glam::{Mat4, Vec3};

/// Spherical orbit camera with portrait-aware FOV framing, pan, and zoom.
#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            distance: 3.1,
            yaw: 0.65,
            pitch: 0.35,
            fov_y_radians: 45.0_f32.to_radians(),
            near: 0.05,
            far: 200.0,
        }
    }
}

impl OrbitCamera {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Orbit around the target by screen-space deltas (radians).
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.yaw -= delta_yaw;
        let max_pitch = std::f32::consts::FRAC_PI_2 - 0.05;
        self.pitch = (self.pitch + delta_pitch).clamp(-max_pitch, max_pitch);
    }

    /// Pan target along the camera's local right/up axes.
    pub fn pan(&mut self, delta_x: f32, delta_y: f32) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.distance * 0.002;
        self.target += (-right * delta_x + up * delta_y) * scale;
    }

    /// Multiply distance by a zoom factor (< 1 zooms in, > 1 zooms out).
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.4, 80.0);
    }

    pub fn eye_position(&self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_pitch * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cos_pitch * self.yaw.cos(),
        );
        self.target + offset
    }

    /// Compute effective vertical FOV, widening smoothly in portrait mode so
    /// 3D models never crop horizontally on narrow mobile screens.
    pub fn effective_fov_y(&self, aspect: f32) -> f32 {
        let aspect = aspect.max(0.01);
        if aspect < 1.0 {
            let half_tan = (self.fov_y_radians * 0.5).tan() / aspect.max(0.52);
            (2.0 * half_tan.atan()).min(85.0_f32.to_radians())
        } else {
            self.fov_y_radians
        }
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.01);
        let view = Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(self.effective_fov_y(aspect), aspect, self.near, self.far);
        proj * view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_clamps_pitch_below_poles() {
        let mut cam = OrbitCamera::default();
        cam.orbit(0.0, 10.0);
        assert!(cam.pitch < std::f32::consts::FRAC_PI_2);
        cam.orbit(0.0, -20.0);
        assert!(cam.pitch > -std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn zoom_stays_within_bounds() {
        let mut cam = OrbitCamera::default();
        cam.zoom(0.0001);
        assert!(cam.distance >= 0.4);
        cam.zoom(10_000.0);
        assert!(cam.distance <= 80.0);
    }

    #[test]
    fn eye_distance_matches_configured_radius() {
        let cam = OrbitCamera::default();
        let dist = (cam.eye_position() - cam.target).length();
        assert!((dist - cam.distance).abs() < 1e-4);
    }

    #[test]
    fn portrait_aspect_widens_fov_for_mobile_framing() {
        let cam = OrbitCamera::default();
        assert!(cam.effective_fov_y(0.45) > cam.effective_fov_y(1.6));
    }
}
