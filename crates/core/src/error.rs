//! One error type. `code` is what the interface translates; `detail` is for the log.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// No OAuth client has been imported yet.
    NoClient,
    /// No session, or Google ended it.
    SignedOut,
    /// The Colab API is not enabled in the user's Google Cloud project.
    ApiDisabled,
    Forbidden,
    /// Colab has no free machine of this kind now.
    NoCapacity,
    /// The compute units or the usage quota ran out.
    NoUnits,
    TooManyMachines,
    RateLimited,
    /// The machine no longer exists.
    MachineGone,
    /// The start failed and Colab did not confirm deletion.
    ShutdownFailed,
    /// The code on the machine failed.
    Remote,
    /// The user stopped an answer and the machine did not confirm it.
    NotStopped,
    /// The file is not an OAuth client that works here.
    BadClient,
    BadInput,
    /// The question alone does not fit in the memory of the model.
    TooLong,
    /// The model that is loaded cannot see photos.
    NoEyes,
    /// A plugin does not take this kind of file; `detail` lists the ones it does.
    WrongFile,
    /// Empty, or over the limit in `detail`.
    TooBig,
    /// Hugging Face has no such repository.
    ModelNotFound,
    /// The author asks for a permission before the download.
    ModelGated,
    /// The repository has no file that Fragua can load.
    NoModel,
    Cancelled,
    Timeout,
    Network,
    Storage,
}

#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub code: Code,
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: Code, detail: impl ToString) -> Self {
        Self { code, detail: detail.to_string() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.detail)
    }
}

impl std::error::Error for Error {}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // The address can hold ids of the user's machine: leave it out.
        Self::new(if e.is_timeout() { Code::Timeout } else { Code::Network }, e.without_url())
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::new(Code::Storage, e)
    }
}
