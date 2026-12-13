use std::time::Duration;

use crate::domain::Idr;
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
    #[error("no {marketplace} cookies were found")]
    NoCookies { marketplace: Marketplace },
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
    #[error("{marketplace} returns at most {max} results per request; limit {limit} is too high")]
    LimitTooHigh {
        marketplace: Marketplace,
        limit: u16,
        max: u16,
    },
    #[error("page {0} is outside 1..=500")]
    InvalidPage(u16),
    #[error("unknown sort `{0}`; use relevance, price-asc, or price-desc")]
    InvalidSort(String),
    #[error("min price {} is above max price {}", .min.rupiah(), .max.rupiah())]
    InvalidPriceRange { min: Idr, max: Idr },
    #[error("`{0}` is not a Tokopedia, Shopee, or Blibli product page")]
    UnknownProductUrl(String),
    #[error("{marketplace} credentials are not usable: {message}")]
    InvalidCredentials {
        marketplace: Marketplace,
        message: String,
    },
    #[error("{marketplace} API refused the request: {message}")]
    Api {
        marketplace: Marketplace,
        code: Option<i64>,
        message: String,
    },
    #[error("no {marketplace} product `{id}`")]
    NotFound {
        marketplace: Marketplace,
        id: String,
    },
    #[error("{marketplace} did not answer in time")]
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
    #[error("{marketplace} blocked the request with HTTP {status}")]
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
