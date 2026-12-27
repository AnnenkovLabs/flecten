//! Sign-in to remote servers.

mod callback;
mod client;
mod discovery;
mod flow;
mod grant;
mod http;
mod saved;
mod service;
mod tokens;

use fl_base::{BoxFuture, Result};
use url::Url;

pub use callback::MCP_REDIRECT;
pub use client::{McpAuthorization, McpAuthorizationState, McpOAuthClient, OnSignIn};

/// What a server said when it refused a request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpChallenge {
    /// The scope to include in the next sign-in.
    pub scope: Option<String>,
    /// Where the server describes its sign-in.
    pub resource_metadata: Option<Url>,
}

/// Gives the token for the requests to one server.
pub trait TokenProvider: Send + Sync {
    /// The token to send, renewed when it has run out.
    fn token(&self) -> BoxFuture<'static, Result<Option<String>>>;

    /// A new token after the server refused the last one; nothing when the person has to sign in.
    fn refresh(&self) -> BoxFuture<'static, Result<Option<String>>>;

    /// Remembers what a refusal asked for.
    fn challenge(&self, challenge: McpChallenge);
}

/// The secrets of one server, kept by the program around this crate.
pub trait McpSecureStore: Send + Sync {
    fn get(&self, key: &str) -> BoxFuture<'static, Result<Option<String>>>;

    /// Saves all entries together.
    fn set(&self, entries: Vec<(String, String)>) -> BoxFuture<'static, Result<()>>;

    fn delete(&self, key: &str) -> BoxFuture<'static, Result<()>>;

    /// The person signed out: copies of the sign-in kept elsewhere must not come back.
    fn signed_out(&self) -> BoxFuture<'static, Result<()>>;

    /// Held while a token is renewed, so that another process with the same secrets waits and
    /// does not spend the same refresh token. A store of this process only needs none.
    fn renewal_lock(&self) -> BoxFuture<'static, Result<Box<dyn Send>>> {
        Box::pin(async { Ok(Box::new(()) as Box<dyn Send>) })
    }
}
