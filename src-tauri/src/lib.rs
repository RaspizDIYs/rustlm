mod cloud_profile_apply;
mod commands;
mod error;
mod models;
mod services;
mod state;
mod tray;

use state::AppState;
use tauri::Emitter;
use tauri::Manager;
use tauri_plugin_deep_link::DeepLinkExt;

/// Parse deep link URL and handle GoodLuck OAuth callback
fn handle_deep_link_url(handle: &tauri::AppHandle, url_str: &str) {
    if !url_str.starts_with("rustlm://auth/callback") {
        return;
    }
    // Parse query parameters from URL
    let query = match url_str.split_once('?') {
        Some((_, q)) => q,
        None => return,
    };
    let params: std::collections::HashMap<String, String> = query
        .split('&')
        .filter_map(|pair| {
            let mut parts = pair.splitn(2, '=');
            let k = parts.next()?.to_string();
            let v_raw = parts.next()?.to_string();
            let v = urlencoding::decode(&v_raw)
                .map(|c| c.into_owned())
                .unwrap_or(v_raw);
            Some((k, v))
        })
        .collect();

    if let (Some(code), Some(state)) = (params.get("code"), params.get("state")) {
        let code = code.clone();
        let state = state.clone();
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let app_state = handle.state::<AppState>();
            match app_state.goodluck.handle_callback(&code, &state).await {
                Ok(oauth_user) => {
                    let user = commands::goodluck::run_goodluck_post_login(
                        &handle,
                        &*app_state,
                        oauth_user,
                    )
                    .await;
                    let _ = handle.emit("goodluck-auth-success", &user);
                }
                Err(e) => {
                    let _ = handle.emit("goodluck-auth-error", e.to_string());
                }
            }
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Профиль WebView2 чинится только до создания вебвью — см. webview_repair.
    let repaired_webview = services::webview_repair::apply_pending_repair();
    let app_state = AppState::new();

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // On Windows, deep link URLs arrive as command-line args of the second instance
            for arg in args {
                if arg.starts_with("rustlm://") {
                    handle_deep_link_url(app, &arg);
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
                let _ = window.show();
            }
        }))
        .manage(app_state)
        .manage(services::network::NetworkJobs::default())
        .invoke_handler(|invoke| {
            if invoke.message.webview().state::<AppState>().lifecycle.is_closing() {
                invoke.resolver.reject("Application is shutting down");
                return true;
            }
            let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
            commands::network::network_inspect,
            commands::network::network_run,
            commands::network::network_select_profile,
            commands::network::network_cancel,
            commands::network::network_history,
            commands::network::network_preview,
            commands::network::network_apply,
            commands::network::network_restore,
            commands::network::network_snapshot,
            commands::repair::repair_detect_zapret,
            commands::repair::repair_readiness,
            commands::repair::repair_data_folder,
            commands::repair::repair_open_folder,
            commands::repair::repair_stop_zapret,
            commands::repair::repair_open_vpn,
            commands::repair::repair_export_report,
            commands::repair::repair_restart_zapret,
            commands::repair::repair_collect_evidence,
            commands::repair::repair_verify_client,
            commands::repair::repair_save_journal,
            commands::network::network_hosts_preview,
            commands::network::network_hosts_apply,
            commands::network::network_hosts_restore,
            commands::session_recording::session_recording_start,
            commands::session_recording::session_recording_stop,
            commands::session_recording::session_recording_status,
            commands::greet,
            commands::settings::load_setting,
            commands::settings::save_setting,
            commands::settings::load_update_settings,
            commands::settings::save_update_settings,
            commands::settings::get_autostart_enabled,
            commands::settings::set_autostart_enabled,
            commands::settings::get_autostart_background,
            commands::settings::set_autostart_background,
            commands::settings::should_start_minimized,
            commands::logs::get_log_lines,
            commands::logs::get_log_chunk,
            commands::logs::get_log_path,
            commands::logs::clear_logs,
            commands::accounts::load_accounts,
            commands::accounts::refresh_account_profile_from_lcu,
            commands::accounts::save_account,
            commands::accounts::set_account_pinned,
            commands::accounts::save_accounts_order,
            commands::accounts::delete_account,
            commands::accounts::protect_password,
            commands::accounts::export_accounts,
            commands::accounts::import_accounts,
            commands::riot_client::is_riot_client_running,
            commands::riot_client::is_league_running,
            commands::unglitch::unglitch_status,
            commands::unglitch::unglitch_execute,
            commands::unglitch::unglitch_watch_status,
            commands::unglitch::unglitch_diagnostics,
            commands::unglitch::unglitch_export_diagnostics,
            commands::unglitch::unglitch_watch_enabled,
            commands::riot_client::kill_league,
            commands::riot_cache::change_riot_cache,
            commands::riot_client::start_riot_client,
            commands::riot_client::restart_league,
            commands::riot_client::probe_connectivity,
            commands::riot_client::get_account_info,
            commands::riot_client::invalidate_lcu_cache,
            commands::riot_client::detect_server,
            commands::riot_client::get_authorized_riot_login_username,
            commands::data_dragon::get_ddragon_version,
            commands::data_dragon::get_champions,
            commands::data_dragon::get_champion_search_aliases,
            commands::data_dragon::get_champion_info,
            commands::data_dragon::get_summoner_spells,
            commands::data_dragon::get_champion_image_url,
            commands::rune_pages::get_rune_paths,
            commands::rune_pages::get_rune_path_by_id,
            commands::rune_pages::get_rune_by_id,
            commands::rune_pages::get_stat_mods_row1,
            commands::rune_pages::get_stat_mods_row2,
            commands::rune_pages::get_stat_mods_row3,
            commands::rune_pages::load_rune_pages,
            commands::rune_pages::save_rune_page,
            commands::rune_pages::save_all_rune_pages,
            commands::rune_pages::delete_rune_page,
            commands::auto_accept::set_auto_accept_enabled,
            commands::auto_accept::is_auto_accept_enabled,
            commands::auto_accept::set_automation_settings,
            commands::auto_accept::get_automation_settings,
            commands::login::login_to_account,
            commands::login::launch_riot_account,
            commands::login::login_to_shared_account,
            commands::login::cancel_login,
            commands::customization::set_profile_status,
            commands::customization::set_profile_availability,
            commands::customization::set_profile_icon,
            commands::customization::set_profile_background,
            commands::customization::get_challenges,
            commands::customization::set_challenge_tokens,
            commands::reveal::get_reveal_api_config,
            commands::reveal::set_reveal_api_config,
            commands::reveal::test_api_key,
            commands::reveal::get_teams_info,
            commands::reveal::get_recent_matches,
            commands::reveal::send_chat_message,
            commands::migration::check_lolmanager_installed,
            commands::migration::uninstall_lolmanager,
            commands::goodluck::goodluck_login,
            commands::goodluck::goodluck_handle_callback,
            commands::goodluck::goodluck_get_user,
            commands::goodluck::goodluck_is_connected,
            commands::goodluck::goodluck_logout,
            commands::goodluck::goodluck_sync_accounts,
            commands::goodluck::goodluck_delete_server_data,
            commands::goodluck::goodluck_get_synced_accounts,
            commands::goodluck::goodluck_get_profile_accounts,
            commands::goodluck::goodluck_import_profile_accounts,
            commands::goodluck::goodluck_refresh_profile,
            commands::goodluck::goodluck_get_friends,
            commands::goodluck::lm_friends,
            commands::goodluck::lm_current_account,
            commands::goodluck::lm_set_visibility,
            commands::goodluck::lm_publish_friends,
            commands::league_sharing::league_status,
            commands::league_sharing::league_connect,
            commands::league_sharing::league_refresh,
            commands::league_sharing::league_share,
            commands::league_sharing::league_decide,
            commands::league_sharing::league_remove_friend,
            commands::login::league_login,
            commands::goodluck::goodluck_search_users,
            commands::goodluck::goodluck_send_friend_request,
            commands::goodluck::goodluck_get_friend_requests,
            commands::goodluck::goodluck_accept_friend_request,
            commands::goodluck::goodluck_decline_friend_request,
            commands::goodluck::goodluck_remove_friend,
            commands::goodluck::goodluck_get_shared_accounts,
            commands::goodluck::goodluck_share_account,
            commands::goodluck::goodluck_revoke_shared_account,
            commands::goodluck::goodluck_process_shared_cleanups,
            commands::cloud_sync::cloud_sync,
            commands::cloud_sync::vault_connected,
            commands::cloud_sync::vault_disconnect,
            commands::cloud_sync::vault_recovery_code,
            commands::cloud_sync::vault_rotate,
            commands::cloud_sync::vault_connect,
            commands::cloud_sync::vault_resolve,
            commands::cloud_sync::cloud_push,
            commands::cloud_sync::cloud_pull,
            commands::cloud_sync::cloud_get_status,
            commands::cloud_sync::cloud_totp_session_active,
            commands::cloud_sync::cloud_notify_change,
            commands::cloud_sync::cloud_delete_data,
            commands::totp::totp_get_status,
            commands::totp::totp_setup,
            commands::totp::totp_confirm_setup,
            commands::totp::totp_disable,
            commands::totp::totp_validate,
            commands::lol_config::lol_cfg_get_status,
            commands::lol_config::lol_cfg_set_readonly,
            commands::lol_config::lol_cfg_list_presets,
            commands::lol_config::lol_cfg_create_preset,
            commands::lol_config::lol_cfg_apply_preset,
            commands::lol_config::lol_cfg_delete_preset,
            commands::lol_config::lol_cfg_export_preset,
            commands::lol_config::lol_cfg_import_preset,
            commands::lol_config::lol_cfg_guest_status,
            commands::lol_config::lol_cfg_guest_start,
            commands::lol_config::lol_cfg_guest_restore,
            commands::lol_config::lol_cfg_guest_set_default,
            commands::party::party_snapshot,
            commands::party::party_friends,
            commands::party::party_create,
            commands::party::party_action,
            commands::party::party_lobby,
            commands::party::party_accept_lobby,
            commands::party::party_queue,
            commands::party::party_cancel_queue,
            commands::party::party_join_with_account,
            commands::draft_coordination::draft_enabled,
            commands::draft_coordination::draft_set_enabled,
            commands::draft_coordination::draft_local,
            commands::draft_coordination::draft_share_current,
            commands::draft_coordination::draft_set_preference,
            commands::webview::repair_webview_cache,
            commands::webview::webview_ready,
            commands::refresh_tray,
            ];
            handler(invoke)
        })
        .setup(move |app| {
            app.handle().plugin(
                tauri_plugin_log::Builder::default()
                    .level(log::LevelFilter::Info)
                    .clear_targets()
                    .target(tauri_plugin_log::Target::new(
                        tauri_plugin_log::TargetKind::Folder {
                            path: services::repair_paths::root()?.join("logs"),
                            file_name: Some("rustlm".into()),
                        },
                    ))
                    .build(),
            )?;

            match repaired_webview {
                services::webview_repair::PendingRepair::CacheCleared => {
                    log::warn!("[webview] EBWebView сброшен по заявке на починку окна");
                }
                services::webview_repair::PendingRepair::CacheClearedWithoutGpu => {
                    log::warn!("[webview] EBWebView сброшен, WebView2 запущен без GPU");
                }
                services::webview_repair::PendingRepair::None => {}
            }
            // В релизе следим, что фронтенд реально поднялся; в dev не мешаем.
            if !cfg!(debug_assertions) {
                services::webview_repair::arm_recovery(app.handle().clone());
            }
            if let Some(version) = services::webview_repair::webview2_version() {
                log::info!("[webview] WebView2 runtime {}", version);
            } else {
                log::warn!("[webview] WebView2 runtime version not detected");
            }

            // Load persisted automation settings and set app handle
            let state = app.state::<AppState>();

            let handle = app.handle().clone();
            let auto_accept = state.auto_accept.clone();
            tauri::async_runtime::spawn(async move {
                {
                    let state = handle.state::<AppState>();
                    commands::auto_accept::load_persisted_automation_settings(&state).await;
                }
                auto_accept.set_app_handle(handle).await;
                // Start background listeners immediately (champ-select automation is always active)
                auto_accept.ensure_listeners_started().await;
            });

            tauri::async_runtime::spawn(services::guest_config_watcher::run(state.lol_config.clone()));
            tauri::async_runtime::spawn(commands::party::run(app.handle().clone()));
            state.cloud_sync.set_app_handle(app.handle().clone());
            tauri::async_runtime::spawn(state.unglitch.clone().run(
                state.riot_client.clone(), state.logger.clone(),
            ));
            tauri::async_runtime::spawn(state.riot_client.diagnostics.clone().run(state.logger.clone()));
            state.cloud_sync.start_debounce_loop(&app.handle().clone());

            let cleanup_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let st = cleanup_handle.state::<AppState>();
                    if st.goodluck.is_connected() {
                        match commands::goodluck::process_shared_account_cleanups(&st).await {
                            Ok(completed) if completed > 0 => {
                                let _ = cleanup_handle.emit("shared-accounts-changed", ());
                            }
                            Ok(_) => {}
                            Err(e) => log::debug!("Shared account cleanup polling: {}", e),
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                }
            });

            let friends_handle=app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let st=friends_handle.state::<AppState>();
                    if st.goodluck.is_connected() && st.settings.load_setting("LmFriendsVisible",false) {
                        if let Err(error)=commands::goodluck::publish_lm_friends(&st).await {log::debug!("LM friend roster not refreshed: {}",error);}
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                }
            });
            let gl_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = gl_handle.state::<AppState>();
                let has_auth = st.goodluck.get_user().is_some();
                if has_auth {
                    if let Ok(user) = st.goodluck.refresh_profile_from_server().await {
                        let _ = gl_handle.emit("goodluck-profile-updated", &user);
                    }

                    let auto_sync: bool = st.settings.load_setting("GoodLuckAutoSync", false);
                    if auto_sync {
                        let accounts = st.accounts.load_all();
                        let sync_data: Vec<crate::models::goodluck::SyncAccountData> = accounts
                            .into_iter()
                            .filter(|a| !a.riot_id.trim().is_empty())
                            .map(|a| crate::models::goodluck::SyncAccountData {
                                riot_id: a.riot_id,
                                server: commands::goodluck::map_lm_server_for_goodluck_platform(
                                    &a.server,
                                ),
                                rank: a.rank,
                                summoner_name: a.summoner_name,
                            })
                            .collect();
                        if !sync_data.is_empty() {
                            let _ = st.goodluck.sync_accounts(sync_data).await;
                        }
                    }

                    let _ = st.cloud_sync.sync(&*st).await;
                    let _ = gl_handle.emit("cloud-sync-complete", ());
                }
            });

            // Set window icon explicitly (for dev mode where EXE resources aren't embedded)
            let app_icon = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png"))?;
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_icon(app_icon.clone());
            }

            // Deep link handler for GoodLuck OAuth callback (macOS/Linux; on Windows handled via single-instance)
            let handle_for_deeplink = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    handle_deep_link_url(&handle_for_deeplink, url.as_str());
                }
            });

            // System tray with auto-accept checkbox and accounts submenu
            tray::setup_tray(app)?;

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { .. } = event {
                let state = app.state::<AppState>();
                if state.begin_shutdown() {
                    // Restart cannot be prevented; finish bounded cleanup before returning its event.
                    let result = tauri::async_runtime::block_on(async {
                        tokio::time::timeout(
                            services::lifecycle::SHUTDOWN_TIMEOUT,
                            state.shutdown(),
                        ).await
                    });
                    match result {
                        Ok((listeners, recorder)) => log::info!(
                            "[Shutdown] listeners_stopped={listeners}, recorder_synced={recorder}; guest journal retained"
                        ),
                        Err(_) => log::warn!(
                            "[Shutdown] Three-second deadline reached; cleanup unconfirmed, guest journal retained"
                        ),
                    }
                }
            }
        });
}
