//! Complete-file, no-clobber publication for a quality-gated GLB.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
struct OwnedTemp(PathBuf);
impl Drop for OwnedTemp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub(crate) fn write_new(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut collisions = 0;
    let (mut file, temp) = loop {
        let path = parent.join(format!(
            ".mesh-quality-export-{}-{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (file, OwnedTemp(path)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                collisions += 1;
                if collisions == 128 {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    };
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    // Close the handle before cleanup on failure, including on platforms that
    // do not allow unlinking an open file.
    drop(file);
    written?;
    // hard_link atomically refuses every existing destination, including symlinks.
    fs::hard_link(&temp.0, destination)?;
    // Publication succeeded. Cleanup failure must not misreport it as unpublished.
    drop(temp);
    Ok(())
}
