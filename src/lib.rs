//! Search and fetch public product data from Tokopedia, Shopee, and Blibli.
//!
//! Build a [`Config`], hand it to a [`Catalog`], then call [`Catalog::search`],
//! [`Catalog::search_many`], or [`Catalog::product`].
//!
//! [`Config::fixture`] reads sample data compiled into the crate and opens no
//! connection. [`Config::live`] sends real requests.
//!
//! ```
//! use std::time::Duration;
//! use scrape_commerce::{Catalog, Config, Idr, Marketplace, Query, ScrapeError, Search, Sort};
//!
//! # #[tokio::main]
//! # async fn main() -> Result<(), ScrapeError> {
//! let config = Config::fixture("my-app/1.0", Duration::from_secs(1))?;
//! let catalog = Catalog::new(config);
//!
//! let search = Search::new(Query::try_new("keyboard")?)
//!     .sort(Sort::PriceAsc)
//!     .price_range(None, Some(Idr::from_rupiah(600_000)))?;
//! let hits = catalog.search(Marketplace::Tokopedia, &search).await?;
//! assert_eq!(hits[0].price().rupiah(), 319_500);
//!
//! let product = catalog.product(hits[0].id()).await;
//! # let _ = product;
//! # Ok(())
//! # }
//! ```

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
