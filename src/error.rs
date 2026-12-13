use std::time::Duration;

use crate::marketplace::Marketplace;

#[derive(Debug, thiserror::Error)]
pub enum ScrapeError {
    #[error("query is empty")]
    EmptyQuery,
    #[error("product id is empty")]
    EmptyProductId,
    #[error("invalid product id `{id}` for {marketplace}")]
    InvalidProductId {
        marketplace: Marketplace,
        id: String,
    },
    #[error("no usable {marketplace} cookies: {message}")]
    InvalidCookies {
        marketplace: Marketplace,
        message: String,
    },
    #[error("user agent is empty")]
    EmptyUserAgent,
    #[error("unknown marketplace `{0}`")]
    InvalidMarketplace(String),
    #[error("limit {0} is outside 1..=100")]
    InvalidLimit(u16),
    #[error("no {marketplace} product `{id}`")]
    NotFound {
        marketplace: Marketplace,
        id: String,
    },
    #[error(
        "{marketplace} did not answer in time; it may be dropping this user agent (see --user-agent)"
    )]
    Timeout { marketplace: Marketplace },
    #[error("request to {marketplace} failed: {message}")]
    Network {
        marketplace: Marketplace,
        message: String,
    },
    #[error("{marketplace} rate limited the request")]
    RateLimited {
        marketplace: Marketplace,
        retry_after: Option<Duration>,
    },
    #[error(
        "{marketplace} blocked the request with HTTP {status} (bot challenge); a logged-in session may help (see --cookie-file)"
    )]
    Blocked {
        marketplace: Marketplace,
        status: u16,
    },
    #[error("{marketplace} returned HTTP {status}")]
    HttpStatus {
        marketplace: Marketplace,
        status: u16,
    },
    #[error("{marketplace} {operation} could not be parsed: {message}")]
    Parse {
        marketplace: Marketplace,
        operation: &'static str,
        message: String,
    },
    #[error("failed to build the http client: {0}")]
    Http(String),
    #[error("no adapter registered for {marketplace}")]
    Unregistered { marketplace: Marketplace },
}
