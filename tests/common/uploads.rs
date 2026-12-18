//! Upload staging helper shared by the Vault and multimodal tests.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// Framework temp files of in-flight uploads (`laravel-upload-*`) currently in the temporary directory.
pub fn staged_uploads() -> BTreeSet<PathBuf> {
    std::fs::read_dir(std::env::temp_dir())
        .expect("read temporary directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("laravel-upload-"))
        })
        .collect()
}
