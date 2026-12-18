use thiserror::Error;

/// Anything that can go wrong talking to Shoko.
#[derive(Debug, Error)]
pub enum ShokoError {
    /// The base URL or a route could not be turned into a URL.
    #[error("invalid Shoko URL: {0}")]
    Url(#[from] url::ParseError),

    /// Shoko could not be reached, or the connection broke.
    #[error("could not reach Shoko: {}", transport_detail(.0))]
    /// Without its URL: a URL can carry an API key (`apikey=` for SABnzbd, Prowlarr's download links).
    Transport(reqwest::Error),

    /// Shoko refused the credentials or the API key.
    #[error("Shoko refused the credentials (HTTP {status})")]
    Unauthorized { status: u16 },

    /// Shoko answered with an error status.
    #[error("Shoko answered HTTP {status} for {route}: {body}")]
    Status { status: u16, route: String, body: String },

    /// Shoko answered with JSON this adapter does not understand.
    #[error("unexpected answer from Shoko for {route}: {source}")]
    Decode {
        route: String,
        #[source]
        source: serde_json::Error,
    },

    /// The SignalR connection failed.
    #[error("SignalR: {0}")]
    SignalR(String),
}

impl From<reqwest::Error> for ShokoError {
    fn from(error: reqwest::Error) -> Self {
        ShokoError::Transport(error.without_url())
    }
}

impl ShokoError {
    /// Whether retrying later could help (as opposed to a configuration problem).
    pub fn is_transient(&self) -> bool {
        match self {
            ShokoError::Transport(_) | ShokoError::SignalR(_) => true,
            ShokoError::Status { status, .. } => *status >= 500 || *status == 429,
            _ => false,
        }
    }
}

/// A transport error with its causes (`error sending request: dns error: …`): reqwest's own message alone does not
/// say why. The URL is never part of it (it is dropped first: it can carry an API key).
fn transport_detail(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text.push_str(": ");
            text.push_str(&cause_text);
        }
        source = cause.source();
    }
    text
}
