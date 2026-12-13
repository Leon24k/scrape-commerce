pub(crate) mod blibli;
pub(crate) mod shopee;
pub(crate) mod tokopedia;

use std::fmt;
use std::str::FromStr;

use serde::Serialize;
use serde::ser::Serializer;
use url::Url;

use serde_json::Value;

use crate::config::Config;
use crate::domain::{Product, ProductId, Search, SearchHit};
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
    fn build_search(&self, search: &Search) -> Result<HttpRequest, ScrapeError>;

    /// Every row in the response, in the shop's order.
    fn parse_search(&self, body: &[u8]) -> Result<Vec<SearchHit>, ScrapeError>;

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError>;

    /// `None` when the shop answered but has no such product.
    fn parse_product(&self, body: &[u8]) -> Result<Option<Product>, ScrapeError>;

    fn fixture(&self, operation: Operation) -> &'static [u8];

    /// Whether this HTTP status on a product request means the product does not exist.
    fn product_is_missing(&self, _status: u16) -> bool {
        false
    }

    /// The parts of this search the shop is not asked to apply, so that they
    /// reach only the page it sent: "order", "price range", or both.
    fn left_to_the_page(&self, _search: &Search) -> Option<&'static str> {
        None
    }
}

pub(crate) fn build(marketplace: Marketplace, config: &Config) -> Box<dyn Adapter> {
    match marketplace {
        Marketplace::Tokopedia => Box::new(tokopedia::Tokopedia),
        Marketplace::Shopee => Box::new(shopee::Shopee::new(config.shopee_affiliate.clone())),
        Marketplace::Blibli => Box::new(blibli::Blibli),
    }
}

/// A JSON number, or a string holding one. Shops are not consistent about which.
pub(crate) fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub(crate) fn whole(value: &Value) -> Option<u64> {
    number(value)
        .filter(|amount| amount.is_finite() && *amount >= 0.0)
        .map(|amount| amount.round() as u64)
}

/// The digits of a price label such as `Rp1.599.000`.
pub(crate) fn rupiah_label(raw: &str) -> Option<u64> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let amount = digits.parse::<u64>().ok()?;
    (amount > 0).then_some(amount)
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
