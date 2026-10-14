mod tray;
mod window;

pub use tray::setup_tray;
pub(crate) use window::{emit_window_visibility, window_visibility};
pub use window::{handle_close_request, hide_main_window, show_main_window};
