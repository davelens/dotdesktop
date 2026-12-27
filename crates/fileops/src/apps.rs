//! Default application of a MIME type (MIME apps spec 1.0.1) and `Exec` expansion (Desktop Entry
//! spec).

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    mem::MaybeUninit,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::file_uri;

/// A valid application desktop entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Desktop file ID, such as `org.gnome.TextEditor.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub exec: String,
    pub name: Option<String>,
    pub icon: Option<String>,
    /// The `Path` key: the working folder of the app.
    pub work_dir: Option<PathBuf>,
}

impl App {
    /// A command that starts the app for `file`: `argv`, stdin from `/dev/null`, its own process
    /// group (a Ctrl-C to the caller's terminal does not reach the app), the `Path` working folder
    /// and an empty signal mask; `None` for a bad `Exec`.
    pub fn command(&self, file: &Path) -> Option<Command> {
        let argv = self.argv(file)?;
        let mut command = Command::new(&argv[0]);
        command
            .args(&argv[1..])
            .stdin(Stdio::null())
            .process_group(0);
        if let Some(dir) = &self.work_dir {
            command.current_dir(dir);
        }
        // std keeps the caller's signal mask in the child, so the signals that an event loop
        // blocks would stay blocked in the app.
        // SAFETY: sigemptyset and sigprocmask are async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                let mut set = MaybeUninit::<libc::sigset_t>::uninit();
                libc::sigemptyset(set.as_mut_ptr());
                match libc::sigprocmask(libc::SIG_SETMASK, set.as_ptr(), std::ptr::null_mut()) {
                    0 => Ok(()),
                    _ => Err(io::Error::last_os_error()),
                }
            });
        }
        Some(command)
    }

    /// The command line for `file`, by the "The Exec key" rules; `None` for a bad `Exec`.
    pub fn argv(&self, file: &Path) -> Option<Vec<String>> {
        // shortcut: lossy UTF-8 file path, pass OsString arguments when non-UTF-8 names must open
        let path = file.to_string_lossy();
        let mut argv = Vec::new();
        let mut has_file = false;
        for arg in split_exec(&self.exec)? {
            if arg == "%i" {
                if let Some(icon) = &self.icon {
                    argv.extend(["--icon".into(), icon.clone()]);
                }
                continue;
            }
            let mut out = String::new();
            let mut removed = false;
            let mut chars = arg.chars();
            while let Some(c) = chars.next() {
                if c != '%' {
                    out.push(c);
                    continue;
                }
                match (chars.next(), &self.name) {
                    (Some('f' | 'F'), _) => {
                        out.push_str(&path);
                        has_file = true;
                    }
                    (Some('u' | 'U'), _) => {
                        out.push_str(&file_uri(file));
                        has_file = true;
                    }
                    (Some('c'), Some(name)) => out.push_str(name),
                    (Some('k'), _) => out.push_str(&self.path.to_string_lossy()),
                    (Some('%'), _) => out.push('%'),
                    _ => removed = true,
                }
            }
            if !(out.is_empty() && removed) {
                argv.push(out);
            }
        }
        if argv.is_empty() {
            return None;
        }
        // As `xdg-open` does: the spec does not say where the file goes without a field code.
        if !has_file {
            argv.push(path.into_owned());
        }
        Some(argv)
    }
}

/// Arguments of an unescaped `Exec` value: split on spaces, double quotes group; `None` for an
/// unclosed quote or no argument.
fn split_exec(exec: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut arg: Option<String> = None;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => args.extend(arg.take()),
            '"' => {
                let arg = arg.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '`' | '$' | '\\') => arg.push(c),
                            c => {
                                arg.push('\\');
                                arg.push(c);
                            }
                        },
                        c => arg.push(c),
                    }
                }
            }
            c => arg.get_or_insert_default().push(c),
        }
    }
    args.extend(arg);
    (!args.is_empty()).then_some(args)
}

/// `(group, key, raw value)` of each key line of a desktop-entry-style file.
fn entries(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut group = "";
    text.lines().filter_map(move |line| {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name;
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((group, key.trim_end(), value.trim_start()))
    })
}

/// A string value with `\s`, `\n`, `\t`, `\r` and `\\` unescaped.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(c) => {
                out.push('\\');
                out.push(c);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Items of a semicolon list value; empty items are dropped.
fn list(value: &str) -> impl Iterator<Item = String> {
    value.split(';').filter(|s| !s.is_empty()).map(unescape)
}

/// The list items of each `key` line in `group`.
fn values(text: &str, group: &str, key: &str) -> Vec<String> {
    entries(text)
        .filter(|(g, k, _)| *g == group && *k == key)
        .flat_map(|(_, _, v)| list(v))
        .collect()
}

/// `(desktop file ID, path)` of each `.desktop` file below `dir`, sorted by ID.
fn desktop_files(dir: &Path) -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let (Ok(kind), Some(name)) = (
                entry.file_type(),
                entry.file_name().to_str().map(String::from),
            ) else {
                continue;
            };
            // Symlinked folders are not followed: no loops.
            if kind.is_dir() {
                walk(&entry.path(), &format!("{prefix}{name}-"), out);
            } else if name.ends_with(".desktop") {
                out.push((format!("{prefix}{name}"), entry.path()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

/// A desktop file: its app when it is a valid entry, and its `MimeType` list.
struct Desktop {
    app: Option<App>,
    mimes: Vec<String>,
}

fn read_desktop(id: &str, path: &Path) -> Desktop {
    let text = fs::read_to_string(path).unwrap_or_default();
    let get = |key: &str| {
        entries(&text)
            .find(|(g, k, _)| *g == "Desktop Entry" && *k == key)
            .map(|(_, _, v)| v)
    };
    let valid = get("Type") == Some("Application")
        && get("Hidden") != Some("true")
        && get("Terminal") != Some("true");
    let app = get("Exec").filter(|_| valid).map(|exec| App {
        id: id.into(),
        path: path.into(),
        exec: unescape(exec),
        name: get("Name").map(unescape),
        icon: get("Icon").map(unescape).filter(|i| !i.is_empty()),
        work_dir: get("Path")
            .map(unescape)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from),
    });
    let mimes = get("MimeType")
        .map(|v| list(v).collect())
        .unwrap_or_default();
    Desktop { app, mimes }
}

/// The default application of `mime` by the MIME apps spec 1.0.1 suggested algorithms.
/// `config_dirs` and `data_dirs` are `xdg::config_dirs` and `xdg::data_dirs` output; `desktops` is
/// `xdg::current_desktops` output. The files are read on each call.
// shortcut: no MIME subclass walk (text/x-csrc does not fall back to text/plain); load shared-mime-info subclasses when files without their own handler must open
// shortcut: Terminal=true entries are skipped; add a terminal lookup when terminal apps must open files
pub fn default_app(
    mime: &str,
    config_dirs: &[PathBuf],
    data_dirs: &[PathBuf],
    desktops: &[String],
) -> Option<App> {
    let files: Vec<Vec<(String, PathBuf)>> = data_dirs
        .iter()
        .map(|d| desktop_files(&d.join("applications")))
        .collect();
    // An ID resolves to the file of the first data dir that has it.
    let mut desktop: HashMap<&str, Desktop> = HashMap::new();
    for (id, path) in files.iter().flatten() {
        desktop.entry(id).or_insert_with(|| read_desktop(id, path));
    }
    let app = |id: &str| desktop.get(id).and_then(|d| d.app.as_ref());
    // Each level: its list folder, and its desktop files for a data dir.
    let levels: Vec<(PathBuf, &[(String, PathBuf)])> = config_dirs
        .iter()
        .map(|d| (d.clone(), &[][..]))
        .chain(
            data_dirs
                .iter()
                .zip(&files)
                .map(|(d, f)| (d.join("applications"), &f[..])),
        )
        .collect();
    let read = |dir: &Path, name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();

    let mut associated: Vec<&App> = Vec::new();
    let mut blacklist: HashSet<String> = HashSet::new();
    let mut add = |id: &str, blacklist: &HashSet<String>| {
        if let Some(app) = app(id)
            && !blacklist.contains(id)
            && !associated.iter().any(|a| a.id == id)
        {
            associated.push(app);
        }
    };
    for (dir, files) in &levels {
        let text = read(dir, "mimeapps.list");
        for id in values(&text, "Added Associations", mime) {
            add(&id, &blacklist);
        }
        blacklist.extend(values(&text, "Removed Associations", mime));
        for (id, _) in *files {
            if desktop[id.as_str()].mimes.iter().any(|m| m == mime) {
                add(id, &blacklist);
            }
        }
        blacklist.extend(files.iter().map(|(id, _)| id.clone()));
    }

    for (dir, _) in &levels {
        let names = desktops
            .iter()
            .map(|d| format!("{d}-mimeapps.list"))
            .chain(["mimeapps.list".into()]);
        for name in names {
            for id in values(&read(dir, &name), "Default Applications", mime) {
                if let Some(app) = associated.iter().find(|a| a.id == id) {
                    return Some((*app).clone());
                }
            }
        }
    }
    associated.first().map(|a| (*a).clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TempDir;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn entry(mimes: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName=A\nExec=a %f\nMimeType={mimes}\n")
    }

    /// Config home `config`, data home `home`, data dir `sys`.
    struct Fixture(TempDir);

    impl Fixture {
        fn new(test: &str) -> Fixture {
            Fixture(TempDir::new(&format!("apps-{test}")))
        }

        fn config(&self, name: &str, text: &str) {
            write(&self.0.0.join("config").join(name), text);
        }

        fn app(&self, dir: &str, id_path: &str, text: &str) {
            write(&self.0.0.join(dir).join("applications").join(id_path), text);
        }

        fn lookup(&self, mime: &str, desktops: &[&str]) -> Option<App> {
            let root = &self.0.0;
            let desktops: Vec<String> = desktops.iter().map(|d| d.to_string()).collect();
            default_app(
                mime,
                &[root.join("config")],
                &[root.join("home"), root.join("sys")],
                &desktops,
            )
        }

        fn id(&self, mime: &str, desktops: &[&str]) -> Option<String> {
            self.lookup(mime, desktops).map(|a| a.id)
        }
    }

    fn app(exec: &str) -> App {
        App {
            id: "a.desktop".into(),
            path: "/apps/a.desktop".into(),
            exec: exec.into(),
            name: Some("A".into()),
            icon: Some("ic".into()),
            work_dir: None,
        }
    }

    fn argv(exec: &str) -> Option<Vec<String>> {
        app(exec).argv(Path::new("/d/my file.txt"))
    }

    #[test]
    fn argv_field_codes() {
        assert_eq!(argv("foo %f").unwrap(), ["foo", "/d/my file.txt"]);
        assert_eq!(argv("foo %U").unwrap(), ["foo", "file:///d/my%20file.txt"]);
        assert_eq!(
            argv("foo %i %c %k 100%%").unwrap(),
            [
                "foo",
                "--icon",
                "ic",
                "A",
                "/apps/a.desktop",
                "100%",
                "/d/my file.txt"
            ]
        );
        assert_eq!(argv("foo %d %f").unwrap(), ["foo", "/d/my file.txt"]);
        assert_eq!(
            argv("foo --x=%d").unwrap(),
            ["foo", "--x=", "/d/my file.txt"]
        );
        let mut bare = app("foo %i %c");
        (bare.icon, bare.name) = (None, None);
        assert_eq!(bare.argv(Path::new("/f")).unwrap(), ["foo", "/f"]);
    }

    #[test]
    fn argv_quoting() {
        assert_eq!(
            argv(r#""/opt/my app/run" --title="a \"b\"" %f"#).unwrap(),
            ["/opt/my app/run", r#"--title=a "b""#, "/d/my file.txt"]
        );
        let fx = Fixture::new("argv_quoting");
        fx.app(
            "home",
            "q.desktop",
            "[Desktop Entry]\nType=Application\nExec=sh -c \"echo \\\\\"hi\\\\\"\" %f\nMimeType=text/plain;\n",
        );
        let app = fx.lookup("text/plain", &[]).unwrap();
        assert_eq!(app.exec, r#"sh -c "echo \"hi\"" %f"#);
        assert_eq!(
            app.argv(Path::new("/f")).unwrap(),
            ["sh", "-c", r#"echo "hi""#, "/f"]
        );
    }

    #[test]
    fn command_from_argv_and_path() {
        let mut a = app("foo -n %f");
        a.work_dir = Some("/w".into());
        let command = a.command(Path::new("/f")).unwrap();
        assert_eq!(command.get_program(), "foo");
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["-n", "/f"]);
        assert_eq!(command.get_current_dir(), Some(Path::new("/w")));
        assert!(app("foo \"bar").command(Path::new("/f")).is_none());
    }

    #[test]
    fn argv_appends_path_without_field_code() {
        assert_eq!(argv("foo  -n").unwrap(), ["foo", "-n", "/d/my file.txt"]);
    }

    #[test]
    fn argv_unclosed_quote_is_none() {
        assert_eq!(argv(r#"foo "bar %f"#), None);
        assert_eq!(argv(r#"foo "bar\"#), None);
        assert_eq!(argv(""), None);
        assert_eq!(argv("  "), None);
        assert_eq!(argv("%d"), None);
    }

    #[test]
    fn default_from_user_list() {
        let fx = Fixture::new("default_from_user_list");
        fx.config(
            "mimeapps.list",
            "[Default Applications]\ntext/plain=missing.desktop;b.desktop;\n",
        );
        fx.app("sys", "a.desktop", &entry("text/plain;"));
        fx.app("sys", "b.desktop", &entry("text/plain;"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("b.desktop"));
        assert_eq!(fx.id("image/png", &[]), None);
    }

    #[test]
    fn default_must_be_associated() {
        let fx = Fixture::new("default_must_be_associated");
        fx.config(
            "mimeapps.list",
            "[Default Applications]\ntext/plain=b.desktop\n",
        );
        fx.app("sys", "a.desktop", &entry("text/plain;"));
        fx.app("sys", "b.desktop", &entry("image/png;"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("a.desktop"));
    }

    #[test]
    fn desktop_specific_list_first() {
        let fx = Fixture::new("desktop_specific_list_first");
        fx.config(
            "mimeapps.list",
            "[Default Applications]\ntext/plain=a.desktop\n",
        );
        fx.config(
            "sway-mimeapps.list",
            "[Default Applications]\ntext/plain=b.desktop\n",
        );
        fx.app("sys", "a.desktop", &entry("text/plain;"));
        fx.app("sys", "b.desktop", &entry("text/plain;"));
        assert_eq!(fx.id("text/plain", &["sway"]).as_deref(), Some("b.desktop"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("a.desktop"));
    }

    #[test]
    fn added_and_removed_associations() {
        let fx = Fixture::new("added_and_removed_associations");
        fx.config(
            "mimeapps.list",
            "[Added Associations]\ntext/plain=c.desktop;\n\n[Removed Associations]\ntext/plain=a.desktop;\n",
        );
        fx.app("sys", "a.desktop", &entry("text/plain;"));
        fx.app("sys", "b.desktop", &entry("text/plain;"));
        fx.app("sys", "c.desktop", &entry("image/png;"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("c.desktop"));
        fx.config(
            "mimeapps.list",
            "[Removed Associations]\ntext/plain=a.desktop;\n[Default Applications]\ntext/plain=a.desktop\n",
        );
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("b.desktop"));
    }

    #[test]
    fn hidden_entry_hides_lower() {
        let fx = Fixture::new("hidden_entry_hides_lower");
        fx.app("sys", "a.desktop", &entry("text/plain;"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("a.desktop"));
        fx.app("home", "a.desktop", "[Desktop Entry]\nHidden=true\n");
        assert_eq!(fx.id("text/plain", &[]), None);
    }

    #[test]
    fn terminal_and_non_application_entries_skipped() {
        let fx = Fixture::new("terminal_and_non_application_entries_skipped");
        let terminal = entry("text/plain;") + "Terminal=true\n";
        fx.app("sys", "a.desktop", &terminal);
        fx.app(
            "sys",
            "b.desktop",
            &entry("text/plain;").replace("Application", "Link"),
        );
        fx.app(
            "sys",
            "c.desktop",
            &entry("text/plain;").replace("Exec=a %f\n", ""),
        );
        fx.app("sys", "d.desktop", &entry("text/plain;"));
        assert_eq!(fx.id("text/plain", &[]).as_deref(), Some("d.desktop"));
    }

    #[test]
    fn subfolder_desktop_id() {
        let fx = Fixture::new("subfolder_desktop_id");
        fx.app(
            "sys",
            "kde/foo.desktop",
            &(entry("text/plain;") + "Icon=ic\nPath=/w\n# c\nName[fr]=B\n"),
        );
        let app = fx.lookup("text/plain", &[]).unwrap();
        assert_eq!(app.id, "kde-foo.desktop");
        assert_eq!(app.name.as_deref(), Some("A"));
        assert_eq!(app.icon.as_deref(), Some("ic"));
        assert_eq!(app.work_dir, Some(PathBuf::from("/w")));
    }

    #[test]
    fn no_app_is_none() {
        let fx = Fixture::new("no_app_is_none");
        assert_eq!(fx.id("text/plain", &[]), None);
        fx.config(
            "mimeapps.list",
            "[Default Applications]\ntext/plain=missing.desktop\n",
        );
        assert_eq!(fx.id("text/plain", &[]), None);
    }
}
