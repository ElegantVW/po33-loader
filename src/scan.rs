use std::path::{Path, PathBuf};

const AUDIO_EXTENSIONS: &[&str] = &["wav", "wave", "flac", "aiff", "aif", "ogg", "mp3"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundFile {
    pub path: PathBuf,
    pub label: String,
}

/// Audio files in `root` and in the folders directly inside it, sorted by label.
pub fn list_sounds(root: &Path) -> std::io::Result<Vec<SoundFile>> {
    let mut found = Vec::new();
    collect(root, root, &mut found)?;
    let entries = std::fs::read_dir(root)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, &mut found)?;
        }
    }
    found.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    Ok(found)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<SoundFile>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() || !is_audio(&path) {
            continue;
        }
        let label = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(SoundFile { path, label });
    }
    Ok(())
}

/// How a file is sent to the PO-33.
///
/// The unit holds 40 seconds. A longer recording is a whole-machine transfer,
/// and so is a file whose name says it is a backup. Exactly 40 seconds is one pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferKind {
    WholeMachine,
    OnePad,
}

pub fn transfer_kind(duration_secs: f64, file_name: &str) -> TransferKind {
    let backup = file_name.to_ascii_lowercase().contains("backup");
    if duration_secs > 40.0 || backup {
        TransferKind::WholeMachine
    } else {
        TransferKind::OnePad
    }
}

fn is_audio(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| AUDIO_EXTENSIONS.iter().any(|want| ext.eq_ignore_ascii_case(want)))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_audio_one_level_deep_and_skips_the_rest() {
        let root = std::env::temp_dir().join(format!("po33-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("pack").join("nested")).unwrap();
        std::fs::write(root.join("top.wav"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"no").unwrap();
        std::fs::write(root.join(".hidden.wav"), b"no").unwrap();
        std::fs::write(root.join("pack").join("inner.FLAC"), b"x").unwrap();
        std::fs::write(root.join("pack").join("nested").join("too-deep.wav"), b"x").unwrap();

        let listed = list_sounds(&root).unwrap();
        let labels: Vec<_> = listed.into_iter().map(|f| f.label).collect();
        assert_eq!(labels, vec!["pack/inner.FLAC".to_string(), "top.wav".to_string()]);

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_long_recording_is_the_whole_machine() {
        assert_eq!(
            transfer_kind(139.0, "in_the_style_of_burial_kit.wav"),
            TransferKind::WholeMachine
        );
    }

    #[test]
    fn two_seconds_is_one_pad() {
        assert_eq!(transfer_kind(2.0, "kick.wav"), TransferKind::OnePad);
    }

    #[test]
    fn a_short_file_named_backup_is_the_whole_machine() {
        assert_eq!(
            transfer_kind(2.0, "old piano backup.wav"),
            TransferKind::WholeMachine
        );
    }

    #[test]
    fn exactly_forty_seconds_is_one_pad() {
        assert_eq!(transfer_kind(40.0, "full.wav"), TransferKind::OnePad);
    }
}
