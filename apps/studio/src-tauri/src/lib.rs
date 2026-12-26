//! OFAST Studio: the desktop app around `ofast-core` (`docs/user-guide/README.md`).
//!
//! A Tauri 2 window whose web UI (`apps/studio/src`, React) calls the commands below; every file is read through
//! `ofast-core`, as the CLI does. What it does so far: finds CS2, Unreal Engine 5.8 and OFAST's Unreal project
//! ([`commands::environment`]), lists the demos in CS2's replays folder ([`commands::list_demos`], again when they
//! change: [`commands::demos_stamp`]) and sums a demo
//! up — rounds, scores, kill feed, highlights ([`commands::summarize_demo`]). [`unreal`] sends rounds to Unreal and
//! renders them; [`storage`] shows what all that takes on the disk and deletes what the user picks.

pub mod commands;
pub mod storage;
pub mod unreal;

/// Starts the app: the window, its plugins (the native file dialog; the updater, which reads the latest release's
/// `latest.json` on GitHub and installs a newer Studio signed by the release workflow, and the process plugin that
/// restarts it after), its commands and their state; on the way out, stops what a sending left running.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(commands::Summaries::default())
        .manage(commands::Radars::default())
        .manage(unreal::Sending::default())
        .manage(storage::Listed::default())
        .invoke_handler(tauri::generate_handler![
            commands::environment,
            commands::list_demos,
            commands::demos_stamp,
            commands::summarize_demo,
            commands::radar_round,
            commands::radar_image,
            unreal::send_to_unreal,
            unreal::update_cameras,
            unreal::sent_rounds,
            unreal::open_in_unreal,
            unreal::render_round,
            unreal::open_render_folder,
            storage::storage_report,
            storage::unreal_caches,
            storage::delete_storage,
            storage::open_storage_item,
        ])
        .build(tauri::generate_context!())
        .expect("OFAST Studio failed to start")
        .run(|_, event| {
            // Closing the Studio stops a sending's Unreal, rather than leaving it importing unseen.
            if let tauri::RunEvent::Exit = event {
                unreal::stop_sending();
            }
        });
}
