//! Explicit file operations for the offline editor. Opening the panel creates no files.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env,
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawFd},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use xonar_discovery::profiles::Profile;

const PROFILE_BYTES: u64 = 16 * 1024;
const LIBRARY_BYTES: u64 = 1024 * 1024;
const CAPACITY: usize = 128;
static SERIAL: AtomicU64 = AtomicU64::new(0);

fn read_json<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<T> {
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "Choose a regular JSON file"
    );
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "Choose a regular JSON file");
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "File exceeds the size limit");
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_json(path: &Path, data: &impl Serialize, replace: bool) -> Result<()> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let directory_fd = File::open(directory)?;
    let (temp, mut handle) = loop {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let temp = directory.join(format!(".xonar-{}-{n}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let result = (|| {
        serde_json::to_writer_pretty(&mut handle, data)?;
        handle.write_all(b"\n")?;
        handle.sync_all()?;
        if replace {
            fs::rename(&temp, path)?;
        } else {
            let from = CString::new(temp.as_os_str().as_bytes())?;
            let to = CString::new(path.as_os_str().as_bytes())?;
            // Publish the complete document without replacing a concurrently created file.
            if unsafe {
                libc::renameat2(
                    libc::AT_FDCWD,
                    from.as_ptr(),
                    libc::AT_FDCWD,
                    to.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            } != 0
            {
                return Err(std::io::Error::last_os_error())
                    .context("Cannot export to this file name");
            }
        }
        directory_fd.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    List,
    Import {
        path: PathBuf,
    },
    Export {
        #[serde(default)]
        replace: bool,
        path: PathBuf,
        profile: Profile,
    },
    Save {
        profile: Profile,
        previous: Option<Profile>,
    },
    Delete {
        profile: Profile,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    schema_version: u32,
    profiles: Vec<Profile>,
}

#[derive(Default)]
pub struct Files {
    pub profiles: Vec<Profile>,
    pub opened: Option<Profile>,
    pub opened_saved: bool,
}

fn directory() -> Result<PathBuf> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .context("Cannot locate the user's profile library")?;
    Ok(data.join("xonar-studio"))
}

fn load(path: &Path) -> Result<Vec<Profile>> {
    if !path.try_exists()? {
        return Ok(Vec::new());
    }
    let mut lib: Library = read_json(path, LIBRARY_BYTES)?;
    ensure!(
        lib.schema_version == 1 && lib.profiles.len() <= CAPACITY,
        "Unsupported profile library"
    );
    for p in &lib.profiles {
        p.validate()?;
    }
    lib.profiles.sort_by(|a, b| a.name.cmp(&b.name));
    ensure!(
        !lib.profiles.windows(2).any(|p| p[0].name == p[1].name),
        "Duplicate names in profile library"
    );
    Ok(lib.profiles)
}

impl Files {
    pub fn handle(&mut self, action: Action) -> Result<&'static str> {
        match action {
            Action::Import { path } => {
                let profile: Profile = read_json(&path, PROFILE_BYTES)?;
                profile.validate()?;
                self.opened = Some(profile);
                self.opened_saved = false;
                Ok("Imported for review.")
            }
            Action::Export {
                path,
                profile,
                replace,
            } => {
                profile.validate()?;
                if replace {
                    let old: Profile = read_json(&path, PROFILE_BYTES)
                        .context("Only a headphone profile can be replaced")?;
                    old.validate()
                        .context("Only a valid headphone profile can be replaced")?;
                }
                write_json(&path, &profile, replace)?;
                Ok("Profile exported.")
            }
            Action::List => {
                self.profiles = load(&directory()?.join("headphone-profiles.json"))?;
                Ok("Profile library opened.")
            }
            action => self.edit(action),
        }
    }

    fn edit(&mut self, action: Action) -> Result<&'static str> {
        let dir = directory()?;
        fs::create_dir_all(&dir)?;
        let lock = File::open(&dir)?;
        // All editors lock this same directory inode across atomic file replacements.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(std::io::Error::last_os_error()).context("Profile library is busy");
        }
        let path = dir.join("headphone-profiles.json");
        self.profiles = load(&path)?;
        let mut next = self.profiles.clone();
        let (opened, saved, message) = match action {
            Action::Save { profile, previous } => {
                profile.validate()?;
                let existing = next.iter_mut().find(|p| p.name == profile.name);
                if let Some(current) = existing {
                    ensure!(
                        current == &profile || Some(&*current) == previous.as_ref(),
                        "This name is already in use or changed. Select the saved profile or use a new name."
                    );
                    *current = profile.clone();
                } else {
                    ensure!(
                        previous.as_ref().is_none_or(|old| old.name != profile.name),
                        "Saved profile was removed. Reopen the library."
                    );
                    ensure!(
                        next.len() < CAPACITY,
                        "The library holds up to 128 profiles"
                    );
                    next.push(profile.clone());
                }
                next.sort_by(|a, b| a.name.cmp(&b.name));
                (profile, true, "Profile saved.")
            }
            Action::Delete { profile } => {
                let index = next
                    .iter()
                    .position(|p| p == &profile)
                    .context("Saved profile changed or was removed")?;
                next.remove(index);
                (profile, false, "Profile removed from library.")
            }
            _ => bail!("Unsupported library edit"),
        };
        let library = Library {
            schema_version: 1,
            profiles: next,
        };
        write_json(&path, &library, true)?;
        self.profiles = library.profiles;
        self.opened = Some(opened);
        self.opened_saved = saved;
        Ok(message)
    }
}
