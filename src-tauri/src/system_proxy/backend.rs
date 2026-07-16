use crate::{error::AppError, system_proxy::WindowsProxySnapshot};

pub(crate) trait WindowsProxyBackend: Send {
    fn read(&self) -> Result<WindowsProxySnapshot, AppError>;
    fn write(&self, snapshot: &WindowsProxySnapshot) -> Result<(), AppError>;
    fn refresh(&self) -> Result<(), AppError>;
}
