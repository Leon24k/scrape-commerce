pub(crate) mod blibli;
pub(crate) mod shopee;
pub(crate) mod tokopedia;

use std::fmt;
use std::str::FromStr;

use serde::Serialize;
use serde::ser::Serializer;
use url::Url;

use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};

macro_rules! define_marketplaces {
    ($($variant:ident => $slug:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Marketplace {
            $($variant,)+
        }

        impl Marketplace {
            pub const ALL: &'static [Marketplace] = &[$(Self::$variant,)+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $slug,)+
                }
            }
        }
    };
}

define_marketplaces! {
    Tokopedia => "tokopedia",
    Shopee => "shopee",
    Blibli => "blibli",
}

impl Marketplace {
    /// The registrable domain whose cookies belong to this shop.
    pub(crate) const fn cookie_domain(self) -> &'static str {
        match self {
            Self::Tokopedia => "tokopedia.com",
            Self::Shopee => "shopee.co.id",
            Self::Blibli => "blibli.com",
        }
    }
}

impl fmt::Display for Marketplace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Marketplace {
    type Err = ScrapeError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let slug = raw.trim().to_ascii_lowercase();
        for marketplace in Self::ALL {
            if marketplace.as_str() == slug {
                return Ok(*marketplace);
            }
        }
        Err(ScrapeError::InvalidMarketplace(slug))
    }
}

impl Serialize for Marketplace {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

pub(crate) trait Adapter: Send + Sync {
    fn build_search(&self, query: &Query, limit: Limit) -> Result<HttpRequest, ScrapeError>;

    fn parse_search(&self, body: &[u8], limit: Limit) -> Result<Vec<SearchHit>, ScrapeError>;

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError>;

    fn parse_product(&self, body: &[u8]) -> Result<Product, ScrapeError>;

    fn fixture(&self, operation: Operation) -> &'static [u8];

    /// Whether this HTTP status on a product request means the product does not exist.
    fn product_is_missing(&self, _status: u16) -> bool {
        false
    }
}

pub(crate) fn build(marketplace: Marketplace) -> Box<dyn Adapter> {
    match marketplace {
        Marketplace::Tokopedia => Box::new(tokopedia::Tokopedia),
        Marketplace::Shopee => Box::new(shopee::Shopee),
        Marketplace::Blibli => Box::new(blibli::Blibli),
    }
}

pub(crate) fn absolute_url(
    marketplace: Marketplace,
    operation: &'static str,
    raw: &str,
) -> Result<Url, ScrapeError> {
    Url::parse(raw).map_err(|err| ScrapeError::Parse {
        marketplace,
        operation,
        message: format!("invalid url: {err}"),
    })
}

pub(crate) fn join_url(
    marketplace: Marketplace,
    operation: &'static str,
    base: &str,
    raw: &str,
) -> Result<Url, ScrapeError> {
    let base = absolute_url(marketplace, operation, base)?;
    base.join(raw).map_err(|err| ScrapeError::Parse {
        marketplace,
        operation,
        message: format!("invalid url: {err}"),
    })
}

pub(crate) fn vendor_id(
    marketplace: Marketplace,
    operation: &'static str,
    raw: &str,
) -> Result<ProductId, ScrapeError> {
    ProductId::try_new(marketplace, raw).map_err(|err| ScrapeError::Parse {
        marketplace,
        operation,
        message: err.to_string(),
    })
}
