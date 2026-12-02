//! The package's errors: `Spatie\MediaLibrary\MediaCollections\Exceptions`, with PHP's messages.

/// A file couldn't be added to a model: the PHP package's `FileCannotBeAdded` exceptions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileCannotBeAdded {
    /// `FileDoesNotExist`.
    #[error("File `{0}` does not exist")]
    FileDoesNotExist(String),
    /// `FileIsTooBig`.
    #[error("File `{path}` has a size of {size} which is greater than the maximum allowed {max}")]
    FileIsTooBig {
        /// The file.
        path: String,
        /// Its size, human readable.
        size: String,
        /// The maximum, human readable.
        max: String,
    },
    /// `FileNameNotAllowed`.
    #[error("The file name `{original}` was sanitized to `{sanitized}`. {}", reason(.extension))]
    FileNameNotAllowed {
        /// The name as given.
        original: String,
        /// The sanitized name.
        sanitized: String,
        /// The offending extension.
        extension: Option<String>,
    },
    /// `FileUnacceptableForCollection`.
    #[error(
        "The file with properties `{file}` was not accepted into the collection named `{collection}` of model `{model_type}` with id `{model_id}`"
    )]
    FileUnacceptableForCollection {
        /// The file's properties.
        file: String,
        /// The collection.
        collection: String,
        /// The model's morph type.
        model_type: String,
        /// The model's key.
        model_id: i64,
    },
    /// `InvalidBase64Data`.
    #[error("Invalid base64 data provided")]
    InvalidBase64Data,
    /// `UnreachableUrl`.
    #[error("Url `{0}` cannot be reached")]
    UnreachableUrl(String),
    /// `InvalidUrl::doesNotStartWithProtocol`.
    #[error("Could not add `{0}` because it does not start with either `http://` or `https://`")]
    InvalidUrl(String),
    /// `DiskDoesNotExist`.
    #[error("There is no filesystem disk named `{0}`")]
    DiskDoesNotExist(String),
}

fn reason(extension: &Option<String>) -> String {
    match extension {
        Some(extension) => format!("The extension `{extension}` is not allowed because it poses a security risk."),
        None => "Its extension is not allowed because it poses a security risk.".to_owned(),
    }
}
