//! Opening a desktop entry: a file with its default application, a folder through
//! `org.freedesktop.FileManager1`; and reaping the started apps.

use std::os::unix::process::ExitStatusExt;

use crate::State;

impl State {
    // shortcut: no startup notification or xdg-activation token; pass XDG_ACTIVATION_TOKEN when new windows must get focus
    pub fn open(&mut self, item: &crate::icon::Item, uri: &str) {
        let Some(entry) = item.file().filter(|e| e.kind == fileops::Kind::File) else {
            show_folder(uri);
            return;
        };
        let mime = self.mime_db.mime_type(&entry.name, entry.kind).to_string();
        let env = |key: &str| std::env::var(key).ok();
        let app = fileops::default_app(
            &mime,
            &fileops::config_dirs(env),
            &fileops::data_dirs(env),
            &fileops::current_desktops(env),
        );
        let Some(app) = app else {
            println!("open uri={uri} mime={mime} app=none");
            return;
        };
        let Some(mut command) = app.command(&entry.path) else {
            eprintln!("warning: open {uri}: {}: bad Exec", app.id);
            return;
        };
        match command.spawn() {
            Ok(child) => {
                println!(
                    "open uri={uri} mime={mime} app={} pid={}",
                    app.id,
                    child.id()
                );
                self.children.push(child);
            }
            Err(e) => eprintln!("warning: open {uri}: {}: {e}", app.id),
        }
    }
}

/// Calls `ShowFolders` on the session bus in a short thread, so a slow or bus-activated file
/// manager does not block the desktop. The connection ends with the thread.
// shortcut: no startup id (empty startup_id); pass an XDG activation token when the file manager window must get focus
fn show_folder(uri: &str) {
    let uri = uri.to_string();
    let thread = std::thread::Builder::new()
        .name("open-folder".into())
        .spawn({
            let uri = uri.clone();
            move || {
                let reply = zbus::block_on(async {
                    let conn = zbus::Connection::session().await?;
                    conn.call_method(
                        Some("org.freedesktop.FileManager1"),
                        "/org/freedesktop/FileManager1",
                        Some("org.freedesktop.FileManager1"),
                        "ShowFolders",
                        &(vec![uri.as_str()], ""),
                    )
                    .await
                });
                match reply {
                    Ok(_) => println!(
                        "open uri={uri} kind=folder dbus=org.freedesktop.FileManager1.ShowFolders"
                    ),
                    Err(e) => eprintln!("warning: open {uri}: org.freedesktop.FileManager1: {e}"),
                }
            }
        });
    if let Err(e) = thread {
        eprintln!("warning: open {uri}: {e}");
    }
}

impl State {
    /// Drops the started apps that have exited; called on SIGCHLD.
    pub fn reap(&mut self) {
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(Some(status)) => {
                match (status.code(), status.signal()) {
                    (Some(code), _) => println!("child pid={} exit={code}", child.id()),
                    (_, Some(signal)) => println!("child pid={} signal={signal}", child.id()),
                    _ => println!("child pid={}", child.id()),
                }
                false
            }
            Ok(None) => true,
            Err(e) => {
                eprintln!("warning: child pid={}: {e}", child.id());
                false
            }
        });
    }
}
