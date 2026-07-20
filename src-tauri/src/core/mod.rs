pub(crate) mod adapter;
mod process;
mod state;
#[cfg(target_os = "windows")]
mod windows_job;

pub(crate) use adapter::MihomoAdapter;
pub use state::{CoreManager, CoreOwner, CorePhase, CoreStatus};
