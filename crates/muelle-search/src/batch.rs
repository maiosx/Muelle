//! Image discovery and safe single-file renaming for the batch workflow.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const IMAGE_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "gif", "jpeg", "jpg", "png", "tif", "tiff", "webp",
];

pub(crate) fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|supported| extension.eq_ignore_ascii_case(supported))
        })
}

pub fn images_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut images = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_file() && is_image_path(&path) {
            images.push(path);
        }
    }
    images.sort_by(|left, right| {
        left.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &right
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    Ok(images)
}

pub fn rename_image(path: &Path, new_stem: &str) -> io::Result<PathBuf> {
    let stem = new_stem.trim();
    if stem.is_empty()
        || stem == "."
        || stem == ".."
        || stem
            .chars()
            .any(|character| character.is_control() || r#"<>:"/\|?*"#.contains(character))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Use a non-empty filename without Windows-reserved characters.",
        ));
    }

    let current_stem = path.file_stem().unwrap_or_default().to_string_lossy();
    if current_stem.eq_ignore_ascii_case(stem) {
        return Ok(path.to_path_buf());
    }

    let file_name = match path.extension() {
        Some(extension) => format!("{stem}.{}", extension.to_string_lossy()),
        None => stem.to_owned(),
    };
    let destination = path.with_file_name(file_name);
    if destination.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "A file with that name already exists.",
        ));
    }
    fs::rename(path, &destination)?;
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_discovery_is_case_insensitive_and_excludes_other_files() -> io::Result<()> {
        let folder = std::env::temp_dir().join(format!("muelle-batch-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("B.PNG"), b"image")?;
        fs::write(folder.join("a.jpg"), b"image")?;
        fs::write(folder.join("notes.txt"), b"text")?;

        let images = images_in(&folder)?;
        let names = images
            .iter()
            .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
            .collect::<Vec<_>>();
        assert_eq!(names, ["a.jpg", "B.PNG"]);
        fs::remove_dir_all(folder)
    }

    #[test]
    fn rename_preserves_extension_and_rejects_collisions() -> io::Result<()> {
        let folder =
            std::env::temp_dir().join(format!("muelle-batch-rename-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        let image = folder.join("random.png");
        fs::write(&image, b"image")?;
        fs::write(folder.join("already-used.png"), b"image")?;

        let renamed = rename_image(&image, "Sailor Moon")?;
        assert_eq!(
            renamed.file_name().and_then(|name| name.to_str()),
            Some("Sailor Moon.png")
        );
        assert_eq!(
            rename_image(&renamed, "already-used").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            rename_image(&renamed, "../outside").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        fs::remove_dir_all(folder)
    }
}
