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

    let extensions: Vec<String> = sanitized.to_lowercase().split('.').skip(1).map(str::to_owned).collect();
    if let Some(offending) = extensions
        .iter()
        .find(|extension| config.disallowed_extensions.contains(extension))
    {
        return Err(FileCannotBeAdded::FileNameNotAllowed {
            original: file_name.to_owned(),
            sanitized,
            extension: Some(offending.clone()),
        });
    }

    if let Some(allowed) = &config.allowed_extensions
        && !allowed.is_empty()
    {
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
pub(crate) fn mime_type(contents: &[u8], file_name: &str) -> String {
    if let Some(kind) = infer::get(contents) {
        return kind.mime_type().to_owned();
    }
    if let Some(guess) = mime_guess::from_path(file_name).first() {
        return guess.essence_str().to_owned();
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
