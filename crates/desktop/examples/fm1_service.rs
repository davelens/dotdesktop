//! Smoke fixture: a fake `org.freedesktop.FileManager1` that prints each `ShowFolders` call.
//! It runs only on the smoke's private session bus (`DBUS_SESSION_BUS_ADDRESS`).

use std::io::Write;

struct Fm;

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Fm {
    fn show_folders(&self, uris: Vec<String>, startup_id: String) {
        println!(
            "fm1 ShowFolders uris={} startup_id={startup_id}",
            uris.join(",")
        );
        std::io::stdout().flush().ok();
    }
}

fn main() -> zbus::Result<()> {
    zbus::block_on(async {
        let _conn = zbus::connection::Builder::session()
            .name("org.freedesktop.FileManager1")
            .serve_at("/org/freedesktop/FileManager1", Fm)
            .build()
            .await?;
        println!("fm1 ready");
        std::io::stdout().flush().ok();
        std::future::pending::<()>().await;
        Ok(())
    })
}
