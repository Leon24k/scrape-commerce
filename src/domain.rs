use serde::Serialize;
use serde::ser::{SerializeStruct, Serializer};
use url::Url;

use crate::error::ScrapeError;
use crate::marketplace::Marketplace;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Idr(u64);

impl Idr {
    pub const fn from_rupiah(rupiah: u64) -> Self {
        Self(rupiah)
    }

    pub const fn rupiah(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit(u16);

impl Limit {
    pub const MIN: u16 = 1;
    pub const MAX: u16 = 100;

    pub const fn new(value: u16) -> Result<Self, ScrapeError> {
        if value >= Self::MIN && value <= Self::MAX {
            Ok(Self(value))
        } else {
            Err(ScrapeError::InvalidLimit(value))
        }
    }

    pub const fn get(self) -> u16 {
        self.0
    }

    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductId {
    marketplace: Marketplace,
    value: String,
}

impl ProductId {
    pub fn try_new(marketplace: Marketplace, raw: &str) -> Result<Self, ScrapeError> {
        let value = raw.trim();
        if value.is_empty() {
            return Err(ScrapeError::EmptyProductId);
        }
        let well_formed = match marketplace {
            Marketplace::Tokopedia => tokopedia_pair(value).is_some(),
            Marketplace::Shopee => shopee_pair(value).is_some(),
            Marketplace::Blibli => true,
        };
        if !well_formed {
            return Err(ScrapeError::InvalidProductId {
                marketplace,
                id: value.to_owned(),
            });
        }
        let value = match marketplace {
            Marketplace::Tokopedia => value.to_ascii_lowercase(),
            Marketplace::Shopee | Marketplace::Blibli => value.to_owned(),
        };
        Ok(Self { marketplace, value })
    }

    pub const fn marketplace(&self) -> Marketplace {
        self.marketplace
    }

    pub fn as_str(&self) -> &str {
        &self.value
    }

    pub(crate) fn tokopedia_parts(&self) -> Result<(&str, &str), ScrapeError> {
        let found = (self.marketplace == Marketplace::Tokopedia)
            .then(|| tokopedia_pair(&self.value))
            .flatten();
        found.ok_or_else(|| ScrapeError::InvalidProductId {
            marketplace: self.marketplace,
            id: self.value.clone(),
        })
    }

    pub(crate) fn shopee_parts(&self) -> Result<(u64, u64), ScrapeError> {
        let invalid = || ScrapeError::InvalidProductId {
            marketplace: self.marketplace,
            id: self.value.clone(),
        };
        if self.marketplace != Marketplace::Shopee {
            return Err(invalid());
        }
        shopee_pair(&self.value).ok_or_else(invalid)
    }
}

fn tokopedia_pair(raw: &str) -> Option<(&str, &str)> {
    let (shop, slug) = raw.split_once('/')?;
    let segment = |part: &str| {
        !matches!(part, "" | "." | "..")
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    };
    (segment(shop) && segment(slug)).then_some((shop, slug))
}

fn shopee_pair(raw: &str) -> Option<(u64, u64)> {
    let (shop, item) = raw.split_once('.')?;
    if item.contains('.') {
        return None;
    }
    let shop_id = shop.parse::<u64>().ok()?;
    let item_id = item.parse::<u64>().ok()?;
    if shop_id == 0 || item_id == 0 {
        return None;
    }
    Some((shop_id, item_id))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    pub fn try_new(raw: &str) -> Result<Self, ScrapeError> {
        let value = raw.trim();
        if value.is_empty() {
            return Err(ScrapeError::EmptyQuery);
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SearchHit {
    id: ProductId,
    title: String,
    price_idr: Idr,
    url: Url,
}

impl SearchHit {
    pub(crate) fn try_new(
        id: ProductId,
        title: &str,
        price_idr: u64,
        url: Url,
        operation: &'static str,
    ) -> Result<Self, ScrapeError> {
        let marketplace = id.marketplace();
        Ok(Self {
            title: required(marketplace, operation, "title", title)?,
            price_idr: Idr::from_rupiah(price_idr),
            url,
            id,
        })
    }

    pub fn id(&self) -> &ProductId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub const fn price(&self) -> Idr {
        self.price_idr
    }

    pub fn url(&self) -> &Url {
        &self.url
    }
}

impl Serialize for SearchHit {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("SearchHit", 5)?;
        state.serialize_field("marketplace", &self.id.marketplace())?;
        state.serialize_field("id", self.id.as_str())?;
        state.serialize_field("title", &self.title)?;
        state.serialize_field("price_idr", &self.price_idr)?;
        state.serialize_field("url", self.url.as_str())?;
        state.end()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Product {
    id: ProductId,
    title: String,
    price_idr: Idr,
    url: Url,
    seller: String,
}

impl Product {
    pub(crate) fn try_new(
        id: ProductId,
        title: &str,
        price_idr: u64,
        url: Url,
        seller: &str,
        operation: &'static str,
    ) -> Result<Self, ScrapeError> {
        let marketplace = id.marketplace();
        Ok(Self {
            title: required(marketplace, operation, "title", title)?,
            price_idr: Idr::from_rupiah(price_idr),
            url,
            seller: required(marketplace, operation, "seller", seller)?,
            id,
        })
    }

    pub fn id(&self) -> &ProductId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub const fn price(&self) -> Idr {
        self.price_idr
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn seller(&self) -> &str {
        &self.seller
    }
}

impl Serialize for Product {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("Product", 6)?;
        state.serialize_field("marketplace", &self.id.marketplace())?;
        state.serialize_field("id", self.id.as_str())?;
        state.serialize_field("title", &self.title)?;
        state.serialize_field("price_idr", &self.price_idr)?;
        state.serialize_field("url", self.url.as_str())?;
        state.serialize_field("seller", &self.seller)?;
        state.end()
    }
}

fn required(
    marketplace: Marketplace,
    operation: &'static str,
    field: &str,
    value: &str,
) -> Result<String, ScrapeError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ScrapeError::Parse {
            marketplace,
            operation,
            message: format!("{field} is empty"),
        });
    }
    Ok(value.to_owned())
}
