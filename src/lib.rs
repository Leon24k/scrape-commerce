mod catalog;
mod config;
mod domain;
mod error;
mod http;
mod marketplace;
mod transport;

pub use catalog::Catalog;
pub use config::Config;
pub use domain::{Idr, Limit, Product, ProductId, Query, SearchHit};
pub use error::ScrapeError;
pub use marketplace::Marketplace;

#[cfg(test)]
mod tests;
