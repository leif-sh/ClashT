mod app_update;
mod autostart;
mod backup;
mod commands;
mod core;
mod desktop;
mod diagnostics;
mod error;
mod logging;
mod monitoring;
mod paths;
mod profile;
mod proxy;
mod recovery;
mod routing_assets;
mod routing_overrides;
mod runtime;
mod security;
mod settings;
mod shutdown;
mod system_proxy;
mod tun;

use std::sync::Mutex;
use tauri::Manager;

use app_update::UpdateInstallGuard;
use backup::jobs::BackupJobRegistry;
use commands::core::{run_from_app, CoreOperation};
use core::CoreManager;
use desktop::{handle_close_request, setup_tray, show_main_window};
use diagnostics::DiagnosticExportRegistry;
use error::{AppError, CommandError};
use logging::StructuredLogService;
use monitoring::{ApplicationResourceMonitor, MonitoringSupervisor};
use paths::AppPaths;
use profile::{ensure_clasht_scheme, ImportPreviewRegistry, ProfileScheduler, ProfileService};
use proxy::{ChainRepository, DelayJobRegistry, SelectionRepository, SpeedTestRegistry};
use recovery::RecoveryHistoryRepository;
use routing_overrides::RoutingOverrideRepository;
use runtime::{NetworkSettingsRepository, RuntimeCoordinator};
use security::ControllerSecret;
use settings::SettingsRepository;
use shutdown::{handle_exit_requested, AppExitCoordinator};
use system_proxy::{
    emit_status, reconcile_from_app, ProxyGuardRepository, RegistryProxyBackend,
    SystemProxyReconciler, SystemProxyService,
};
use tun::{CaptureMode, TunOrchestrator, TunSettingsRepository};

pub fn run() {
    let launch_arguments = std::env::args().skip(1).collect::<Vec<_>>();
    let show_window_on_launch = autostart::should_show_main_window(&launch_arguments);
    let application = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if autostart::should_show_main_window(&args) {
                let _ = show_main_window(app);
            }
            commands::import::handle_deep_link_args(app, args);
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("clashT")
                .arg(autostart::AUTOSTART_ARGUMENT)
                .build(),
        )
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .setup(move |app| {
            let paths = AppPaths::discover(app.handle())?;
            let settings = SettingsRepository::load_with_profiles(
                paths.settings_file(),
                &paths.profiles_dir(),
            )?;
            let secret = ControllerSecret::load_or_create(paths.controller_secret_file())?;
            let profiles = ProfileService::load(paths.profiles_dir())?;
            let network_settings = NetworkSettingsRepository::load(paths.network_settings_file())?;
            let tun_settings = TunSettingsRepository::load(paths.tun_settings_file())?;
            let persisted_tun_settings = tun_settings.get();
            let start_core_on_launch = settings.get().start_core_on_launch
                && persisted_tun_settings.capture_mode != CaptureMode::Tun;
            let selections = SelectionRepository::load(paths.proxy_selections_file())?;
            let chains = ChainRepository::load(paths.proxy_chains_file())?;
            let proxy_guard = ProxyGuardRepository::load(paths.proxy_guard_file())?;
            let routing_overrides =
                RoutingOverrideRepository::load(paths.routing_overrides_file())?;
            let mut system_proxy = SystemProxyService::new(
                proxy_guard,
                Box::new(RegistryProxyBackend::current_user()),
            );
            let startup_proxy_status = system_proxy
                .recover_startup()
                .or_else(|_| system_proxy.status())?;
            let core = CoreManager::new(
                paths.runtime.clone(),
                paths.active_config_file(),
                paths.logs.join("mihomo.log"),
                secret.value().to_owned(),
            );
            let recovery_history = RecoveryHistoryRepository::load(paths.recovery_history_file())?;

            app.manage(paths);
            app.manage(UpdateInstallGuard::default());
            app.manage(BackupJobRegistry::default());
            app.manage(AppExitCoordinator::default());
            app.manage(secret);
            app.manage(Mutex::new(settings));
            app.manage(Mutex::new(profiles));
            app.manage(Mutex::new(ImportPreviewRegistry::default()));
            app.manage(Mutex::new(network_settings));
            app.manage(Mutex::new(tun_settings));
            app.manage(Mutex::new(TunOrchestrator::default()));
            app.manage(Mutex::new(selections));
            app.manage(Mutex::new(chains));
            app.manage(Mutex::new(RuntimeCoordinator));
            app.manage(Mutex::new(routing_overrides));
            app.manage(Mutex::new(system_proxy));
            app.manage(Mutex::new(DelayJobRegistry::default()));
            app.manage(Mutex::new(SpeedTestRegistry::default()));
            app.manage(Mutex::new(core));
            app.manage(MonitoringSupervisor::default());
            app.manage(Mutex::new(ApplicationResourceMonitor::default()));
            app.manage(DiagnosticExportRegistry::default());
            app.manage(Mutex::new(recovery_history));
            app.manage(StructuredLogService::new(
                app.state::<AppPaths>().client_log_file(),
            ));
            app.state::<StructuredLogService>().write(
                "info",
                "application_start",
                "ready",
                None,
                None,
            );
            match std::env::current_exe()
                .map_err(|error| AppError::PathUnavailable(error.to_string()))
                .and_then(|executable| ensure_clasht_scheme(&executable))
            {
                Ok(()) => {}
                Err(error) => app.state::<StructuredLogService>().write(
                    "warn",
                    "url_scheme_registration",
                    CommandError::from(error).code,
                    None,
                    None,
                ),
            }
            commands::import::handle_deep_link_args(app.handle(), launch_arguments.clone());
            app.manage(SystemProxyReconciler::start(
                app.handle().clone(),
                &startup_proxy_status,
            ));
            app.manage(ProfileScheduler::start(app.handle().clone()));
            commands::routing::recover_startup(app.handle())?;
            app.manage(commands::routing::RoutingAssetScheduler::start(
                app.handle().clone(),
            ));
            setup_tray(app)?;
            if show_window_on_launch {
                show_main_window(app.handle())?;
            }
            emit_status(app.handle(), &startup_proxy_status)?;
            if persisted_tun_settings.capture_mode == CaptureMode::Tun
                && commands::tun::restore_persisted_tun_from_app(
                    app.handle(),
                    &persisted_tun_settings,
                )
                .is_err()
            {
                app.state::<StructuredLogService>().write(
                    "error",
                    "tun_startup_recovery",
                    "recovery_required",
                    None,
                    None,
                );
            }
            if start_core_on_launch {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = run_from_app(&handle, CoreOperation::Start);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
            ) {
                let _ = desktop::emit_window_visibility(window.app_handle());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                handle_close_request(window, api);
            } else if matches!(event, tauri::WindowEvent::Focused(true)) {
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = reconcile_from_app(&app);
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::window::get_window_visibility,
            commands::app::get_app_info,
            commands::autostart::get_autostart_status,
            commands::autostart::set_autostart_enabled,
            commands::backup::export_encrypted_backup,
            commands::backup::preview_backup_restore,
            commands::backup::commit_backup_restore,
            commands::backup::cancel_backup_job,
            commands::backup::get_webdav_settings,
            commands::backup::save_webdav_settings,
            commands::backup::test_webdav_connection,
            commands::backup::list_webdav_backups,
            commands::backup::upload_webdav_backup,
            commands::backup::download_webdav_backup,
            commands::backup::delete_webdav_backup,
            commands::settings::get_app_settings,
            commands::settings::update_app_settings,
            commands::core::get_core_status,
            commands::core::start_core,
            commands::core::stop_core,
            commands::core::restart_core,
            commands::network::get_network_status,
            commands::network::set_routing_policy,
            commands::network::check_routing_rule,
            commands::network::set_allow_lan,
            commands::network::update_proxy_bypass,
            commands::network::enable_system_proxy,
            commands::network::disable_system_proxy,
            commands::network::get_dns_settings,
            commands::network::validate_dns_settings,
            commands::network::apply_dns_settings,
            commands::network::test_dns_server,
            commands::network::flush_dns_cache,
            commands::network::prepare_dns_leak_test,
            commands::routing::get_routing_asset_status,
            commands::routing::check_routing_asset_update,
            commands::routing::restore_bundled_routing_assets,
            commands::routing_overrides::get_routing_overrides,
            commands::routing_overrides::validate_routing_overrides,
            commands::routing_overrides::apply_routing_overrides,
            commands::routing_overrides::preview_routing_rule,
            commands::routing_overrides::get_outbound_catalog,
            commands::tun::get_tun_transition_status,
            commands::tun::get_tun_status,
            commands::tun::get_tun_exclusions,
            commands::tun::preview_tun_exclusions,
            commands::tun::reveal_tun_process_rule,
            commands::tun::apply_tun_exclusions,
            commands::tun::enable_tun,
            commands::tun::disable_tun,
            commands::tun::repair_tun,
            commands::proxy::get_proxy_catalog,
            commands::proxy::select_proxy,
            commands::proxy::test_proxy_delay,
            commands::proxy::start_delay_test,
            commands::proxy::cancel_delay_test,
            commands::proxy::start_download_speed_test,
            commands::proxy::cancel_speed_test,
            commands::proxy::get_speed_test_status,
            commands::chain::get_chain_definitions,
            commands::chain::validate_chain_definition,
            commands::chain::apply_chain_definition,
            commands::chain::disable_chain_definition,
            commands::profile::list_profiles,
            commands::profile::get_profile_detail,
            commands::profile::create_subscription,
            commands::profile::preview_composite_profile,
            commands::profile::create_composite_profile,
            commands::profile::update_composite_profile,
            commands::profile::refresh_composite_profile,
            commands::profile::get_composite_health,
            commands::profile::update_subscription,
            commands::profile::import_local_profile,
            commands::profile::rename_profile,
            commands::profile::delete_profile,
            commands::profile::refresh_profile,
            commands::profile::switch_profile,
            commands::import::preview_import_text,
            commands::import::preview_import_file,
            commands::import::get_import_preview,
            commands::import::commit_import,
            commands::import::discard_import_preview,
            commands::import::get_url_scheme_status,
            commands::import::set_clash_scheme_ownership,
            commands::window::show_main,
            commands::window::hide_main,
            commands::window::quit_app,
            commands::monitoring::get_monitoring_status,
            commands::monitoring::get_application_resource_snapshot,
            commands::monitoring::start_monitoring,
            commands::monitoring::stop_monitoring,
            commands::monitoring::get_traffic_snapshot,
            commands::monitoring::get_connection_snapshot,
            commands::monitoring::get_core_log_snapshot,
            commands::monitoring::set_core_log_level,
            commands::monitoring::close_connection,
            commands::monitoring::prepare_close_all_connections,
            commands::monitoring::close_all_connections,
            commands::recovery::list_recovery_history,
            commands::diagnostics::preview_diagnostic_bundle,
            commands::diagnostics::export_diagnostic_bundle,
            commands::diagnostics::cancel_diagnostic_export,
            commands::update::prepare_update_install,
            commands::update::abort_update_install,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build clashT");

    application.run(|app, event| {
        if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
            if let Ok(mut previews) = app.state::<Mutex<ImportPreviewRegistry>>().lock() {
                previews.clear();
            }
            handle_exit_requested(app, code, &api);
        } else if matches!(event, tauri::RunEvent::Resumed) {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = reconcile_from_app(&app);
            });
        }
    });
}
