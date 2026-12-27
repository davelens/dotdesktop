//! Opening a desktop entry with its default application, and reaping the started apps.

use std::os::unix::process::ExitStatusExt;

use crate::State;

impl State {
    // shortcut: no startup notification or xdg-activation token; pass XDG_ACTIVATION_TOKEN when new windows must get focus
    pub fn open(&mut self, entry: &fileops::Entry, uri: &str) {
        if entry.kind == fileops::Kind::Folder {
            println!("open skip kind=folder uri={uri}");
            return;
        }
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
