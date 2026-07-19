fn main() {
    let exit_code = match std::env::args().nth(1).as_deref() {
        #[cfg(windows)]
        Some("service") => clasht_service::service::run_dispatcher().map_or(1, |()| 0),
        #[cfg(windows)]
        Some("install") => clasht_service::installer::install_current().map_or(1, |()| 0),
        #[cfg(windows)]
        Some("upgrade" | "repair") => clasht_service::installer::repair_current().map_or(1, |()| 0),
        #[cfg(windows)]
        Some("uninstall") => clasht_service::installer::uninstall_current().map_or(1, |()| 0),
        _ => 2,
    };
    std::process::exit(exit_code);
}
