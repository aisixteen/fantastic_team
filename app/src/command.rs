//! THE COMMAND (#548): `fantastic_team` in any terminal, as VS Code does with `code`. A person
//! asks for it from the app's menu ([`crate::window`]); nothing here runs by itself.
//!
//! ```text
//!   macOS    links in /usr/local/bin
//!   Linux    links in ~/.local/bin; a package put the programs in /usr/bin: nothing to do
//!   Windows  the app's folder in the person's own Path (HKCU\Environment), never the machine's
//! ```
//!
//! What is there is looked at first: only a free name, or a dead link of ours (the app was moved),
//! is written; any other file or link is left alone and named. No password is asked for: without
//! the right to write, the answer holds the line to run.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// The two programs, side by side in the app's folder, and the names of their commands.
pub const NAMES: [&str; 2] = ["fantastic_team", "fantastic_team_app"];

/// The folder a Linux package puts the programs in.
const PACKAGE: &str = "/usr/bin";

/// How this system reaches the commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A link per program in `links`; `searched` is false when the PATH does not name it.
    Links {
        programs: PathBuf,
        links: PathBuf,
        searched: bool,
    },
    /// The system's package put the programs in this folder, on every PATH.
    Package(PathBuf),
    /// Windows: the app's folder is an entry of the person's own Path.
    UserPath { programs: PathBuf },
}

/// What an action did, in the words the person reads ([`fmt::Display`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Links were made in `folder`; `line` is what a shell needs that does not search it.
    Installed {
        folder: PathBuf,
        line: Option<String>,
    },
    /// Both commands were there before.
    Already {
        folder: PathBuf,
        line: Option<String>,
    },
    /// Something else has a name: nothing was written.
    Taken(Vec<String>),
    /// No right to write in `folder`: the lines that do it by hand.
    NoRights { folder: PathBuf, lines: Vec<String> },
    /// No such program beside the app.
    Missing(PathBuf),
    /// The links that went, what was left alone, and the lines for what this app may not delete.
    Removed {
        gone: Vec<PathBuf>,
        left: Vec<String>,
        lines: Vec<String>,
    },
    /// The package's programs are the package's to remove.
    Packaged(PathBuf),
    /// Windows: the folder is in the person's Path now, or out of it.
    PathChanged { folder: PathBuf, added: bool },
    /// The system refused.
    Failed(String),
}

impl fmt::Display for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [team, app] = NAMES;
        let hint = |line: &Option<String>| {
            line.as_ref().map_or_else(String::new, |l| {
                format!("\nIf a new terminal does not find them, add this line to your shell's start file:\n{l}")
            })
        };
        match self {
            Answer::Installed { folder, line } => write!(
                f,
                "`{team}` and `{app}` are installed in {}. Open a new terminal to use them.{}",
                folder.display(),
                hint(line)
            ),
            Answer::Already { folder, line } => write!(
                f,
                "`{team}` and `{app}` are already installed in {}.{}",
                folder.display(),
                hint(line)
            ),
            Answer::Taken(what) => write!(
                f,
                "Nothing was installed. This is there already and is left alone:\n{}",
                what.join("\n")
            ),
            Answer::NoRights { folder, lines } => write!(
                f,
                "This app may not write in {}. Run this in a terminal:\n{}",
                folder.display(),
                lines.join("\n")
            ),
            Answer::Missing(program) => write!(
                f,
                "Nothing was installed: there is no program at {}.",
                program.display()
            ),
            Answer::Removed { gone, left, lines } => {
                let mut said = Vec::new();
                if gone.is_empty() && lines.is_empty() {
                    said.push("No command of this app is installed.".to_string());
                }
                said.extend(gone.iter().map(|p| format!("Removed {}.", p.display())));
                said.extend(left.iter().map(|w| format!("Left alone: {w}")));
                if !lines.is_empty() {
                    said.push("This app may not delete the rest. Run this in a terminal:".into());
                    said.extend(lines.iter().cloned());
                }
                f.write_str(&said.join("\n"))
            }
            Answer::Packaged(folder) => write!(
                f,
                "The system's package put the commands in {}. They go when the package is removed.",
                folder.display()
            ),
            // Nothing tells the running desktop of the change: a new session reads it.
            Answer::PathChanged {
                folder,
                added: true,
            } => write!(
                f,
                "{} is in your Path now. Sign out and in again; after that a terminal finds `{team}` and `{app}`.",
                folder.display()
            ),
            Answer::PathChanged {
                folder,
                added: false,
            } => write!(
                f,
                "{} is out of your Path. Terminals may still find the commands until you sign out.",
                folder.display()
            ),
            Answer::Failed(why) => write!(f, "It did not work: {why}"),
        }
    }
}

/// The place of the app that runs now.
pub fn here() -> Result<Place, String> {
    let exe = std::env::current_exe().map_err(|e| format!("this app's own path: {e}"))?;
    // The program itself, not a link it was started by. Windows makes no link, and a resolved
    // path there has a prefix no Path entry has.
    let exe = if cfg!(windows) {
        exe
    } else {
        exe.canonicalize()
            .map_err(|e| format!("{}: {e}", exe.display()))?
    };
    let programs = exe
        .parent()
        .ok_or_else(|| format!("{} is in no folder", exe.display()))?;
    place(
        std::env::consts::OS,
        programs,
        std::env::var_os("HOME").as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

/// [`here`] with the system named: `programs` is the folder the app runs from, `home` and `path`
/// the variables `HOME` and `PATH`.
pub fn place(
    os: &str,
    programs: &Path,
    home: Option<&OsStr>,
    path: Option<&OsStr>,
) -> Result<Place, String> {
    let programs = programs.to_path_buf();
    match os {
        // every terminal searches it; an app started from Finder has a shorter PATH, which says
        // nothing of a terminal's
        "macos" => Ok(Place::Links {
            programs,
            links: "/usr/local/bin".into(),
            searched: true,
        }),
        "linux" if programs == Path::new(PACKAGE) => Ok(Place::Package(programs)),
        "linux" => {
            let links = home
                .map(Path::new)
                .filter(|h| h.is_absolute())
                .ok_or("HOME names no folder")?
                .join(".local/bin");
            let searched = path.is_some_and(|p| std::env::split_paths(p).any(|d| d == links));
            Ok(Place::Links {
                programs,
                links,
                searched,
            })
        }
        "windows" => Ok(Place::UserPath { programs }),
        other => Err(format!("no way to install the command on {other}")),
    }
}

/// What has a command's name now.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Free,
    /// A link that leads to this app's program.
    Ours,
    /// This app's program itself: the app runs from the folder of the links.
    Program,
    /// A link to a program of this name that is gone: the app was moved.
    Dead(String),
    /// Anything else.
    Other(String),
}

/// Look at `at`, where the link to `program` goes. Nothing is changed.
fn look(at: &Path, program: &Path) -> io::Result<Found> {
    let meta = match fs::symlink_metadata(at) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Found::Free),
        Err(e) => return Err(e),
    };
    let same = matches!((at.canonicalize(), program.canonicalize()), (Ok(a), Ok(b)) if a == b);
    let named = |what: &str| format!("{}: {what}", at.display());
    if !meta.file_type().is_symlink() {
        return Ok(match (same, meta.is_dir()) {
            (true, _) => Found::Program,
            (_, true) => Found::Other(named("a folder")),
            _ => Found::Other(named("another file")),
        });
    }
    if same {
        return Ok(Found::Ours);
    }
    let to = fs::read_link(at)?;
    let dead = fs::metadata(at).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    Ok(if dead && to.file_name() == at.file_name() {
        Found::Dead(named(&format!("a link to {}, which is gone", to.display())))
    } else {
        Found::Other(named(&format!("a link to {}", to.display())))
    })
}

/// Make the link `at` to `program`; a name that is taken is an error, never replaced.
#[cfg(unix)]
fn link(program: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(program, at)
}

/// Windows has the Path instead ([`Place::UserPath`]).
#[cfg(not(unix))]
fn link(_program: &Path, _at: &Path) -> io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}

/// `p` as one word of a shell line.
fn word(p: &Path) -> String {
    let s = p.to_string_lossy();
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        s.into_owned()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// The line that makes the link `at` by hand: its folder first when there is none, and a dead
/// link of ours out of the way.
fn sudo_link(program: &Path, at: &Path, folder: Option<&Path>, dead: bool) -> String {
    let mut line = String::new();
    if let Some(d) = folder {
        line += &format!("sudo mkdir -p {} && ", word(d));
    }
    if dead {
        line += &format!("sudo rm {} && ", word(at));
    }
    line + &format!("sudo ln -s {} {}", word(program), word(at))
}

impl Place {
    /// Install both commands, or say why not. Either name taken by something else: neither is
    /// written.
    pub fn install(&self) -> Answer {
        let (programs, links, searched) = match self {
            Place::Links {
                programs,
                links,
                searched,
            } => (programs, links, *searched),
            Place::Package(folder) => {
                return Answer::Already {
                    folder: folder.clone(),
                    line: None,
                }
            }
            Place::UserPath { programs } => {
                let program =
                    |name| programs.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
                if let Some(missing) = NAMES.map(program).into_iter().find(|p| !p.is_file()) {
                    return Answer::Missing(missing);
                }
                let folder = programs.clone();
                return match edit_path(with_folder, programs, user_path::read, user_path::write) {
                    Ok(true) => Answer::PathChanged {
                        folder,
                        added: true,
                    },
                    Ok(false) => Answer::Already { folder, line: None },
                    Err(e) => Answer::Failed(format!("your Path: {e}")),
                };
            }
        };
        let (mut todo, mut taken) = (Vec::new(), Vec::new());
        for name in NAMES {
            let (program, at) = (programs.join(name), links.join(name));
            if !program.is_file() {
                return Answer::Missing(program);
            }
            match look(&at, &program) {
                Ok(Found::Ours | Found::Program) => {}
                Ok(Found::Free) => todo.push((program, at, false)),
                Ok(Found::Dead(_)) => todo.push((program, at, true)),
                Ok(Found::Other(what)) => taken.push(what),
                Err(e) => return Answer::Failed(format!("{}: {e}", at.display())),
            }
        }
        if !taken.is_empty() {
            return Answer::Taken(taken);
        }
        let folder = links.clone();
        let line = (!searched).then(|| format!("export PATH=\"{}:$PATH\"", links.display()));
        if todo.is_empty() {
            return Answer::Already { folder, line };
        }
        let mut lines = Vec::new();
        for (program, at, dead) in todo {
            let put = fs::create_dir_all(links)
                .and_then(|()| if dead { fs::remove_file(&at) } else { Ok(()) })
                .and_then(|()| link(&program, &at));
            match put {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                    let no_folder = (!links.is_dir()).then_some(links.as_path());
                    lines.push(sudo_link(&program, &at, no_folder, dead));
                }
                Err(e) => return Answer::Failed(format!("{}: {e}", at.display())),
            }
        }
        if lines.is_empty() {
            Answer::Installed { folder, line }
        } else {
            Answer::NoRights { folder, lines }
        }
    }

    /// Delete the links that lead to this app, and nothing else.
    pub fn remove(&self) -> Answer {
        let (mut gone, mut left, mut lines) = (Vec::new(), Vec::new(), Vec::new());
        match self {
            Place::Package(folder) => return Answer::Packaged(folder.clone()),
            Place::UserPath { programs } => {
                match edit_path(without_folder, programs, user_path::read, user_path::write) {
                    Ok(true) => {
                        return Answer::PathChanged {
                            folder: programs.clone(),
                            added: false,
                        }
                    }
                    Ok(false) => {}
                    Err(e) => return Answer::Failed(format!("your Path: {e}")),
                }
            }
            Place::Links {
                programs, links, ..
            } => {
                for name in NAMES {
                    let at = links.join(name);
                    match look(&at, &programs.join(name)) {
                        Ok(Found::Free) => {}
                        Ok(Found::Ours) => match fs::remove_file(&at) {
                            Ok(()) => gone.push(at),
                            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                                lines.push(format!("sudo rm {}", word(&at)));
                            }
                            Err(e) => return Answer::Failed(format!("{}: {e}", at.display())),
                        },
                        Ok(Found::Program) => {
                            left.push(format!("{}: this app's own program", at.display()));
                        }
                        Ok(Found::Dead(what) | Found::Other(what)) => left.push(what),
                        Err(e) => return Answer::Failed(format!("{}: {e}", at.display())),
                    }
                }
            }
        }
        Answer::Removed { gone, left, lines }
    }

    /// The app was moved: a link of ours leads to a place that is gone, so the command has to be
    /// installed again.
    pub fn moved(&self) -> bool {
        let Place::Links {
            programs, links, ..
        } = self
        else {
            return false;
        };
        NAMES.iter().any(|name| {
            matches!(
                look(&links.join(name), &programs.join(name)),
                Ok(Found::Dead(_))
            )
        })
    }
}

/// Does the Path entry `entry` name `folder`? Windows tells neither case nor a last backslash
/// apart.
fn names(entry: &str, folder: &str) -> bool {
    let clean = |s: &str| {
        s.trim()
            .trim_matches('"')
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    clean(entry) == clean(folder)
}

/// The Windows Path `path` with `folder` as its last entry; `None` when it names it already. What
/// was there keeps its order and its text (`%VARIABLES%` too).
pub fn with_folder(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|e| names(e, folder)) {
        return None;
    }
    let path = path.trim_end_matches(';');
    Some(if path.is_empty() {
        folder.to_string()
    } else {
        format!("{path};{folder}")
    })
}

/// The Windows Path `path` without `folder`; `None` when no entry names it.
pub fn without_folder(path: &str, folder: &str) -> Option<String> {
    let kept: Vec<&str> = path.split(';').filter(|e| !names(e, folder)).collect();
    (kept.len() < path.split(';').count()).then(|| kept.join(";"))
}

/// Change the Path that `read` gives with `change` for `folder`, and `write` it when that changes
/// anything: whether it did.
fn edit_path(
    change: fn(&str, &str) -> Option<String>,
    folder: &Path,
    read: impl FnOnce() -> io::Result<String>,
    write: impl FnOnce(&str) -> io::Result<()>,
) -> io::Result<bool> {
    // no letter of the folder is lost on the way in
    let folder = folder.to_str().ok_or(ErrorKind::InvalidData)?;
    match change(&read()?, folder) {
        Some(path) => write(&path).map(|()| true),
        None => Ok(false),
    }
}

/// The person's own Path in the registry, `HKCU\Environment`.
#[cfg(windows)]
mod user_path {
    use std::ffi::OsString;
    use std::io::{self, ErrorKind};

    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, REG_SZ};
    use winreg::types::FromRegValue;
    use winreg::{RegKey, RegValue};

    const NAME: &str = "Path";

    fn key() -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
    }

    /// The value as it is kept, its `%VARIABLES%` not filled in; `None` when there is none.
    fn raw(key: &RegKey) -> io::Result<Option<RegValue<'static>>> {
        match key.get_raw_value(NAME) {
            Ok(v) if v.vtype == REG_SZ || v.vtype == REG_EXPAND_SZ => Ok(Some(v)),
            Ok(_) => Err(ErrorKind::InvalidData.into()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn read() -> io::Result<String> {
        match raw(&key()?)? {
            // text this app could not write back whole is not touched
            Some(v) => OsString::from_reg_value(&v)?
                .into_string()
                .map_err(|_| ErrorKind::InvalidData.into()),
            None => Ok(String::new()),
        }
    }

    /// Write `path` as the kind of value it was.
    pub fn write(path: &str) -> io::Result<()> {
        let key = key()?;
        let vtype = raw(&key)?.map_or(REG_EXPAND_SZ, |v| v.vtype);
        let bytes: Vec<u8> = path
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        key.set_raw_value(
            NAME,
            &RegValue {
                bytes: bytes.into(),
                vtype,
            },
        )
    }
}

/// Only Windows keeps the Path in a registry.
#[cfg(not(windows))]
mod user_path {
    use std::io::{self, ErrorKind};

    pub fn read() -> io::Result<String> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn write(_path: &str) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_its_place() {
        let home = Some(OsStr::new("/h"));
        let at = |os: &str, programs: &str, path: &str| {
            place(os, Path::new(programs), home, Some(OsStr::new(path)))
        };
        let links = |programs: &str, links: &str, searched| {
            Ok(Place::Links {
                programs: programs.into(),
                links: links.into(),
                searched,
            })
        };
        // a Finder start's short PATH says nothing of a terminal's
        assert_eq!(
            at("macos", "/A/T.app/Contents/MacOS", "/usr/bin:/bin"),
            links("/A/T.app/Contents/MacOS", "/usr/local/bin", true)
        );
        assert_eq!(
            at("linux", "/usr/bin", "/usr/bin"),
            Ok(Place::Package("/usr/bin".into()))
        );
        assert_eq!(
            at("plan9", "/p", "").unwrap_err(),
            "no way to install the command on plan9"
        );
        for home in [None, Some(OsStr::new(""))] {
            let e = place("linux", Path::new("/opt/t"), home, None).unwrap_err();
            assert_eq!(e, "HOME names no folder");
        }
        #[cfg(unix)]
        for (path, searched) in [("/bin:/h/.local/bin", true), ("/bin", false)] {
            assert_eq!(
                at("linux", "/opt/t", path),
                links("/opt/t", "/h/.local/bin", searched)
            );
        }
    }

    #[test]
    fn the_windows_path_gains_the_folder_once_and_loses_only_it() {
        let app = r"C:\Apps\Fantastic Team";
        assert_eq!(with_folder("", app).as_deref(), Some(app));
        let more = r"%USERPROFILE%\bin;C:\Tools;";
        let with = with_folder(more, app).unwrap();
        assert_eq!(
            with, r"%USERPROFILE%\bin;C:\Tools;C:\Apps\Fantastic Team",
            "what was there keeps its text"
        );
        for there in [
            with.as_str(),
            r"c:\apps\fantastic team\;C:\Tools",
            r#"C:\Tools;"C:\Apps\Fantastic Team""#,
        ] {
            assert_eq!(with_folder(there, app), None, "{there}");
        }
        assert_eq!(
            without_folder(&with, app).as_deref(),
            Some(r"%USERPROFILE%\bin;C:\Tools")
        );
        // a folder that only starts alike is another one
        let other = r"C:\Apps\Fantastic Team 2;C:\Tools";
        assert_eq!(without_folder(other, app), None);
        assert!(with_folder(other, app).is_some());
    }

    /// The registry stands in as a cell: no test touches the person's own Path.
    #[test]
    fn the_path_is_written_only_when_it_changes() {
        use std::cell::RefCell;
        let app = Path::new(r"C:\Apps\Team");
        let kept = RefCell::new(r"%USERPROFILE%\bin".to_string());
        let writes = RefCell::new(0);
        let edit = |change| {
            edit_path(
                change,
                app,
                || Ok(kept.borrow().clone()),
                |p| {
                    *writes.borrow_mut() += 1;
                    *kept.borrow_mut() = p.to_string();
                    Ok(())
                },
            )
            .unwrap()
        };
        assert!(edit(with_folder));
        assert_eq!(*kept.borrow(), r"%USERPROFILE%\bin;C:\Apps\Team");
        assert!(!edit(with_folder), "added once");
        assert!(edit(without_folder));
        assert_eq!(*kept.borrow(), r"%USERPROFILE%\bin");
        assert!(!edit(without_folder));
        assert_eq!(*writes.borrow(), 2);
        // a Path that cannot be read is not written
        let e = edit_path(
            with_folder,
            app,
            || Err(ErrorKind::InvalidData.into()),
            |_| panic!("written"),
        );
        assert_eq!(e.unwrap_err().kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn windows_has_the_apps_folder_and_never_a_moved_link() {
        let dir = tempfile::tempdir().unwrap();
        let p = place("windows", dir.path(), None, None).unwrap();
        assert_eq!(
            p,
            Place::UserPath {
                programs: dir.path().into()
            }
        );
        assert!(!p.moved());
        // no program there: the Path is not looked at
        assert!(matches!(p.install(), Answer::Missing(m) if m.starts_with(dir.path())));
        for (added, want) in [
            (true, "is in your Path now"),
            (false, "is out of your Path"),
        ] {
            let folder = dir.path().to_path_buf();
            let said = Answer::PathChanged { folder, added }.to_string();
            assert!(said.contains(want), "{said}");
        }
    }

    #[test]
    fn a_packages_programs_are_installed_and_stay() {
        let p = Place::Package("/usr/bin".into());
        assert_eq!(
            p.install(),
            Answer::Already {
                folder: "/usr/bin".into(),
                line: None
            }
        );
        assert_eq!(p.remove(), Answer::Packaged("/usr/bin".into()));
        assert!(!p.moved());
    }

    #[test]
    fn the_line_by_hand_is_one_a_shell_reads() {
        let program = Path::new("/Applications/It's Team.app/Contents/MacOS/fantastic_team");
        let at = Path::new("/usr/local/bin/fantastic_team");
        assert_eq!(
            sudo_link(Path::new("/opt/t/fantastic_team"), at, None, false),
            "sudo ln -s /opt/t/fantastic_team /usr/local/bin/fantastic_team"
        );
        assert_eq!(
            sudo_link(program, at, Some(Path::new("/usr/local/bin")), true),
            r"sudo mkdir -p /usr/local/bin && sudo rm /usr/local/bin/fantastic_team && sudo ln -s '/Applications/It'\''s Team.app/Contents/MacOS/fantastic_team' /usr/local/bin/fantastic_team"
        );
    }

    /// The links themselves, on temporary folders.
    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::{symlink, PermissionsExt};

        /// An app's folder with both programs, and a folder for the links that is not made yet.
        struct Machine {
            dir: tempfile::TempDir,
            place: Place,
        }

        fn programs(at: &Path) {
            fs::create_dir_all(at).unwrap();
            for name in NAMES {
                fs::write(at.join(name), name).unwrap();
            }
        }

        fn place_of(dir: &Path, app: &str) -> Place {
            Place::Links {
                programs: dir.join(app),
                links: dir.join("home/.local/bin"),
                searched: true,
            }
        }

        fn machine() -> Machine {
            let dir = tempfile::tempdir().unwrap();
            programs(&dir.path().join("app"));
            let place = place_of(dir.path(), "app");
            Machine { dir, place }
        }

        impl Machine {
            fn links(&self) -> PathBuf {
                self.dir.path().join("home/.local/bin")
            }
            fn at(&self, name: &str) -> PathBuf {
                self.links().join(name)
            }
            fn program(&self, name: &str) -> PathBuf {
                self.dir.path().join("app").join(name)
            }
        }

        #[test]
        fn install_links_both_programs_once_and_remove_takes_both() {
            let m = machine();
            let (folder, line) = (m.links(), None);
            assert!(!m.place.moved(), "nothing installed is not a moved app");
            assert_eq!(
                m.place.install(),
                Answer::Installed {
                    folder: folder.clone(),
                    line: line.clone()
                }
            );
            for name in NAMES {
                assert_eq!(fs::read_link(m.at(name)).unwrap(), m.program(name));
                assert_eq!(fs::read_to_string(m.at(name)).unwrap(), name);
            }
            assert_eq!(m.place.install(), Answer::Already { folder, line });
            assert!(!m.place.moved());
            assert_eq!(
                m.place.remove(),
                Answer::Removed {
                    gone: NAMES.map(|n| m.at(n)).to_vec(),
                    left: vec![],
                    lines: vec![]
                }
            );
            for name in NAMES {
                assert!(fs::symlink_metadata(m.at(name)).is_err(), "{name}");
                assert!(m.program(name).is_file(), "the program stays: {name}");
            }
            assert_eq!(
                m.place.remove().to_string(),
                "No command of this app is installed."
            );
        }

        #[test]
        fn one_missing_link_is_added_beside_the_other() {
            let m = machine();
            m.place.install();
            fs::remove_file(m.at(NAMES[1])).unwrap();
            assert!(matches!(m.place.install(), Answer::Installed { .. }));
            assert_eq!(fs::read_link(m.at(NAMES[1])).unwrap(), m.program(NAMES[1]));
        }

        #[test]
        fn a_folder_no_terminal_searches_comes_with_its_line() {
            let m = machine();
            let Place::Links {
                programs, links, ..
            } = m.place.clone()
            else {
                unreachable!()
            };
            let want = format!("export PATH=\"{}:$PATH\"", links.display());
            let p = Place::Links {
                programs,
                links,
                searched: false,
            };
            for _ in ["installed", "already installed"] {
                let said = p.install().to_string();
                assert!(said.ends_with(&want), "{said}");
            }
            let said = m.place.install().to_string();
            assert!(!said.contains("PATH"), "{said}");
        }

        /// Whatever else has either name stays as it is, and the free name is not written.
        #[test]
        fn anything_else_at_a_name_is_named_and_left_alone() {
            let kinds = ["file", "folder", "link", "dead link to another name"];
            for (kind, name) in kinds.iter().flat_map(|k| NAMES.map(|n| (*k, n))) {
                let m = machine();
                fs::create_dir_all(m.links()).unwrap();
                let at = m.at(name);
                let other = m.dir.path().join("other");
                let want = match kind {
                    "file" => {
                        fs::write(&at, "mine").unwrap();
                        "another file".to_string()
                    }
                    "folder" => {
                        fs::create_dir(&at).unwrap();
                        "a folder".to_string()
                    }
                    _ => {
                        if kind == "link" {
                            fs::write(&other, "other").unwrap();
                        }
                        symlink(&other, &at).unwrap();
                        format!("a link to {}", other.display())
                    }
                };
                let what = vec![format!("{}: {want}", at.display())];
                assert_eq!(m.place.install(), Answer::Taken(what.clone()), "{kind}");
                assert_eq!(
                    m.place.remove(),
                    Answer::Removed {
                        gone: vec![],
                        left: what,
                        lines: vec![]
                    },
                    "{kind}"
                );
                assert!(!m.place.moved(), "{kind}");
                match kind {
                    "file" => assert_eq!(fs::read_to_string(&at).unwrap(), "mine"),
                    "folder" => assert!(at.is_dir()),
                    _ => assert_eq!(fs::read_link(&at).unwrap(), other),
                }
                let free = NAMES.into_iter().find(|n| *n != name).unwrap();
                assert!(fs::symlink_metadata(m.at(free)).is_err(), "{kind}: {free}");
            }
        }

        #[test]
        fn another_copy_of_the_app_keeps_its_links() {
            let m = machine();
            m.place.install();
            programs(&m.dir.path().join("copy"));
            let copy = place_of(m.dir.path(), "copy");
            assert!(matches!(copy.install(), Answer::Taken(w) if w.len() == NAMES.len()));
            assert!(matches!(copy.remove(), Answer::Removed { gone, .. } if gone.is_empty()));
            assert!(!copy.moved(), "the other copy is still there");
            assert_eq!(fs::read_link(m.at(NAMES[0])).unwrap(), m.program(NAMES[0]));
        }

        #[test]
        fn a_moved_app_says_so_and_installs_again() {
            let m = machine();
            m.place.install();
            let to = m.dir.path().join("moved");
            fs::rename(m.dir.path().join("app"), &to).unwrap();
            let moved = place_of(m.dir.path(), "moved");
            assert!(moved.moved());
            // the dead links do not lead to this app: a removal leaves them, and says so
            let said = moved.remove().to_string();
            assert!(said.contains("which is gone"), "{said}");
            assert!(moved.moved());
            assert!(matches!(moved.install(), Answer::Installed { .. }));
            assert!(!moved.moved());
            for name in NAMES {
                assert_eq!(fs::read_link(m.at(name)).unwrap(), to.join(name));
            }
        }

        #[test]
        fn an_app_in_the_links_folder_is_installed_and_never_deleted() {
            let dir = tempfile::tempdir().unwrap();
            programs(&dir.path().join("home/.local/bin"));
            let p = place_of(dir.path(), "home/.local/bin");
            assert!(matches!(p.install(), Answer::Already { .. }));
            assert!(matches!(
                p.remove(),
                Answer::Removed { gone, left, .. } if gone.is_empty() && left.len() == NAMES.len()
            ));
            for name in NAMES {
                assert!(dir.path().join("home/.local/bin").join(name).is_file());
            }
        }

        #[test]
        fn a_program_that_is_not_there_gets_no_link() {
            let m = machine();
            fs::remove_file(m.program(NAMES[1])).unwrap();
            assert_eq!(m.place.install(), Answer::Missing(m.program(NAMES[1])));
            assert!(!m.links().exists(), "nothing is written");
        }

        #[test]
        fn no_right_to_write_gives_the_line_and_changes_nothing() {
            let m = machine();
            let mode = |n| fs::set_permissions(m.links(), fs::Permissions::from_mode(n)).unwrap();
            m.place.install();
            mode(0o555);
            // root writes anywhere: there is no such refusal to see
            if fs::write(m.at("probe"), "").is_ok() {
                mode(0o755);
                eprintln!("skipped: this user may write in a read-only folder");
                return;
            }
            let removal = m.place.remove();
            mode(0o755);
            let by_hand = NAMES.map(|n| format!("sudo rm {}", word(&m.at(n))));
            assert!(
                matches!(&removal, Answer::Removed { gone, lines, .. }
                    if gone.is_empty() && *lines == by_hand),
                "{removal:?}"
            );
            assert!(matches!(m.place.remove(), Answer::Removed { gone, .. } if gone.len() == 2));
            mode(0o555);
            let install = m.place.install();
            mode(0o755);
            assert_eq!(
                install,
                Answer::NoRights {
                    folder: m.links(),
                    lines: NAMES
                        .map(|n| sudo_link(&m.program(n), &m.at(n), None, false))
                        .to_vec()
                }
            );
            assert!(fs::symlink_metadata(m.at(NAMES[0])).is_err());
        }
    }
}
