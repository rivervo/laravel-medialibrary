//! The PHP package's support classes: the default file name sanitizer, `File`, the
//! `DefaultPathGenerator` and the `DefaultFileNamer`.

use crate::config::MediaLibraryConfig;
use crate::errors::FileCannotBeAdded;

/// `FileAdder::defaultSanitizer`: removes control characters, turns whitespace into `-`, and
/// replaces `#`, `/` and `\` with `-`, then refuses disallowed extensions.
pub(crate) fn sanitize_file_name(file_name: &str, config: &MediaLibraryConfig) -> Result<String, FileCannotBeAdded> {
    let sanitized: String = file_name
        .chars()
        .filter(|character| !character.is_control() && !is_format_or_unassigned(*character))
        .map(|character| match character {
            '#' | '/' | '\\' => '-',
            character if character.is_whitespace() || is_separator(character) => '-',
            character => character,
        })
        .collect();

    let disallowed = normalize_extensions(&config.disallowed_extensions);
    let extensions: Vec<String> = sanitized.to_lowercase().split('.').skip(1).map(str::to_owned).collect();
    if let Some(offending) = extensions.iter().find(|extension| disallowed.contains(extension)) {
        return Err(FileCannotBeAdded::FileNameNotAllowed {
            original: file_name.to_owned(),
            sanitized,
            extension: Some(offending.clone()),
        });
    }

    if let Some(allowed) = &config.allowed_extensions
        && !allowed.is_empty()
    {
        let allowed = normalize_extensions(allowed);
        let last = extension(&sanitized).to_lowercase();
        if !allowed.contains(&last) {
            return Err(FileCannotBeAdded::FileNameNotAllowed {
                original: file_name.to_owned(),
                sanitized,
                extension: Some(last).filter(|extension| !extension.is_empty()),
            });
        }
    }

    Ok(sanitized)
}

/// `normalizeExtensions`: configured extensions in lowercase, without a leading dot, so `PHP`
/// and `.php` match as `php` does.
fn normalize_extensions(extensions: &[String]) -> Vec<String> {
    extensions
        .iter()
        .map(|extension| extension.trim_start_matches('.').to_lowercase())
        .collect()
}

/// `\p{Cf}`, the invisible formatting characters PHP's `\p{C}` also removes.
fn is_format_or_unassigned(character: char) -> bool {
    matches!(character, '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}

/// `\p{Z}`: separators that aren't whitespace in Rust's sense.
fn is_separator(character: char) -> bool {
    matches!(character, '\u{00A0}' | '\u{2007}' | '\u{202F}')
}

/// `pathinfo($fileName, PATHINFO_EXTENSION)`.
pub(crate) fn extension(file_name: &str) -> &str {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    match base.rfind('.') {
        Some(index) => &base[index + 1..],
        None => "",
    }
}

/// `pathinfo($fileName, PATHINFO_FILENAME)`.
pub(crate) fn file_stem(file_name: &str) -> &str {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    match base.rfind('.') {
        Some(index) => &base[..index],
        None => base,
    }
}

/// `File::getHumanReadableSize`: `10 MB`, `1.5 KB`, `0 B`.
#[must_use]
pub fn human_readable_size(bytes: u64) -> String {
    const UNITS: [&str; 9] = ["B", "KB", "MB", "GB", "TB", "PB", "EB", "ZB", "YB"];
    if bytes == 0 {
        return "0 B".to_owned();
    }

    let bytes = bytes as f64;
    let index = (bytes.log(1024.0).floor() as usize).min(UNITS.len() - 1);
    let value = (bytes / 1024_f64.powi(index as i32) * 100.0).round() / 100.0;
    // PHP prints round()'s float without trailing zeros: 10, 1.5, 2.25.
    let text = format!("{value}");
    format!("{text} {}", UNITS[index])
}

/// `File::getMimeType`: from the file's contents, as PHP's `finfo`, falling back to the
/// extension, then `text/plain` for text and `application/octet-stream`.
///
/// The extension is only trusted for types that can't be told from their contents. A name ending
/// in `.jpg`, `.mp4` or `.pdf` whose contents aren't a JPEG, a video or a PDF doesn't make the
/// file one, as with `finfo`, so it's neither accepted as one nor handed to the image, video or
/// PDF tools.
pub(crate) fn mime_type(contents: &[u8], file_name: &str) -> String {
    if let Some(kind) = infer::get(contents) {
        return kind.mime_type().to_owned();
    }
    if let Some(guess) = mime_guess::from_path(file_name).first() {
        let guess = guess.essence_str();
        let recognizable = infer::is_mime_supported(guess)
            || (guess.starts_with("image/") && guess != "image/svg+xml")
            || guess.starts_with("video/")
            || guess.starts_with("audio/")
            || guess == "application/pdf";
        if !recognizable {
            return guess.to_owned();
        }
    }
    if std::str::from_utf8(contents).is_ok() {
        return "text/plain".to_owned();
    }
    "application/octet-stream".to_owned()
}

/// `DefaultPathGenerator::getBasePath`: the media's key, under the configured prefix.
pub(crate) fn base_path(id: i64, config: &MediaLibraryConfig) -> String {
    if config.prefix.is_empty() {
        id.to_string()
    } else {
        format!("{}/{id}", config.prefix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_sanitized_like_php() {
        let config = MediaLibraryConfig::default();
        assert_eq!(sanitize_file_name("my file#1.jpg", &config).unwrap(), "my-file-1.jpg");
        assert_eq!(sanitize_file_name("a/b\\c.png", &config).unwrap(), "a-b-c.png");
        assert_eq!(
            sanitize_file_name("shell.php.jpg", &config).unwrap_err().to_string(),
            "The file name `shell.php.jpg` was sanitized to `shell.php.jpg`. The extension `php` is not allowed because it poses a security risk."
        );
    }

    #[test]
    fn configured_extensions_are_normalized_like_php() {
        let config = MediaLibraryConfig {
            disallowed_extensions: vec!["PHP".to_owned(), ".Exe".to_owned()],
            allowed_extensions: Some(vec![".JPG".to_owned()]),
            ..MediaLibraryConfig::default()
        };
        assert!(sanitize_file_name("shell.php.jpg", &config).is_err());
        assert!(sanitize_file_name("setup.exe.jpg", &config).is_err());
        assert_eq!(sanitize_file_name("photo.jpg", &config).unwrap(), "photo.jpg");
        assert!(sanitize_file_name("photo.png", &config).is_err());
    }

    #[test]
    fn unrecognized_contents_do_not_take_their_type_from_the_extension() {
        assert_eq!(
            mime_type(b"#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1/a.ts\n", "clip.mp4"),
            "text/plain"
        );
        // PostScript is told by its contents, as `finfo` does, so Ghostscript never sees it as a PDF.
        assert_eq!(
            mime_type(b"%!PS-Adobe-3.0\nshowpage\n", "doc.pdf"),
            "application/postscript"
        );
        assert_eq!(mime_type(b"<html><script></script></html>", "photo.jpg"), "text/html");
        assert_eq!(
            mime_type(&[0xde, 0xad, 0xbe, 0xef], "song.mp3"),
            "application/octet-stream"
        );
        // Types the contents can't tell still come from the extension.
        assert_eq!(mime_type(b"a,b\n1,2\n", "data.csv"), "text/csv");
        assert_eq!(
            mime_type(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", "logo.svg"),
            "image/svg+xml"
        );
        assert_eq!(mime_type(b"hello", "test.txt"), "text/plain");
        assert_eq!(
            mime_type(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a], "photo.jpg"),
            "image/png"
        );
    }

    #[test]
    fn sizes_are_human_readable_like_php() {
        assert_eq!(human_readable_size(0), "0 B");
        assert_eq!(human_readable_size(1024 * 1024 * 10), "10 MB");
        assert_eq!(human_readable_size(1536), "1.5 KB");
        assert_eq!(human_readable_size(500), "500 B");
    }

    #[test]
    fn path_parts() {
        assert_eq!(extension("photo.final.JPG"), "JPG");
        assert_eq!(file_stem("photo.final.JPG"), "photo.final");
        assert_eq!(extension("README"), "");
    }
}
