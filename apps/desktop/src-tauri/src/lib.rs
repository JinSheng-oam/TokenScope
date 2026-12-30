//! Desktop shell: packaged Agent supervisor, tray lifecycle and read-only stdio queries.
//! The WebView never opens SQLite or reads source logs.
mod agent;
mod agent_control;
mod agent_customizations;
mod ai_assistant;
mod budgets;
mod cli_bridge;
mod dashboard;
mod diagnostics;
mod export;
mod hub;
mod instruction_sync;
mod lifecycle;
mod model_pricing;
mod native_splash;
mod paths;
mod project_updates;
mod session_activity;
mod session_history;
mod settings;
mod skill_sources;
mod state;
mod subscriptions;
mod tray;
mod update_network;
mod webdav;
mod widgets;

use agent::{start_agent_inner, stop_agent_inner};
use dashboard::spawn_dashboard_watch;
use lifecycle::{build_tray, show_or_create_main_window};
use state::{AgentProcess, AppLifecycle, DashboardWatch};
use std::{env, sync::atomic::Ordering, thread, time::Duration};
use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(AgentProcess::default())
        .manage(AppLifecycle::default())
        .manage(DashboardWatch::default())
        .manage(project_updates::ProjectInstall::default())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            if app.config().plugins.0.contains_key("updater") {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            build_tray(app)?;
            spawn_dashboard_watch(app.handle().clone());
            instruction_sync::start_polling(app.handle().clone());
            tray::start_monitor(app.handle().clone());
            widgets::init(app.handle().clone());
            // Login autostart runs the collector and tray only. No WebView is
            // created until the user chooses Open, keeping idle memory lower.
            let is_bg = env::args().any(|arg| arg == "--background");
            if !is_bg {
                if let Err(error) = show_or_create_main_window(app.handle()) {
                    eprintln!("TokenScope window startup warning: {error}");
                }
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                cli_bridge::publish_bundled_cli(&handle);
                let process = handle.state::<AgentProcess>();
                let time_zone =
                    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_string());
                if let Err(error) = start_agent_inner(&handle, &time_zone, process.inner()) {
                    eprintln!("TokenScope Agent startup warning: {error}");
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                native_splash::close();
                api.prevent_close();
                let app_handle = window.app_handle().clone();
                if settings::low_memory_mode_enabled(&app_handle) {
                    // Destroy the WebView instead of merely hiding it. The tray
                    // process and Agent remain alive; opening the app recreates it.
                    app_handle
                        .state::<AppLifecycle>()
                        .keep_alive_after_window_close
                        .store(true, Ordering::SeqCst);
                    let _ = window.destroy();
                    // Clear a stale keep-alive marker if this platform does not
                    // emit ExitRequested when the final WebView is destroyed.
                    thread::spawn(move || {
                        thread::sleep(Duration::from_secs(1));
                        app_handle
                            .state::<AppLifecycle>()
                            .keep_alive_after_window_close
                            .store(false, Ordering::SeqCst);
                    });
                } else {
                    // Keep the WebView alive when low-memory mode is turned off
                    // so reopening from the tray is instant.
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            lifecycle::reveal_main_window,
            model_pricing::get_model_price_catalog,
            model_pricing::fetch_usd_cny_exchange_rate,
            model_pricing::refresh_model_price_catalog,
            model_pricing::save_model_pricing_preferences,
            agent::start_agent,
            agent::stop_agent,
            agent::get_agent_status,
            agent::refresh_codex_quota_now,
            agent::refresh_antigravity_quota_now,
            agent_customizations::list_customizations,
            agent_customizations::library::list_skill_library,
            agent_customizations::library::removal::preview_skill_removal,
            agent_customizations::library::removal::delete_library_skill,
            agent_customizations::library::removal::list_trashed_skills,
            agent_customizations::library::removal::restore_trashed_skill,
            agent_customizations::library::removal::purge_trashed_skill,
            agent_customizations::library::assets::list_skill_assets,
            agent_customizations::library::assets::read_skill_asset,
            agent_customizations::library::manifest::export_skills_manifest,
            agent_customizations::library::manifest::preview_manifest_import,
            agent_customizations::library::manifest::list_skill_presets,
            agent_customizations::library::manifest::save_skill_presets,
            agent_customizations::library::set_skill_provider_enabled,
            agent_customizations::library::set_skill_all_enabled,
            agent_customizations::library::apply_provider_sync_mode,
            agent_customizations::mcp::read_mcp_config,
            agent_customizations::mcp::save_mcp_config,
            agent_customizations::mcp::upsert_mcp_server,
            agent_customizations::mcp::delete_mcp_server,
            agent_customizations::mcp::list_mcp_library,
            agent_customizations::mcp::set_mcp_provider_enabled,
            agent_customizations::mcp::set_mcp_all_enabled,
            agent_customizations::mcp::save_mcp_library_server,
            agent_customizations::mcp::save_mcp_provider_server,
            agent_customizations::mcp::import_mcp_library_batch,
            agent_customizations::mcp::delete_mcp_library_server,
            agent_customizations::read_customization,
            agent_customizations::save_customization,
            agent_customizations::prepare_instruction,
            agent_customizations::delete_instruction,
            agent_customizations::rename_customization,
            agent_customizations::toggle_skill_enabled,
            skill_sources::inspect_skill_source,
            skill_sources::import_local_skill,
            skill_sources::install_skill_source,
            skill_sources::check_skill_update,
            skill_sources::check_skill_updates,
            skill_sources::update_skill_source,
            skill_sources::detect_skill_source,
            skill_sources::detect_skill_sources_batch,
            skill_sources::adopt_skill_source,
            ai_assistant::get_ai_config,
            ai_assistant::save_ai_config,
            ai_assistant::fetch_ai_models,
            ai_assistant::get_skill_summary,
            ai_assistant::generate_skill_summary,
            session_activity::recent_session_activity,
            session_activity::get_session_speed_history,
            session_history::get_session_history,
            session_history::save_session_message,
            session_history::remove_source_session,
            dashboard::get_dashboard_snapshot,
            dashboard::get_model_activity,
            dashboard::get_session_analysis,
            dashboard::delete_session,
            diagnostics::run_diagnostics,
            project_updates::check_project_update,
            project_updates::install_project_update,
            project_updates::open_project_page,
            update_network::get_update_network_config,
            update_network::save_update_network_config,
            update_network::test_update_network_config,
            settings::get_autostart_enabled,
            settings::set_autostart_enabled,
            settings::get_low_memory_mode,
            settings::set_low_memory_mode,
            settings::set_theme_preference,
            budgets::get_budget_alert_config,
            budgets::save_budget_alert_config,
            budgets::get_budget_status,
            budgets::send_test_notification,
            subscriptions::get_subscription_plans,
            subscriptions::save_subscription_plans,
            export::save_export_file,
            export::save_share_image,
            settings::rename_local_device,
            hub::pair_hub_device,
            hub::list_hub_devices,
            hub::rename_hub_device,
            hub::rotate_hub_device_token,
            hub::disconnect_hub_device,
            instruction_sync::shared_instruction,
            webdav::test_webdav_connection,
            webdav::save_webdav_config,
            webdav::get_webdav_config,
            webdav::disconnect_webdav,
            webdav::list_webdav_devices,
            webdav::sync_webdav_now,
            webdav::get_webdav_local_sync_stats,
            webdav::migrate_webdav_server,
            webdav::reset_webdav_cursors_and_sync,
            widgets::is_widgets_supported,
            widgets::get_widgets_runtime_status,
            widgets::get_widgets_config,
            widgets::save_widgets_config,
            widgets::toggle_widget,
            widgets::sync_widget_currency,
            widgets::sync_widget_speed_mode,
            widgets::reset_floating_widget_position
        ])
        .build(tauri::generate_context!())
        .expect("TokenScope desktop initialization failed");

    app.run(|app_handle, event| match event {
        tauri::RunEvent::ExitRequested { api, .. } => {
            // Only suppress the exit request associated with our own window
            // destruction. OS shutdown and unrelated exit requests are allowed.
            let lifecycle = app_handle.state::<AppLifecycle>();
            if !lifecycle.quit_requested.load(Ordering::SeqCst)
                && lifecycle
                    .keep_alive_after_window_close
                    .swap(false, Ordering::SeqCst)
            {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => {
            app_handle
                .state::<AppLifecycle>()
                .quit_requested
                .store(true, Ordering::SeqCst);
            widgets::shutdown();
            let process = app_handle.state::<AgentProcess>();
            let _ = stop_agent_inner(app_handle, process.inner());
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => {
            let handle = app_handle.clone();
            thread::spawn(move || {
                if let Err(error) = show_or_create_main_window(&handle) {
                    eprintln!("TokenScope reopen warning: {error}");
                }
            });
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use crate::paths::{rotate_agent_log, shutdown_path, validate_time_zone};
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_dir() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("tokenscope-desktop-{n}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn shutdown_marker_is_a_sibling_of_the_database() {
        let path = PathBuf::from("/tmp/tokenscope.db");
        assert_eq!(
            shutdown_path(&path),
            PathBuf::from("/tmp/tokenscope.db.shutdown")
        );
    }

    #[test]
    fn log_rotation_keeps_bounded_generations() {
        let dir = temp_dir();
        let log = dir.join("agent.log");
        fs::write(&log, b"123456789").unwrap();
        rotate_agent_log(&log, 4, 3).unwrap();
        assert!(!log.exists());
        assert_eq!(fs::read(dir.join("agent.log.1")).unwrap(), b"123456789");
        fs::write(&log, b"abcdefgh").unwrap();
        rotate_agent_log(&log, 4, 3).unwrap();
        assert_eq!(fs::read(dir.join("agent.log.1")).unwrap(), b"abcdefgh");
        assert_eq!(fs::read(dir.join("agent.log.2")).unwrap(), b"123456789");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn timezone_input_is_bounded_and_rejects_path_characters() {
        assert!(validate_time_zone("Asia/Shanghai").is_ok());
        assert!(validate_time_zone("../../etc/passwd").is_err());
        assert!(validate_time_zone(&"a".repeat(129)).is_err());
    }
}
