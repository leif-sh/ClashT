fn main() {
    let exit_code = match std::env::args().nth(1).as_deref() {
        #[cfg(windows)]
        Some("service") => clasht_service::service::run_dispatcher().map_or(1, |()| 0),
        _ => 2,
    };
    std::process::exit(exit_code);
}
