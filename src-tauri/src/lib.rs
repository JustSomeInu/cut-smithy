//! Cut Smithy: lossless video cutting and merging with ffmpeg stream copy.

#[allow(dead_code)] // the same file in other apps of the suite, which use different parts
mod captions;
mod caption_editor;
mod commands;
mod config;
mod detect;
mod error;
mod exact;
mod finish;
mod jobs;
#[cfg(test)]
mod language_tests;
mod media;
mod merge;
mod open;
mod paths;
mod plan;
mod process;
mod project;
mod report;
mod rotate;
#[cfg(target_os = "linux")]
mod stream;
mod subtitles;
#[allow(dead_code)] // the same file in every app, which use different parts
mod suite;
mod update;
mod tools;
mod transcript;
mod waveform;
mod window;

use std::time::{Duration, Instant};

use tauri::{Manager, RunEvent};

pub fn run() {
    let app = tauri::Builder::default()
        // First, so that a second copy ends before it does anything else.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| open::second_copy(app, &args, &cwd)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri::plugin::Builder::<tauri::Wry>::new("language").js_init_script(suite::language_script(commands::suite_dir())).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(window::check_saved())
        .plugin(window::state())
        .manage(commands::AppState::new(finish::Countdown::new(Duration::from_secs(1), suite::sleep_now)))
        .setup(|app| {
            #[cfg(target_os = "linux")]
            app.manage(stream::Streamer::default());
            window::show(app.handle());
            open::first_copy(app.handle());
            commands::register();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::newer_version,
            commands::open_download_page,
            commands::tools_status,
            commands::download_tools,
            commands::probe_media,
            commands::stream_url,
            commands::scan_keyframes,
            commands::open_gop,
            commands::exact_check,
            commands::scan_waveform,
            commands::cancel_waveform,
            commands::grab_frame,
            commands::save_frame,
            commands::plan_cut,
            commands::plan_merge,
            commands::transcribe,
            commands::find_captions,
            commands::read_captions,
            commands::make_captions,
            commands::save_captions,
            commands::run_captions,
            commands::load_caption_draft,
            commands::save_caption_draft,
            commands::run_cut,
            commands::run_merge,
            commands::detect_splits,
            commands::cancel_job,
            commands::get_config,
            commands::put_config,
            commands::load_session,
            commands::save_session,
            commands::clear_sessions,
            commands::save_project,
            commands::load_project,
            commands::find_near,
            commands::open_path,
            commands::reveal_path,
            commands::take_opened,
            commands::cancel_sleep,
            commands::send_targets,
            commands::send_to,
            commands::error_report,
            commands::caption_info,
            commands::download_model,
            commands::cancel_model_download,
        ])
        .build(tauri::generate_context!())
        .expect("error while building cut-forge");

    app.run(|handle, event| match event {
        RunEvent::Exit => {
            // Kill ffmpeg/ffprobe children and give them a moment to exit so
            // no half-written outputs or orphaned processes are left behind.
            let state = handle.state::<commands::AppState>();
            state.cancel_all();
            let deadline = Instant::now() + Duration::from_millis(1500);
            while state.is_running() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            open::add(handle, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
            window::to_front(handle);
        }
        _ => {}
    });
}
