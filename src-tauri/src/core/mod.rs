mod process;
mod state;
#[cfg(target_os = "windows")]
mod windows_job;

pub use state::{CoreManager, CoreStatus};
