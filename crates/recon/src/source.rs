//! The passive-source abstraction. A source is a pure mapping from a request
//! URL to a list of candidate hostnames parsed out of the response — no
//! network, no state — so every parser is unit-tested offline. The HTTP
//! fan-out lives in the orchestrator ([`crate::enumerate`]).

/// One keyless OSINT subdomain source.
pub trait Source: Send + Sync {
    /// Stable short identifier, used as the `by_source` key.
    fn name(&self) -> &'static str;
    /// The GET URL to fetch for `domain`.
    fn request_url(&self, domain: &str) -> String;
    /// Parse a response body into candidate hostnames. Pure and offline;
    /// normalization and in-domain filtering happen centrally in `dedup`.
    fn parse(&self, body: &str) -> Vec<String>;
    /// Optional `Accept` header value some JSON APIs require.
    fn accept(&self) -> Option<&'static str> {
        None
    }
}
