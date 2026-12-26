//! Which graphics card draws the window, for Help > About.
use eframe::glow::{self, HasContext};

/// What the driver calls it, such as "AMD Radeon Graphics".
pub fn card(gl: &glow::Context) -> Option<String> {
    // SAFETY: only asks for a text that every OpenGL has. The window's own context is in use here.
    let name = unsafe { gl.get_parameter_string(glow::RENDERER) };
    let name = bridgecraft_core::fsutil::shown(name.trim());
    (!name.is_empty()).then_some(name)
}
