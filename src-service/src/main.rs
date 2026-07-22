#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let exit_code = match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        #[cfg(windows)]
        ["service"] => clasht_service::service::run_dispatcher().map_or(1, |()| 0),
        #[cfg(windows)]
        ["install"] => clasht_service::installer::install_current().map_or(1, |()| 0),
        #[cfg(windows)]
        ["install", "--registered-user-sid", sid] => {
            clasht_service::installer::install_current_for_user(sid).map_or(1, |()| 0)
        }
        #[cfg(windows)]
        ["upgrade" | "repair"] => clasht_service::installer::repair_current().map_or(1, |()| 0),
        #[cfg(windows)]
        ["upgrade" | "repair", "--registered-user-sid", sid] => {
            clasht_service::installer::repair_current_for_user(sid).map_or(1, |()| 0)
        }
        #[cfg(windows)]
        ["repair", "--registered-user-sid", sid, "--retain-install-receipt"] => {
            clasht_service::installer::repair_current_for_msi(sid).map_or(1, |()| 0)
        }
        #[cfg(windows)]
        ["commit-msi-install"] => {
            clasht_service::installer::commit_msi_install_current().map_or(1, |()| 0)
        }
        #[cfg(windows)]
        ["rollback-msi-install"] => {
            clasht_service::installer::rollback_msi_install_current().map_or(1, |()| 0)
        }
        #[cfg(windows)]
        ["uninstall"] => clasht_service::installer::uninstall_current().map_or(1, |()| 0),
        _ => 2,
    };
    std::process::exit(exit_code);
}
