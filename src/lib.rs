//! Search and fetch public product data from Tokopedia, Shopee, and Blibli.
//!
//! Build a [`Config`], hand it to a [`Catalog`], then call [`Catalog::search`],
//! [`Catalog::search_many`], or [`Catalog::product`].

mod catalog;
mod config;
mod domain;
mod error;
mod http;
mod marketplace;
mod transport;

pub use catalog::{Catalog, sort_hits};
pub use config::Config;
pub use domain::{Idr, Limit, Page, Product, ProductId, Query, Search, SearchHit, Sort};
pub use error::ScrapeError;
pub use marketplace::Marketplace;

#[cfg(test)]
mod tests;
