//! Bounded read-only ingestion of an existing saved GLB.
use crate::Result;
use std::{fs::File, io::Read, path::Path};

const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn load(path: &Path) -> Result<Vec<u8>> {
    // Reject static special files before opening and recheck the opened handle.
    // Concurrent malicious replacement of paths is outside this contract.
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("saved GLB requires a regular file of at most 64 MiB".into());
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("saved GLB requires a regular file of at most 64 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err("saved GLB grew beyond 64 MiB input bound".into());
    }
    Ok(bytes)
}
