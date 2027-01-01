#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod engine_app;
mod sys_platform;

use engine_app::AppShared;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use sys_platform::HudMeta;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};

fn main() {
    let builder = tauri::Builder::default();

    #[cfg(target_os = "macos")]
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                    if let Some(shared) = app.try_state::<Arc<AppShared>>() {
                        let _ = engine_app::toggle_dictation_core(&shared, true);
                    }
                }
            })
            .build(),
    );

    builder
        .setup(|app| {
            engine_app::set_app_handle(app.handle().clone());

            let app_dir = app.path().app_data_dir().expect("Cannot resolve app data dir");
            let resource_dir = app.path().resource_dir().ok();
            let default_out = app
                .path()
                .document_dir()
                .unwrap_or_else(|_| app_dir.clone())
                .join("GreenVoice");

            let shared = Arc::new(AppShared::new(app_dir, default_out, resource_dir));

            // Background global hotkey + Win32 60fps floating pill HUD
            let sh_get = Arc::clone(&shared);
            let sh_set = Arc::clone(&shared);
            let sh_meta = Arc::clone(&shared);
            let sh_press = Arc::clone(&shared);
            let sh_btn = Arc::clone(&shared);
            let sh_move = Arc::clone(&shared);

            sys_platform::spawn_platform_thread(
                Arc::clone(&shared.hotkey_gen),
                Arc::clone(&shared.hud_pos_gen),
                move || {
                    let c = sh_get.config.lock().unwrap();
                    (
                        c.hotkey.clone(),
                        c.dictation_enabled && !sh_get.hotkey_paused.load(Ordering::Relaxed),
                    )
                },
                move |ok| {
                    sh_set.hotkey_ok.store(ok, Ordering::Relaxed);
                },
                move || {
                    let c = sh_meta.config.lock().unwrap();
                    HudMeta {
                        enabled: c.hud_enabled,
                        always_visible: c.hud_always_visible,
                        position: c.hud_position.clone(),
                        custom_xy: c.hud_x.zip(c.hud_y),
                        dark: c.theme == "dark",
                        scheme: c.color_scheme.clone(),
                        ready_lang: c.dictation_lang.clone(),
                    }
                },
                move || {
                    let _ = engine_app::toggle_dictation_core(&sh_press, true);
                },
                move || {
                    let _ = engine_app::toggle_dictation_core(&sh_btn, false);
                },
                move |x, y| {
                    let mut c = sh_move.config.lock().unwrap();
                    c.hud_x = Some(x);
                    c.hud_y = Some(y);
                    let _ = c.save(&sh_move.config_path);
                },
            );

            // macOS global shortcut + corner-positioned floating draggable pill HUD
            #[cfg(target_os = "macos")]
            {
                engine_app::sync_macos_hotkey(app.handle(), &shared);
                if let Ok(hud_win) = tauri::WebviewWindowBuilder::new(
                    app,
                    "hud",
                    tauri::WebviewUrl::App("hud.html".into()),
                )
                .title("GreenVoiceHUD")
                .inner_size(274.0, 56.0)
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .shadow(false)
                .focused(false)
                .visible(false)
                .build()
                {
                    let cfg = shared.config.lock().unwrap().clone();
                    engine_app::position_macos_hud(&hud_win, &cfg.hud_position, cfg.hud_x.zip(cfg.hud_y));
                    if cfg.hud_enabled && cfg.hud_always_visible {
                        let _ = hud_win.show();
                    }
                    let sh_hud_move = Arc::clone(&shared);
                    hud_win.on_window_event(move |ev| {
                        if let WindowEvent::Moved(pos) = ev {
                            let mut c = sh_hud_move.config.lock().unwrap();
                            c.hud_x = Some(pos.x);
                            c.hud_y = Some(pos.y);
                            let _ = c.save(&sh_hud_move.config_path);
                        }
                    });
                }
            }

            // System Tray setup
            let open_i = MenuItem::with_id(app, "open", "باز کردن Green Voice", true, None::<&str>)?;
            let dict_i = MenuItem::with_id(app, "dict", "شروع / توقف تایپ سراسری", true, None::<&str>)?;
            let reset_i = MenuItem::with_id(app, "reset_hud", "بازنشانی مکان پاپ‌آپ", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "خروج کامل", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &dict_i, &reset_i, &quit_i])?;

            let sh_menu = Arc::clone(&shared);
            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Green Voice — آفلاین صدا به متن")
                .on_menu_event(move |app_handle, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(w) = app_handle.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "dict" => {
                        let _ = engine_app::toggle_dictation_core(&sh_menu, false);
                    }
                    "reset_hud" => {
                        let preset = {
                            let mut c = sh_menu.config.lock().unwrap();
                            c.hud_x = None;
                            c.hud_y = None;
                            let _ = c.save(&sh_menu.config_path);
                            c.hud_position.clone()
                        };
                        sh_menu.hud_pos_gen.fetch_add(1, Ordering::Relaxed);
                        #[cfg(target_os = "macos")]
                        if let Some(w) = app_handle.get_webview_window("hud") {
                            engine_app::position_macos_hud(&w, &preset, None);
                        }
                        #[cfg(not(target_os = "macos"))]
                        let _ = preset;
                    }
                    "quit" => {
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app_handle = tray.app_handle();
                        if let Some(w) = app_handle.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _tray = tray_builder.build(app)?;

            app.manage(shared);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let _ = window.hide();
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            engine_app::lib_list_folders,
            engine_app::lib_create_folder,
            engine_app::lib_update_folder,
            engine_app::lib_delete_folder,
            engine_app::lib_list_sessions,
            engine_app::lib_get_session,
            engine_app::lib_save_session,
            engine_app::lib_update_session,
            engine_app::lib_move_session,
            engine_app::lib_delete_session,
            engine_app::lib_rename_speakers,
            engine_app::lib_search,
            engine_app::lib_merge_sessions,
            engine_app::lib_open_root,
            engine_app::lib_extract_speaker,
            engine_app::vp_list,
            engine_app::vp_enroll_mic,
            engine_app::vp_rename,
            engine_app::vp_delete,
            engine_app::live_lock_speaker,
            engine_app::get_themes,
            engine_app::get_platform_info,
            engine_app::open_macos_privacy_settings,
            engine_app::get_config,
            engine_app::save_config,
            engine_app::set_hotkey_paused,
            engine_app::reset_hud_pos,
            engine_app::get_hud_state,
            engine_app::toggle_dictation,
            engine_app::get_dictation_log,
            engine_app::clear_dictation_log,
            engine_app::start_live,
            engine_app::stop_live,
            engine_app::clear_live,
            engine_app::save_live_archive,
            engine_app::start_file_job,
            engine_app::cancel_file_job,
            engine_app::get_file_srt,
            engine_app::get_state,
            engine_app::list_models,
            engine_app::download_model_cmd,
            engine_app::get_archive,
            engine_app::pick_files_native,
            engine_app::pick_folder_native,
            engine_app::reveal_path,
            engine_app::open_file_path,
            engine_app::save_text_dialog,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Green Voice");
}