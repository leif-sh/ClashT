mod tray;
mod window;

pub use tray::setup_tray;
pub use window::{handle_close_request, hide_main_window, show_main_window};
