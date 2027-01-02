//! The TalkOS service. Runs once per user, started with the desktop.

use std::path::{Path, PathBuf};

use talkos_core::core::assistant::self_repair::is_left_behind;
use talkos_core::core::assistant::{folder_levels, self_test};
use talkos_core::core::exec::{keeper, lock};
use talkos_core::core::paths;
use talkos_core::core::settings::Settings;
use talkos_service::server;

fn main() {
    if std::env::args().nth(1).as_deref() == Some(keeper::KEEP) {
        keeper::keep();
    }
    if std::env::args().any(|a| a == "--version") {
        println!("talkosd {}", talkos_core::core::this_version());
        return;
    }
    if std::env::args().nth(1).as_deref() == Some(self_test::FLAG) {
        // Before anything of the person's is opened.
        std::process::exit(talkos_service::self_test::run(std::env::args().nth(2)));
    }
    // Whatever it opens starts where the person is at home.
    let _ = std::env::set_current_dir(talkos_core::core::paths::home_dir());
    let changed = talkos_core::core::stores::at("self").join("bin/talkosd");
    switch_to_changed_version(&changed);

    keep_out_of_folders();
    keeper::can_keep();
    let started = talkos_service::assistant().and_then(|assistant| {
        let listener = server::listen(&paths::socket_path()).map_err(|e| e.to_string())?;
        Ok((listener, assistant))
    });
    match started {
        Ok((listener, assistant)) => {
            // It came up, so a self-changed version has proved itself.
            let _ = std::fs::remove_file(trial_marker(&changed));
            server::serve(listener, assistant);
        }
        Err(e) => {
            eprintln!("talkosd: {e}");
            std::process::exit(1);
        }
    }
}

/// The folders that are closed to him, held by the system before anything of
/// his begins.
fn keep_out_of_folders() {
    let home = paths::home_dir();
    let Ok(settings) = Settings::load() else {
        return;
    };
    lock::shut_himself_in(&folder_levels::for_the_lock(&settings, &home));
}

fn trial_marker(changed: &Path) -> PathBuf {
    changed.with_extension("trying")
}

/// Run the version TalkOS built of itself, if there is one. The marker stays
/// behind when that version fails to start, and then the installed one runs,
/// so a bad change can never lock the user out.
fn switch_to_changed_version(changed: &Path) {
    use std::os::unix::process::CommandExt;
    let marker = trial_marker(changed);
    let is_it = std::env::current_exe().is_ok_and(|me| me == *changed);
    if is_it || !changed.is_file() {
        return;
    }
    if is_left_behind(changed) {
        eprintln!("talkosd: a newer version was installed, so the changed one rests");
        let _ = std::fs::rename(changed, changed.with_extension("before-the-update"));
        return;
    }
    if marker.exists() {
        eprintln!("talkosd: the changed version didn't start, using the installed one");
        let _ = std::fs::rename(changed, changed.with_extension("failed"));
        let _ = std::fs::remove_file(marker);
        return;
    }
    if std::fs::write(&marker, "").is_ok() {
        let error = std::process::Command::new(changed)
            .args(std::env::args_os().skip(1))
            .exec();
        eprintln!("talkosd: cannot run the changed version: {error}");
    }
}
