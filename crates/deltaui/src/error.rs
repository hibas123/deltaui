//! The error type of the app start and the platform services.

use std::fmt;

/// Why the app could not start, or a platform service did not do what was asked.
///
/// ```no_run
/// # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code, deprecated, unreachable_code)]
/// # use deltaui::prelude::*;
/// # use deltaui::*;
/// # fn main() { let _ = {
/// # let ask_again = signal(false);
/// match notify(Notification::new("Done").body("The export finished")) {
///     Ok(()) => {}
///     Err(deltaui::Error::PermissionDenied) => ask_again.set(true),
///     Err(e) => eprintln!("{e}"),
/// }
/// # }; }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The platform has no such service (notifications on the desktop, say).
    Unsupported,
    /// The user did not allow it.
    PermissionDenied,
    /// No response arrived over the network (no connection, a timeout, a refused TLS
    /// handshake); an HTTP error status is a response, not an error.
    Network(String),
    /// The system reported an error.
    Platform(String),
}

impl Error {
    pub(crate) fn new(err: impl fmt::Display) -> Self {
        Self::Platform(err.to_string())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unsupported => f.write_str("not supported on this platform"),
            Error::PermissionDenied => f.write_str("permission denied"),
            Error::Network(why) => write!(f, "network error: {why}"),
            Error::Platform(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(feature = "camera")]
impl From<crate::camera::CameraError> for Error {
    fn from(e: crate::camera::CameraError) -> Self {
        use crate::camera::CameraError;
        match e {
            CameraError::PermissionDenied => Error::PermissionDenied,
            CameraError::Unsupported => Error::Unsupported,
            CameraError::NoCamera => Error::Platform(e.to_string()),
            CameraError::Failed(why) => Error::Platform(why),
        }
    }
}
