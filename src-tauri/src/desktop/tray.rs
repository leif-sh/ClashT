use std::sync::Mutex;

use tauri::{
    image::Image,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Listener, Manager,
};

use crate::{
    commands::{
        core::{run_from_app, CoreOperation},
        network::{
            disable_system_proxy, enable_system_proxy, set_routing_policy, SetRoutingPolicyInput,
        },
        proxy::{select_proxy, SelectProxyInput},
    },
    core::CoreManager,
    desktop::{hide_main_window, show_main_window},
    error::AppError,
    profile::ProfileService,
    proxy::SelectionRepository,
    runtime::{NetworkSettingsRepository, RoutingPolicy, RuntimeCoordinator},
    settings::{Language, SettingsRepository},
    shutdown::request_app_exit,
    system_proxy::{SystemProxyService, SystemProxyState},
    tun::{TunOrchestrator, TunTransitionPhase},
};

const SHOW: &str = "show";
const HIDE: &str = "hide";
const START_CORE: &str = "start_core";
const STOP_CORE: &str = "stop_core";
const TOGGLE_SYSTEM_PROXY: &str = "toggle_system_proxy";
const POLICY_SMART: &str = "policy_smart";
const POLICY_FOLLOW_PROFILE: &str = "policy_follow_profile";
const POLICY_GLOBAL_PROXY: &str = "policy_global_proxy";
const POLICY_DIRECT: &str = "policy_direct";
const RECENT_PREFIX: &str = "recent_";
const QUIT: &str = "quit";
const TRAY_ICON_SIZE: u32 = 256;
const PROXY_ENABLED_ICON_RGBA: &[u8] = include_bytes!("../../icons/tray-proxy-enabled.rgba");
const TUN_ENABLED_ICON_RGBA: &[u8] = include_bytes!("../../icons/tray-tun-enabled.rgba");

#[derive(Clone, Debug)]
struct RecentAction {
    profile_id: String,
    group: String,
    node: String,
}

#[derive(Debug, Default)]
struct TrayActionRegistry {
    recent: Vec<RecentAction>,
}

struct TraySnapshot {
    language: Language,
    core_running: bool,
    routing_policy: RoutingPolicy,
    proxy_state: SystemProxyState,
    tun_phase: TunTransitionPhase,
    recent: Vec<RecentAction>,
}

pub fn setup_tray(app: &App) -> Result<(), AppError> {
    app.manage(Mutex::new(TrayActionRegistry::default()));
    let menu = build_menu(app.handle())?;
    let tun_enabled = tun_is_enabled(app.handle())?;
    let proxy_managed = system_proxy_is_managed(app.handle())?;
    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("clashT")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(handle_tray_icon_event)
        .on_menu_event(handle_menu_event);

    if tun_enabled {
        builder = builder.icon(tun_enabled_icon());
    } else if proxy_managed {
        builder = builder.icon(proxy_enabled_icon());
    } else if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .build(app)
        .map_err(|_| AppError::DesktopIntegration)?;

    for event in [
        "app://settings-changed",
        "core://status-changed",
        "network://routing-policy-changed",
        "network://settings-changed",
        "proxy://catalog-changed",
        "proxy://selection-changed",
        "system-proxy://status-changed",
        "tun://status-changed",
    ] {
        let handle = app.handle().clone();
        app.listen(event, move |_| {
            let handle = handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = refresh_tray(&handle);
            });
        });
    }
    Ok(())
}

fn handle_tray_icon_event(tray: &tauri::tray::TrayIcon, event: TrayIconEvent) {
    if matches!(
        event,
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        }
    ) {
        let _ = show_main_window(tray.app_handle());
    }
}

fn handle_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id().as_ref() {
        SHOW => {
            let _ = show_main_window(app);
        }
        HIDE => {
            let _ = hide_main_window(app);
        }
        START_CORE => run_core(app.clone(), CoreOperation::Start),
        STOP_CORE => run_core(app.clone(), CoreOperation::Stop),
        TOGGLE_SYSTEM_PROXY => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let managed = app
                    .state::<Mutex<SystemProxyService>>()
                    .lock()
                    .ok()
                    .and_then(|service| service.status().ok())
                    .is_some_and(|status| status.state == SystemProxyState::Managed);
                if managed {
                    let _ = disable_system_proxy(app).await;
                } else {
                    let _ = enable_system_proxy(app).await;
                }
            });
        }
        POLICY_SMART => run_policy(app.clone(), "smart"),
        POLICY_FOLLOW_PROFILE => run_policy(app.clone(), "follow_profile"),
        POLICY_GLOBAL_PROXY => run_policy(app.clone(), "global_proxy"),
        POLICY_DIRECT => run_policy(app.clone(), "direct"),
        QUIT => request_app_exit(app),
        id if id.starts_with(RECENT_PREFIX) => {
            let Some(index) = id
                .strip_prefix(RECENT_PREFIX)
                .and_then(|value| value.parse::<usize>().ok())
            else {
                return;
            };
            let action: Option<RecentAction> = app
                .state::<Mutex<TrayActionRegistry>>()
                .lock()
                .ok()
                .and_then(|registry| registry.recent.get(index).cloned());
            if let Some(action) = action {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = select_proxy(
                        app,
                        SelectProxyInput {
                            profile_id: action.profile_id,
                            group: action.group,
                            node: action.node,
                        },
                    )
                    .await;
                });
            }
        }
        _ => {}
    }
}

fn run_core(app: AppHandle, operation: CoreOperation) {
    tauri::async_runtime::spawn_blocking(move || {
        let _ = run_from_app(&app, operation);
    });
}

fn run_policy(app: AppHandle, routing_policy: &'static str) {
    tauri::async_runtime::spawn(async move {
        let _ = set_routing_policy(
            app,
            SetRoutingPolicyInput {
                routing_policy: routing_policy.to_owned(),
            },
        )
        .await;
    });
}

fn refresh_tray(app: &AppHandle) -> Result<(), AppError> {
    let menu = build_menu(app)?;
    let tray = app.tray_by_id("main").ok_or(AppError::DesktopIntegration)?;
    tray.set_menu(Some(menu))
        .map_err(|_| AppError::DesktopIntegration)?;
    let icon = if tun_is_enabled(app)? {
        Some(tun_enabled_icon())
    } else if system_proxy_is_managed(app)? {
        Some(proxy_enabled_icon())
    } else {
        app.default_window_icon().cloned()
    };
    tray.set_icon(icon)
        .map_err(|_| AppError::DesktopIntegration)
}

fn tun_is_enabled(app: &AppHandle) -> Result<bool, AppError> {
    Ok(app
        .state::<Mutex<TunOrchestrator>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status()
        .phase
        == TunTransitionPhase::Enabled)
}

fn system_proxy_is_managed(app: &AppHandle) -> Result<bool, AppError> {
    Ok(app
        .state::<Mutex<SystemProxyService>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status()?
        .state
        == SystemProxyState::Managed)
}

fn proxy_enabled_icon() -> Image<'static> {
    Image::new(PROXY_ENABLED_ICON_RGBA, TRAY_ICON_SIZE, TRAY_ICON_SIZE)
}

fn tun_enabled_icon() -> Image<'static> {
    Image::new(TUN_ENABLED_ICON_RGBA, TRAY_ICON_SIZE, TRAY_ICON_SIZE)
}

fn build_menu(app: &AppHandle) -> Result<Menu<tauri::Wry>, AppError> {
    let snapshot = tray_snapshot(app)?;
    app.state::<Mutex<TrayActionRegistry>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .recent = snapshot.recent.clone();
    let en = snapshot.language == Language::En;
    let show = item(
        app,
        SHOW,
        if en { "Show clashT" } else { "显示 clashT" },
        true,
    )?;
    let hide = item(app, HIDE, if en { "Hide window" } else { "隐藏窗口" }, true)?;
    let core_status = item(
        app,
        "core_status",
        if snapshot.core_running {
            if en {
                "Core: Running"
            } else {
                "核心：运行中"
            }
        } else if en {
            "Core: Stopped"
        } else {
            "核心：已停止"
        },
        false,
    )?;
    let start = item(
        app,
        START_CORE,
        if en { "Start core" } else { "启动核心" },
        !snapshot.core_running,
    )?;
    let stop = item(
        app,
        STOP_CORE,
        if en { "Stop core" } else { "停止核心" },
        snapshot.core_running,
    )?;
    let proxy = item(
        app,
        TOGGLE_SYSTEM_PROXY,
        proxy_label(snapshot.proxy_state.clone(), en),
        !matches!(
            snapshot.proxy_state,
            SystemProxyState::GuardCorrupt | SystemProxyState::RecoveryRequired
        ),
    )?;
    let tun_status = item(
        app,
        "tun_status",
        tun_status_label(snapshot.tun_phase, en),
        false,
    )?;
    let smart = checked_item(
        app,
        POLICY_SMART,
        if en { "Smart routing" } else { "智能分流" },
        snapshot.routing_policy == RoutingPolicy::Smart,
    )?;
    let follow_profile = checked_item(
        app,
        POLICY_FOLLOW_PROFILE,
        if en { "Follow profile" } else { "跟随配置" },
        snapshot.routing_policy == RoutingPolicy::FollowProfile,
    )?;
    let global = checked_item(
        app,
        POLICY_GLOBAL_PROXY,
        if en { "Global proxy" } else { "全局代理" },
        snapshot.routing_policy == RoutingPolicy::GlobalProxy,
    )?;
    let direct = checked_item(
        app,
        POLICY_DIRECT,
        if en { "Direct" } else { "直连" },
        snapshot.routing_policy == RoutingPolicy::Direct,
    )?;
    let mode_menu = Submenu::with_items(
        app,
        if en { "Routing" } else { "分流策略" },
        true,
        &[&smart, &follow_profile, &global, &direct],
    )
    .map_err(|_| AppError::DesktopIntegration)?;

    let recent_items = snapshot
        .recent
        .iter()
        .enumerate()
        .map(|(index, recent)| {
            item(
                app,
                format!("{RECENT_PREFIX}{index}"),
                format!("{} · {}", recent.group, recent.node),
                snapshot.core_running,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let empty_recent = item(
        app,
        "recent_empty",
        if en {
            "No recent nodes"
        } else {
            "暂无最近节点"
        },
        false,
    )?;
    let recent_refs = if recent_items.is_empty() {
        vec![&empty_recent as &dyn IsMenuItem<tauri::Wry>]
    } else {
        recent_items
            .iter()
            .map(|item| item as &dyn IsMenuItem<tauri::Wry>)
            .collect()
    };
    let recent_menu = Submenu::with_items(
        app,
        if en { "Recent nodes" } else { "最近节点" },
        true,
        &recent_refs,
    )
    .map_err(|_| AppError::DesktopIntegration)?;
    let separator = PredefinedMenuItem::separator(app).map_err(|_| AppError::DesktopIntegration)?;
    let separator2 =
        PredefinedMenuItem::separator(app).map_err(|_| AppError::DesktopIntegration)?;
    let quit = item(
        app,
        QUIT,
        if en { "Quit clashT" } else { "退出 clashT" },
        true,
    )?;
    Menu::with_items(
        app,
        &[
            &show,
            &hide,
            &separator,
            &core_status,
            &start,
            &stop,
            &proxy,
            &tun_status,
            &mode_menu,
            &recent_menu,
            &separator2,
            &quit,
        ],
    )
    .map_err(|_| AppError::DesktopIntegration)
}

fn tray_snapshot(app: &AppHandle) -> Result<TraySnapshot, AppError> {
    let language = app
        .state::<Mutex<SettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get()
        .language;
    let coordinator = app.state::<Mutex<RuntimeCoordinator>>();
    let _coordinator = coordinator.lock().map_err(|_| AppError::StateUnavailable)?;
    let routing_policy = app
        .state::<Mutex<NetworkSettingsRepository>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .get()
        .routing_policy;
    let selections = app.state::<Mutex<SelectionRepository>>();
    let profiles = app.state::<Mutex<ProfileService>>();
    let selections = selections.lock().map_err(|_| AppError::StateUnavailable)?;
    let profiles = profiles.lock().map_err(|_| AppError::StateUnavailable)?;
    let recent = if let Some(profile_id) = profiles.active_profile_id() {
        selections
            .get(profile_id)
            .recent
            .into_iter()
            .take(5)
            .map(|recent| RecentAction {
                profile_id: profile_id.to_string(),
                group: recent.group,
                node: recent.node,
            })
            .collect()
    } else {
        Vec::new()
    };
    let core_running = app
        .state::<Mutex<CoreManager>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .is_running();
    let proxy_state = app
        .state::<Mutex<SystemProxyService>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status()?
        .state;
    let tun_phase = app
        .state::<Mutex<TunOrchestrator>>()
        .lock()
        .map_err(|_| AppError::StateUnavailable)?
        .status()
        .phase;
    Ok(TraySnapshot {
        language,
        core_running,
        routing_policy,
        proxy_state,
        tun_phase,
        recent,
    })
}

fn item(
    app: &AppHandle,
    id: impl Into<tauri::menu::MenuId>,
    text: impl AsRef<str>,
    enabled: bool,
) -> Result<MenuItem<tauri::Wry>, AppError> {
    MenuItem::with_id(app, id, text, enabled, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)
}

fn checked_item(
    app: &AppHandle,
    id: impl Into<tauri::menu::MenuId>,
    text: impl AsRef<str>,
    checked: bool,
) -> Result<CheckMenuItem<tauri::Wry>, AppError> {
    CheckMenuItem::with_id(app, id, text, true, checked, None::<&str>)
        .map_err(|_| AppError::DesktopIntegration)
}

fn proxy_label(state: SystemProxyState, en: bool) -> &'static str {
    match (state, en) {
        (SystemProxyState::Managed, true) => "Restore system proxy",
        (SystemProxyState::Managed, false) => "恢复系统代理",
        (SystemProxyState::OwnershipLost, true) => "System proxy: Changed externally",
        (SystemProxyState::OwnershipLost, false) => "系统代理：配置被外部修改",
        (SystemProxyState::RecoveryRequired | SystemProxyState::GuardCorrupt, true) => {
            "System proxy: Recovery required"
        }
        (SystemProxyState::RecoveryRequired | SystemProxyState::GuardCorrupt, false) => {
            "系统代理：需要恢复"
        }
        (_, true) => "Enable system proxy",
        (_, false) => "启用系统代理",
    }
}

fn tun_status_label(phase: TunTransitionPhase, en: bool) -> &'static str {
    match (phase, en) {
        (TunTransitionPhase::Enabled, true) => "TUN: Enabled",
        (TunTransitionPhase::Enabled, false) => "TUN：已开启",
        (TunTransitionPhase::Enabling | TunTransitionPhase::Disabling, true) => "TUN: Switching",
        (TunTransitionPhase::Enabling | TunTransitionPhase::Disabling, false) => "TUN：切换中",
        (TunTransitionPhase::RecoveryRequired, true) => "TUN: Recovery required",
        (TunTransitionPhase::RecoveryRequired, false) => "TUN：需要恢复",
        (TunTransitionPhase::Disabled, true) => "TUN: Disabled",
        (TunTransitionPhase::Disabled, false) => "TUN：未开启",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        proxy_label, tun_status_label, PROXY_ENABLED_ICON_RGBA, TRAY_ICON_SIZE,
        TUN_ENABLED_ICON_RGBA,
    };
    use crate::system_proxy::SystemProxyState;
    use crate::tun::TunTransitionPhase;

    #[test]
    fn proxy_action_describes_the_safe_next_step_in_both_languages() {
        assert_eq!(
            proxy_label(SystemProxyState::Managed, false),
            "恢复系统代理"
        );
        assert_eq!(
            proxy_label(SystemProxyState::Managed, true),
            "Restore system proxy"
        );
        assert_eq!(
            proxy_label(SystemProxyState::RecoveryRequired, false),
            "系统代理：需要恢复"
        );
        assert_eq!(
            proxy_label(SystemProxyState::OwnershipLost, true),
            "System proxy: Changed externally"
        );
    }

    #[test]
    fn tun_status_reports_enabled_and_recovery_states_in_both_languages() {
        assert_eq!(
            tun_status_label(TunTransitionPhase::Enabled, false),
            "TUN：已开启"
        );
        assert_eq!(
            tun_status_label(TunTransitionPhase::Disabled, true),
            "TUN: Disabled"
        );
        assert_eq!(
            tun_status_label(TunTransitionPhase::RecoveryRequired, false),
            "TUN：需要恢复"
        );
    }

    #[test]
    fn enabled_tray_icons_include_high_dpi_rgba_pixels() {
        let expected = (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize;

        assert_eq!(PROXY_ENABLED_ICON_RGBA.len(), expected);
        assert_eq!(TUN_ENABLED_ICON_RGBA.len(), expected);
    }
}
