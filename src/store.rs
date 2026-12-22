//! Private on-disk task profiles and the lock serializing task operations.
use crate::Result;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

pub struct Store {
    pub root: PathBuf,
}

pub struct OperationLock(fs::File);

impl Drop for OperationLock {
    fn drop(&mut self) {
        // A concurrent fork can briefly inherit the open file description.
        // Explicitly unlock it rather than waiting for every inherited fd to close.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

impl Store {
    pub fn lock(&self) -> Result<OperationLock> {
        fs::create_dir_all(&self.root)?;
        fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))?;
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(self.root.join(".lock"))?;
        fs2::FileExt::try_lock_exclusive(&f)
            .map_err(|_| "Another task workspace operation is in progress; retry shortly")?;
        Ok(OperationLock(f))
    }
    pub fn environment() -> Self {
        let root = std::env::var_os("TW_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let config = std::env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
                    });
                config.join("task-workspaces")
            });
        Self { root }
    }

    pub fn path(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty()
            || id.len() > 64
            || !id.as_bytes()[0].is_ascii_alphanumeric()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(
                "ID must contain letters, digits, underscores or hyphens (1–64 characters).".into(),
            );
        }
        Ok(self.root.join(format!("{id}.json")))
    }

    pub fn read(&self, id: &str) -> Result<Value> {
        let path = self.path(id)?;
        let text =
            fs::read_to_string(path).map_err(|e| format!("Cannot read workspace {id}: {e}"))?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn write(&self, id: &str, value: &Value) -> Result<()> {
        let path = self.path(id)?;
        fs::create_dir_all(&self.root)?;
        fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))?;
        let tmp = self.root.join(format!(".{}-snapshot", std::process::id()));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| -> Result<()> {
            writeln!(f, "{}", serde_json::to_string_pretty(value)?)?;
            f.sync_all()?;
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if tmp.exists() {
            fs::remove_file(tmp)?;
        }
        result
    }

    pub fn list(&self) -> Result<Vec<Value>> {
        if !self.root.exists() {
            return Ok(vec![]);
        }
        let mut ids: Vec<String> = fs::read_dir(&self.root)?
            .filter_map(|p| p.ok())
            .map(|p| p.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        ids.sort();
        ids.iter().map(|id| self.read(id)).collect()
    }
}
