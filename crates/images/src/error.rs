//! Why a picture could not be made.

use fl_base::Error;
use fl_base::error::{Code, codes};

/// What kind of failure it was, which decides the advice the agent gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageErrorKind {
    Moderation,
    Auth,
    Quota,
    Invalid,
    Transient,
    Empty,
    Timeout,
}

impl ImageErrorKind {
    /// The kind of an image failure; nothing for a cancellation and other errors.
    pub fn of(error: &Error) -> Option<Self> {
        error.detail::<Self>().copied()
    }

    /// The name the model and the interface see.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Moderation => "moderation",
            Self::Auth => "auth",
            Self::Quota => "quota",
            Self::Invalid => "invalid",
            Self::Transient => "transient",
            Self::Empty => "empty",
            Self::Timeout => "timeout",
        }
    }

    fn code(self) -> Code {
        match self {
            Self::Invalid => codes::INVALID_INPUT,
            Self::Quota => codes::PROVIDER_LIMIT,
            Self::Timeout => codes::TIMEOUT,
            Self::Moderation | Self::Auth | Self::Transient | Self::Empty => codes::PROVIDER_FAILED,
        }
    }

    /// An error of this kind with this text.
    pub fn error(self, message: impl Into<String>) -> Error {
        Error::new(self.code(), message).with_detail(self)
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    ImageErrorKind::Invalid.error(message)
}

pub(crate) fn empty(message: impl Into<String>) -> Error {
    ImageErrorKind::Empty.error(message)
}

pub(crate) fn moderation(message: impl Into<String>) -> Error {
    ImageErrorKind::Moderation.error(message)
}
