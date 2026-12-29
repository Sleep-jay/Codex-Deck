//! Same-directory replacement for snapshots, credentials and indexes.
//! Serialize writers within Deck. Detect changes made by other applications
//! before committing, without keeping a second copy of the old file.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

static WRITER: Mutex<()> = Mutex::new(());
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct Pending(PathBuf);
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn atomic_write(path: &Path, body: &[u8], prior: Option<&[u8]>) -> io::Result<()> {
    let _guard = WRITER
        .lock()
        .map_err(|_| io::Error::other("storage lock unavailable"))?;
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let serial = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let pending = parent.join(format!(
        ".deck-{}-{}-{serial}.tmp",
        std::process::id(),
        crate::clock::now_epoch_ms_u64()
    ));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&pending)?;
    let staged = Pending(pending);
    {
        let mut output = file;
        output.write_all(body)?;
        output.sync_all()?;
    }
    if read_optional(path)?.as_deref() != prior {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    match prior {
        Some(_) => replace_existing(&staged.0, path),
        None => fs::hard_link(&staged.0, path),
    }
}

pub(crate) fn save_snapshot(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let previous = read_optional(path).map_err(|e| e.to_string())?;
    if previous.as_deref() == Some(bytes) {
        return Ok(());
    }
    atomic_write(path, bytes, previous.as_deref()).map_err(|e| e.to_string())
}
pub(crate) fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn replace_existing(source: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    // Keep the original file's security descriptor. No backup auth file.
    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(
            target: *const u16,
            source: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (source, target) = (wide(source), wide(target));
    // SAFETY: both nul-terminated UTF-16 paths live through the synchronous call.
    let ok = unsafe {
        ReplaceFileW(
            target.as_ptr(),
            source.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_existing(source: &Path, target: &Path) -> io::Result<()> {
    fs::rename(source, target)
}
