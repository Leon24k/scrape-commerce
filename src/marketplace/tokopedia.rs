use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;

use crate::domain::{Product, ProductId, Search, SearchHit, Sort};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url, number, rupiah_label, whole};

const BASE_URL: &str = "https://www.tokopedia.com";
const PAGE_HOST: &str = "www.tokopedia.com";
const SEARCH_ENDPOINT: &str = "https://gql.tokopedia.com/graphql/SearchProductV5Query";
const SEARCH_GQL: &str = "query SearchProductV5Query($params: String!) { searchProductV5(params: $params) { header { totalData responseCode } data { products { id name url mediaURL { image300 } price { text number original } rating shop { name city } labelGroups { position title } } } } }";

/// Tokopedia's `ob` search parameter.
const ORDER_BEST_MATCH: &str = "23";
const ORDER_LOWEST_PRICE: &str = "3";
const ORDER_HIGHEST_PRICE: &str = "4";

const PAGE_CACHE_MARKER: &str = "window.__cache=";
const TYPE_CONTENT: &str = "pdpDataProductContent";
const TYPE_MEDIA: &str = "pdpDataProductMedia";
const TYPE_DESCRIPTION: &str = "pdpDataProductDetailDescription";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_product.html");

pub(crate) struct Tokopedia;

impl Adapter for Tokopedia {
    fn build_search(&self, search: &Search) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Search.as_str();
        let url = absolute_url(Marketplace::Tokopedia, operation, SEARCH_ENDPOINT)?;
        let order = match search.sort_value() {
            Sort::Relevance => ORDER_BEST_MATCH,
            Sort::PriceAsc => ORDER_LOWEST_PRICE,
            Sort::PriceDesc => ORDER_HIGHEST_PRICE,
        };
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        params
            .append_pair("device", "desktop")
            .append_pair("q", search.query().as_str())
            .append_pair("rows", &search.limit_value().get().to_string())
            .append_pair("start", &search.offset().to_string())
            .append_pair("page", &search.page_value().get().to_string())
            .append_pair("ob", order)
            .append_pair("source", "search")
            .append_pair("st", "product");
        if let Some(min) = search.min_price() {
            params.append_pair("pmin", &min.rupiah().to_string());
        }
        if let Some(max) = search.max_price() {
            params.append_pair("pmax", &max.rupiah().to_string());
        }
        let payload = json!({
            "operationName": "SearchProductV5Query",
            "variables": { "params": params.finish() },
            "query": SEARCH_GQL,
        });
        let body =
            serde_json::to_vec(&payload).map_err(|err| parse_err(operation, err.to_string()))?;
        Ok(HttpRequest::post_json(url, body)
            .header("accept", "application/json")
            .header("origin", BASE_URL)
            .header("referer", "https://www.tokopedia.com/")
            .header("x-source", "tokopedia-lite"))
    }

    fn parse_search(&self, body: &[u8]) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let envelope: RawSearchEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let mut hits = Vec::new();
        for raw in envelope.data.search_product_v5.data.products {
            let url = page_url(operation, &raw.url)?;
            let Some(id) = page_id(&url) else {
                continue;
            };
            let price = priced(operation, &raw)?;
            let original = raw.price.original.as_deref().and_then(rupiah_label);
            let sold = raw
                .label_groups
                .iter()
                .flatten()
                .find_map(|label| sold_label(&label.title));
            let shop = raw.shop.unwrap_or_default();
            let image = raw
                .media_url
                .and_then(|media| media.image300)
                .and_then(|image| Url::parse(&image).ok());
            let hit = SearchHit::try_new(id, &raw.name, price, url, operation)?
                .with_original_price(original)
                .with_seller(shop.name.as_deref(), shop.city.as_deref())
                .with_rating(number(&raw.rating))
                .with_sold(sold)
                .with_image(image);
            hits.push(hit);
        }
        Ok(hits)
    }

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Product.as_str();
        let (shop, slug) = id.tokopedia_parts()?;
        let mut url = absolute_url(Marketplace::Tokopedia, operation, BASE_URL)?;
        url.path_segments_mut()
            .map_err(|()| parse_err(operation, "product url cannot take a path".to_owned()))?
            .push(shop)
            .push(slug);
        Ok(HttpRequest::get(url).header("accept", "text/html"))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Option<Product>, ScrapeError> {
        let operation = Operation::Product.as_str();
        let cache = PageCache::read(operation, body)?;

        let info = cache
            .entries
            .iter()
            .find(|(key, _)| key.starts_with("pdpBasicInfo") && !key.contains('.'))
            .map(|(_, value)| value)
            .ok_or_else(|| parse_err(operation, "page has no product info".to_owned()))?;
        let content = cache
            .typed(TYPE_CONTENT)
            .ok_or_else(|| parse_err(operation, "page has no product content".to_owned()))?;
        let price = cache.follow(&content["price"]);
        let amount = price["value"]
            .as_u64()
            .ok_or_else(|| parse_err(operation, "page has no price".to_owned()))?;

        let url = page_url(operation, info["url"].as_str().unwrap_or_default())?;
        let id = page_id(&url)
            .ok_or_else(|| parse_err(operation, format!("{url} is not a product page")))?;

        let stats = cache.follow(&info["stats"]);
        let sales = cache.follow(&info["txStats"]);
        let category = cache.follow(&info["category"]);
        let stock = cache.follow(&content["stock"]);
        let description = cache.typed(TYPE_DESCRIPTION);
        let images = cache
            .typed(TYPE_MEDIA)
            .and_then(|media| media["media"].as_array())
            .into_iter()
            .flatten()
            .map(|entry| cache.follow(entry))
            .filter(|media| media["type"] == "image")
            .filter_map(|media| media["URLOriginal"].as_str())
            .filter_map(|image| Url::parse(image).ok())
            .collect();

        let product = Product::try_new(
            id,
            content["name"].as_str().unwrap_or_default(),
            amount,
            url,
            info["shopName"].as_str().unwrap_or_default(),
            operation,
        )?
        .with_original_price(price["slashPriceFmt"].as_str().and_then(rupiah_label))
        .with_reviews(number(&stats["rating"]), whole(&stats["countReview"]))
        .with_sold(whole(&sales["countSold"]))
        .with_stock(whole(&stock["value"]))
        .with_category(category["name"].as_str())
        .with_description(description.and_then(|detail| detail["content"].as_str()))
        .with_images(images);
        Ok(Some(product))
    }

    fn fixture(&self, operation: Operation) -> &'static [u8] {
        match operation {
            Operation::Search => SEARCH_FIXTURE,
            Operation::Product => PRODUCT_FIXTURE,
        }
    }

    fn product_is_missing(&self, status: u16) -> bool {
        matches!(status, 404 | 410)
    }
}

/// The product page embeds its data as one JSON object assigned to `window.__cache`.
/// Entries point at each other with `{"type": "id", "id": "<key>"}`.
struct PageCache {
    entries: Map<String, Value>,
}

impl PageCache {
    fn read(operation: &'static str, body: &[u8]) -> Result<Self, ScrapeError> {
        let html = String::from_utf8_lossy(body);
        let start = html
            .find(PAGE_CACHE_MARKER)
            .ok_or_else(|| parse_err(operation, "page has no embedded data".to_owned()))?
            + PAGE_CACHE_MARKER.len();
        let entries = serde_json::Deserializer::from_str(&html[start..])
            .into_iter::<Map<String, Value>>()
            .next()
            .ok_or_else(|| parse_err(operation, "embedded data is empty".to_owned()))?
            .map_err(|err| parse_err(operation, err.to_string()))?;
        Ok(Self { entries })
    }

    fn typed(&self, typename: &str) -> Option<&Value> {
        self.entries
            .values()
            .find(|value| value["__typename"] == typename)
    }

    /// The entry a reference points at, or the value itself when it is inline.
    fn follow<'a>(&'a self, value: &'a Value) -> &'a Value {
        match value["id"].as_str() {
            Some(key) if value["type"] == "id" => self.entries.get(key).unwrap_or(&Value::Null),
            _ => value,
        }
    }
}

/// Search urls carry tracking parameters. The page address is the url without them.
fn page_url(operation: &'static str, raw: &str) -> Result<Url, ScrapeError> {
    let mut url = absolute_url(Marketplace::Tokopedia, operation, raw)?;
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// `None` when the url is not a product page, such as a promo or shop page.
fn page_id(url: &Url) -> Option<ProductId> {
    if url.host_str() != Some(PAGE_HOST) {
        return None;
    }
    ProductId::try_new(Marketplace::Tokopedia, url.path().trim_matches('/')).ok()
}

fn priced(operation: &'static str, raw: &RawSearchProduct) -> Result<u64, ScrapeError> {
    if let Some(amount) = raw.price.number.filter(|amount| *amount > 0) {
        return Ok(amount);
    }
    if let Some(amount) = raw.price.text.as_deref().and_then(rupiah_label) {
        return Ok(amount);
    }
    Err(parse_err(
        operation,
        format!("missing price for {}", raw.name),
    ))
}

/// Reads labels such as `11 terjual`, `100+ terjual`, `2,5rb+ terjual`, and `1jt+ terjual`.
pub(crate) fn sold_label(raw: &str) -> Option<u64> {
    let count = raw.trim().to_ascii_lowercase();
    let count = count.strip_suffix("terjual")?.trim().trim_end_matches('+');
    let (digits, unit) = if let Some(thousands) = count.strip_suffix("rb") {
        (thousands, 1_000.0)
    } else if let Some(millions) = count.strip_suffix("jt") {
        (millions, 1_000_000.0)
    } else {
        (count, 1.0)
    };
    let amount: f64 = digits.trim().replace(',', ".").parse().ok()?;
    (amount >= 0.0).then(|| (amount * unit).round() as u64)
}

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Tokopedia,
        operation,
        message,
    }
}

#[derive(Deserialize)]
struct RawSearchEnvelope {
    data: RawSearchData,
}

#[derive(Deserialize)]
struct RawSearchData {
    #[serde(rename = "searchProductV5")]
    search_product_v5: RawSearch,
}

#[derive(Deserialize)]
struct RawSearch {
    data: RawProductList,
}

#[derive(Deserialize)]
struct RawProductList {
    #[serde(default)]
    products: Vec<RawSearchProduct>,
}

#[derive(Deserialize)]
struct RawSearchProduct {
    name: String,
    url: String,
    price: RawSearchPrice,
    #[serde(default)]
    rating: Value,
    #[serde(default)]
    shop: Option<RawShop>,
    #[serde(default, rename = "mediaURL")]
    media_url: Option<RawMedia>,
    #[serde(default, rename = "labelGroups")]
    label_groups: Option<Vec<RawLabel>>,
}

#[derive(Deserialize)]
struct RawSearchPrice {
    text: Option<String>,
    number: Option<u64>,
    original: Option<String>,
}

#[derive(Default, Deserialize)]
struct RawShop {
    name: Option<String>,
    city: Option<String>,
}

#[derive(Deserialize)]
struct RawMedia {
    image300: Option<String>,
}

#[derive(Deserialize)]
struct RawLabel {
    #[serde(default)]
    title: String,
}
