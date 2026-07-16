mod backend;
mod guard;
mod model;
mod reconciler;
mod service;
mod windows;

pub(crate) use backend::WindowsProxyBackend;
pub(crate) use guard::ProxyGuardRepository;
pub(crate) use model::{
    normalize_bypass, SystemProxyState, SystemProxyStatus, WindowsProxySnapshot,
};
pub(crate) use reconciler::{emit_status, reconcile_from_app, SystemProxyReconciler};
pub(crate) use service::SystemProxyService;
pub(crate) use windows::RegistryProxyBackend;
