//! Files on this computer.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

/// Writes a file as a whole: either what was there before stays, or the new one is complete.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let new = folder.join(format!(
        ".{}.{}.new",
        name.to_string_lossy(),
        std::process::id()
    ));
    let result = File::create(&new)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&new, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_there_as_a_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("vibe-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Photo of Éva.jpg");
        write_whole(&path, b"first").unwrap();
        write_whole(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        // In the place of a folder nothing can be written, and nothing is left behind.
        assert!(write_whole(&folder, b"third").is_err());
        assert!(write_whole(&folder.join("missing").join("a.jpg"), b"third").is_err());
        let names = std::fs::read_dir(&folder).unwrap();
        assert_eq!(names.count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
