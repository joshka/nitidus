//! Which running nitidus owns a journal entry.
//!
//! Each run holds a lock on a file of its own. The system drops the lock however the run ends, so
//! an entry whose owner's file can be locked was left behind, and one whose can't is still being
//! looked after in another window.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

/// This run.
pub struct OwnSession {
    /// The name entries carry.
    name: String,

    /// The directory of lock files, `None` for a store nothing else can open.
    dir: Option<PathBuf>,

    /// The locked file, held for as long as the run lasts.
    _lock: Option<File>,
}

impl OwnSession {
    /// Starts a session, locking its file under `dir`.
    pub fn start(dir: &Path) -> Result<Self> {
        let dir = dir.join("sessions");
        fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
        let name = unique_name();
        let path = dir.join(&name);
        let lock = File::create(&path).with_context(|| format!("create {}", path.display()))?;
        lock.lock()
            .with_context(|| format!("lock {}", path.display()))?;
        Ok(Self {
            name,
            dir: Some(dir),
            _lock: Some(lock),
        })
    }

    /// A session no other run can see.
    pub fn unshared() -> Self {
        Self {
            name: unique_name(),
            dir: None,
            _lock: None,
        }
    }

    /// The name entries carry.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the session `name` has ended, tidying its file away when it has.
    pub fn has_ended(&self, name: &str) -> bool {
        let Some(dir) = self.dir.as_ref().filter(|_| name != self.name) else {
            return false;
        };
        let path = dir.join(name);
        let ended = File::open(&path).map_or(true, |file| file.try_lock().is_ok());
        if ended {
            let _already_gone = fs::remove_file(path);
        }
        ended
    }
}

impl Drop for OwnSession {
    fn drop(&mut self) {
        if let Some(dir) = &self.dir {
            let _already_gone = fs::remove_file(dir.join(&self.name));
        }
    }
}

/// A name no other run has: the process and the moment it started.
fn unique_name() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = now.map_or(0, |elapsed| elapsed.as_nanos());
    format!("{}-{nanos}", process::id())
}
