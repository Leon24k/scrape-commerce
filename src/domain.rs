use std::fmt;
use std::str::FromStr;

use serde::Serialize;
use url::Url;

use crate::error::ScrapeError;
use crate::marketplace::Marketplace;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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
    pub const DEFAULT: Self = Self(10);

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

/// A result page, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page(u16);

impl Page {
    pub const FIRST: Self = Self(1);
    pub const MAX: u16 = 500;

    pub const fn new(value: u16) -> Result<Self, ScrapeError> {
        if value >= 1 && value <= Self::MAX {
            Ok(Self(value))
        } else {
            Err(ScrapeError::InvalidPage(value))
        }
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    PriceAsc,
    PriceDesc,
}

impl Sort {
    pub const ALL: &'static [Sort] = &[Self::Relevance, Self::PriceAsc, Self::PriceDesc];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::PriceAsc => "price-asc",
            Self::PriceDesc => "price-desc",
        }
    }
}

impl fmt::Display for Sort {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for Sort {
    type Err = ScrapeError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let slug = raw.trim().to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|sort| sort.as_str() == slug)
            .ok_or(ScrapeError::InvalidSort(slug))
    }
}

/// What to search for and which slice of the results to return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    query: Query,
    limit: Limit,
    page: Page,
    sort: Sort,
    min_price: Option<Idr>,
    max_price: Option<Idr>,
}

impl Search {
    pub fn new(query: Query) -> Self {
        Self {
            query,
            limit: Limit::DEFAULT,
            page: Page::FIRST,
            sort: Sort::Relevance,
            min_price: None,
            max_price: None,
        }
    }

    pub fn limit(mut self, limit: Limit) -> Self {
        self.limit = limit;
        self
    }

    pub fn page(mut self, page: Page) -> Self {
        self.page = page;
        self
    }

    pub fn sort(mut self, sort: Sort) -> Self {
        self.sort = sort;
        self
    }

    /// Keeps only products priced inside the range. Either end may be open.
    pub fn price_range(mut self, min: Option<Idr>, max: Option<Idr>) -> Result<Self, ScrapeError> {
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            return Err(ScrapeError::InvalidPriceRange { min, max });
        }
        self.min_price = min;
        self.max_price = max;
        Ok(self)
    }

    pub fn query(&self) -> &Query {
        &self.query
    }

    pub const fn limit_value(&self) -> Limit {
        self.limit
    }

    pub const fn page_value(&self) -> Page {
        self.page
    }

    pub const fn sort_value(&self) -> Sort {
        self.sort
    }

    pub const fn min_price(&self) -> Option<Idr> {
        self.min_price
    }

    pub const fn max_price(&self) -> Option<Idr> {
        self.max_price
    }

    /// How many results come before this page.
    pub(crate) const fn offset(&self) -> u32 {
        (self.page.0 as u32 - 1) * self.limit.0 as u32
    }

    pub(crate) fn keeps(&self, price: Idr) -> bool {
        self.min_price.is_none_or(|min| price >= min)
            && self.max_price.is_none_or(|max| price <= max)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProductId {
    marketplace: Marketplace,
    #[serde(rename = "id")]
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

    /// Reads the marketplace and the id out of a product page address.
    pub fn from_url(raw: &str) -> Result<Self, ScrapeError> {
        let unknown = || ScrapeError::UnknownProductUrl(raw.trim().to_owned());
        let url = Url::parse(raw.trim()).map_err(|_| unknown())?;
        let host = url.host_str().ok_or_else(unknown)?;
        let marketplace = Marketplace::ALL
            .iter()
            .copied()
            .find(|shop| {
                let domain = shop.cookie_domain();
                host == domain
                    || host
                        .strip_suffix(domain)
                        .is_some_and(|sub| sub.ends_with('.'))
            })
            .ok_or_else(unknown)?;
        let path = url.path().trim_matches('/');
        let last = path.rsplit('/').next().unwrap_or_default();
        let id = match marketplace {
            Marketplace::Tokopedia => path.to_owned(),
            Marketplace::Shopee => match path.strip_prefix("product/") {
                Some(pair) => pair.replace('/', "."),
                // `<slug>-i.<shop_id>.<item_id>`
                None => last
                    .rsplit_once("-i.")
                    .map(|(_, pair)| pair.to_owned())
                    .ok_or_else(unknown)?,
            },
            Marketplace::Blibli => last.to_owned(),
        };
        Self::try_new(marketplace, &id).map_err(|_| unknown())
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

/// One row of a search result. Fields a shop did not send are `None`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchHit {
    #[serde(flatten)]
    id: ProductId,
    title: String,
    price_idr: Idr,
    original_price_idr: Option<Idr>,
    url: Url,
    seller: Option<String>,
    location: Option<String>,
    rating: Option<f64>,
    sold: Option<u64>,
    image: Option<Url>,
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
            original_price_idr: None,
            url,
            seller: None,
            location: None,
            rating: None,
            sold: None,
            image: None,
            id,
        })
    }

    pub(crate) fn with_original_price(mut self, rupiah: Option<u64>) -> Self {
        self.original_price_idr = struck_price(self.price_idr, rupiah);
        self
    }

    pub(crate) fn with_seller(mut self, name: Option<&str>, location: Option<&str>) -> Self {
        self.seller = present(name);
        self.location = present(location);
        self
    }

    pub(crate) fn with_rating(mut self, rating: Option<f64>) -> Self {
        self.rating = star_rating(rating);
        self
    }

    pub(crate) fn with_sold(mut self, sold: Option<u64>) -> Self {
        self.sold = sold;
        self
    }

    pub(crate) fn with_image(mut self, image: Option<Url>) -> Self {
        self.image = image;
        self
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

    /// The price before a discount, when the shop shows one.
    pub const fn original_price(&self) -> Option<Idr> {
        self.original_price_idr
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn seller(&self) -> Option<&str> {
        self.seller.as_deref()
    }

    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// Average review score out of 5.
    pub const fn rating(&self) -> Option<f64> {
        self.rating
    }

    /// Units sold. Shops round this down, so read it as "at least".
    pub const fn sold(&self) -> Option<u64> {
        self.sold
    }

    pub fn image(&self) -> Option<&Url> {
        self.image.as_ref()
    }
}

/// One product page. Fields a shop did not send are `None` or empty.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Product {
    #[serde(flatten)]
    id: ProductId,
    title: String,
    price_idr: Idr,
    original_price_idr: Option<Idr>,
    url: Url,
    seller: String,
    location: Option<String>,
    rating: Option<f64>,
    review_count: Option<u64>,
    sold: Option<u64>,
    stock: Option<u64>,
    category: Option<String>,
    description: Option<String>,
    images: Vec<Url>,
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
            original_price_idr: None,
            url,
            seller: required(marketplace, operation, "seller", seller)?,
            location: None,
            rating: None,
            review_count: None,
            sold: None,
            stock: None,
            category: None,
            description: None,
            images: Vec::new(),
            id,
        })
    }

    pub(crate) fn with_original_price(mut self, rupiah: Option<u64>) -> Self {
        self.original_price_idr = struck_price(self.price_idr, rupiah);
        self
    }

    pub(crate) fn with_location(mut self, location: Option<&str>) -> Self {
        self.location = present(location);
        self
    }

    pub(crate) fn with_reviews(mut self, rating: Option<f64>, count: Option<u64>) -> Self {
        self.rating = star_rating(rating);
        self.review_count = count;
        self
    }

    pub(crate) fn with_sold(mut self, sold: Option<u64>) -> Self {
        self.sold = sold;
        self
    }

    pub(crate) fn with_stock(mut self, stock: Option<u64>) -> Self {
        self.stock = stock;
        self
    }

    pub(crate) fn with_category(mut self, category: Option<&str>) -> Self {
        self.category = present(category);
        self
    }

    pub(crate) fn with_description(mut self, description: Option<&str>) -> Self {
        self.description = present(description);
        self
    }

    pub(crate) fn with_images(mut self, images: Vec<Url>) -> Self {
        self.images = images;
        self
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

    /// The price before a discount, when the shop shows one.
    pub const fn original_price(&self) -> Option<Idr> {
        self.original_price_idr
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn seller(&self) -> &str {
        &self.seller
    }

    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// Average review score out of 5.
    pub const fn rating(&self) -> Option<f64> {
        self.rating
    }

    pub const fn review_count(&self) -> Option<u64> {
        self.review_count
    }

    pub const fn sold(&self) -> Option<u64> {
        self.sold
    }

    pub const fn stock(&self) -> Option<u64> {
        self.stock
    }

    pub fn category(&self) -> Option<&str> {
        self.category.as_deref()
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn images(&self) -> &[Url] {
        &self.images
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

fn present(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A struck-through price only means something when it is above the selling price.
fn struck_price(price: Idr, original: Option<u64>) -> Option<Idr> {
    original
        .map(Idr::from_rupiah)
        .filter(|original| *original > price)
}

/// Shops send 0 for "no reviews yet". Scores are kept to two decimals.
fn star_rating(rating: Option<f64>) -> Option<f64> {
    rating
        .filter(|score| score.is_finite() && *score > 0.0 && *score <= 5.0)
        .map(|score| (score * 100.0).round() / 100.0)
}
