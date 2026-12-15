//! Explicit, bounded local file ingestion. PNG validation belongs to mesh-model.
use crate::Result;
use std::{collections::BTreeMap, fs::File, io::Read, path::PathBuf};

const MAX_INPUTS: usize = 16;
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

pub(crate) fn load(paths: &BTreeMap<String, PathBuf>) -> Result<BTreeMap<String, Vec<u8>>> {
    if paths.len() > MAX_INPUTS {
        return Err("texture_files exceeds 16 inputs".into());
    }
    let mut textures = BTreeMap::new();
    let mut total = 0usize;
    for (uri, path) in paths {
        // Reject static special files before opening, then recheck the opened handle.
        // This is not a defense against malicious concurrent path replacement.
        if !std::fs::metadata(path)?.is_file() {
            return Err("texture_files requires regular files".into());
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            return Err("texture_files requires regular files of at most 8 MiB".into());
        }
        let remaining = MAX_TOTAL_BYTES - total;
        if metadata.len() > remaining as u64 {
            return Err("texture_files exceeds 32 MiB total".into());
        }
        let limit = MAX_FILE_BYTES.min(remaining as u64);
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err("texture_files input grew beyond byte limits".into());
        }
        total += bytes.len();
        textures.insert(uri.clone(), bytes);
    }
    Ok(textures)
}
