use std::fmt;

#[derive(Debug)]
pub enum CoreError {
    Io(std::io::Error),
    /// The file's format or codec is not supported by the native decoder.
    Unsupported(String),
    Decode(String),
    Database(String),
    Cancelled,
    Other(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Io(error) => write!(f, "{error}"),
            CoreError::Unsupported(message) => write!(f, "Unsupported audio: {message}"),
            CoreError::Decode(message) => write!(f, "Could not decode audio: {message}"),
            CoreError::Database(message) => write!(f, "Library database error: {message}"),
            CoreError::Cancelled => write!(f, "Cancelled"),
            CoreError::Other(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl CoreError {
    /// Stable machine-readable code for the JavaScript side.
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::Io(error) => match error.kind() {
                std::io::ErrorKind::NotFound => "ENOENT",
                std::io::ErrorKind::PermissionDenied => "EACCES",
                _ => "EIO",
            },
            CoreError::Unsupported(_) => "EUNSUPPORTED",
            CoreError::Decode(_) => "EDECODE",
            CoreError::Database(_) => "EDATABASE",
            CoreError::Cancelled => "ECANCELLED",
            CoreError::Other(_) => "EOTHER",
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        CoreError::Io(error)
    }
}

impl From<rusqlite::Error> for CoreError {
    fn from(error: rusqlite::Error) -> Self {
        CoreError::Database(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
