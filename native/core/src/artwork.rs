//! Cover art storage shared by every track that embeds the same picture.
//!
//! A cover is stored once as `cover-<sha1 of the embedded bytes>.png`, scaled to 512 pixels wide,
//! which is what the Electron scanner wrote with `nativeImage`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha1::{Digest, Sha1};

const COVER_WIDTH: u32 = 512;

pub fn cover_key(bytes: &[u8]) -> String {
    let digest = Sha1::digest(bytes);
    let mut key = String::with_capacity(46);
    key.push_str("cover-");
    for byte in digest.iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

/// Writes the cover if it is not stored yet and returns its path.
pub fn store_cover(directory: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let path = directory.join(format!("{}.png", cover_key(bytes)));
    if path.is_file() {
        return Ok(path);
    }
    let encoded = normalize(bytes).unwrap_or_else(|| bytes.to_vec());
    fs::create_dir_all(directory)?;
    write_atomically(&path, &encoded)?;
    Ok(path)
}

/// Writes a cover under its own key (a track id), replacing any earlier one, and returns its
/// path. Like `store_cover`, it is stored as a 512-pixel-wide PNG when the image can be decoded.
pub fn write_artwork(directory: &Path, key: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    if key.is_empty() || key.contains(['/', '\\']) || key == "." || key == ".." {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Artwork keys cannot contain path separators.",
        ));
    }
    let path = directory.join(format!("{key}.png"));
    let encoded = normalize(bytes).unwrap_or_else(|| bytes.to_vec());
    fs::create_dir_all(directory)?;
    write_atomically(&path, &encoded)?;
    Ok(path)
}

/// PNG, 512 pixels wide with the aspect ratio kept. `None` when the bytes are not an image we can
/// decode; those are stored unchanged, as before.
fn normalize(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    let target_height = ((height as f64 * COVER_WIDTH as f64 / width as f64).round() as u32).max(1);
    let resized = image.resize_exact(
        COVER_WIDTH,
        target_height,
        image::imageops::FilterType::Lanczos3,
    );
    let mut output = Vec::new();
    resized
        .write_to(
            &mut std::io::Cursor::new(&mut output),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some(output)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes to a temporary file and renames it, so readers and parallel writers of the same cover
/// never see a half-written file.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // A short name, not derived from the file's own: cache names can be near the length limit.
    let temp = path.with_file_name(format!(
        ".playhead-{}-{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_each_cover_once_as_a_512_pixel_png() {
        let directory =
            std::env::temp_dir().join(format!("playhead-artwork-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        let mut source = Vec::new();
        image::RgbImage::from_pixel(1000, 500, image::Rgb([200, 10, 10]))
            .write_to(
                &mut std::io::Cursor::new(&mut source),
                image::ImageFormat::Png,
            )
            .unwrap();

        let first = store_cover(&directory, &source).unwrap();
        let second = store_cover(&directory, &source).unwrap();
        assert_eq!(first, second);
        assert!(first
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("cover-"));
        let stored = image::open(&first).unwrap();
        assert_eq!((stored.width(), stored.height()), (512, 256));

        let unknown = store_cover(&directory, b"not an image").unwrap();
        assert_eq!(fs::read(unknown).unwrap(), b"not an image");
        fs::remove_dir_all(&directory).unwrap();
    }
}
