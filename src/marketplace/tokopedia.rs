use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;

use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url};

const BASE_URL: &str = "https://www.tokopedia.com";
const SEARCH_ENDPOINT: &str = "https://gql.tokopedia.com/graphql/SearchProductV5Query";
const SEARCH_GQL: &str = "query SearchProductV5Query($params: String!) { searchProductV5(params: $params) { header { totalData responseCode } data { products { id name url price { text number } shop { id name city } } } } }";
const PAGE_HOST: &str = "www.tokopedia.com";
const PAGE_CACHE_MARKER: &str = "window.__cache=";
const PAGE_CONTENT_TYPE: &str = "pdpDataProductContent";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_product.html");

pub(crate) struct Tokopedia;

impl Adapter for Tokopedia {
    fn build_search(&self, query: &Query, limit: Limit) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Search.as_str();
        let url = absolute_url(Marketplace::Tokopedia, operation, SEARCH_ENDPOINT)?;
        let params = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("device", "desktop")
            .append_pair("q", query.as_str())
            .append_pair("rows", &limit.get().to_string())
            .append_pair("start", "0")
            .append_pair("page", "1")
            .append_pair("source", "search")
            .append_pair("st", "product")
            .finish();
        let payload = json!({
            "operationName": "SearchProductV5Query",
            "variables": { "params": params },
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

    fn parse_search(&self, body: &[u8], limit: Limit) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let envelope: RawSearchEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let mut hits = Vec::new();
        for raw in envelope
            .data
            .search_product_v5
            .data
            .products
            .into_iter()
            .take(limit.as_usize())
        {
            let url = page_url(operation, &raw.url)?;
            let Some(id) = page_id(&url) else {
                continue;
            };
            let price = priced(operation, &raw)?;
            hits.push(SearchHit::try_new(id, &raw.name, price, url, operation)?);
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

    fn parse_product(&self, body: &[u8]) -> Result<Product, ScrapeError> {
        let operation = Operation::Product.as_str();
        let cache = page_cache(operation, body)?;

        let info = cache
            .iter()
            .find(|(key, _)| key.starts_with("pdpBasicInfo") && !key.contains('.'))
            .map(|(_, value)| value)
            .ok_or_else(|| parse_err(operation, "page has no product info".to_owned()))?;
        let content = cache
            .values()
            .find(|value| value["__typename"] == PAGE_CONTENT_TYPE)
            .ok_or_else(|| parse_err(operation, "page has no product content".to_owned()))?;
        let price = &content["price"];
        let price = match price["id"].as_str() {
            Some(reference) => cache.get(reference).unwrap_or(&Value::Null),
            None => price,
        };
        let amount = price["value"]
            .as_u64()
            .ok_or_else(|| parse_err(operation, "page has no price".to_owned()))?;

        let url = page_url(operation, info["url"].as_str().unwrap_or_default())?;
        let id = page_id(&url)
            .ok_or_else(|| parse_err(operation, format!("{url} is not a product page")))?;
        Product::try_new(
            id,
            content["name"].as_str().unwrap_or_default(),
            amount,
            url,
            info["shopName"].as_str().unwrap_or_default(),
            operation,
        )
    }

    fn product_is_missing(&self, status: u16) -> bool {
        matches!(status, 404 | 410)
    }

    fn fixture(&self, operation: Operation) -> &'static [u8] {
        match operation {
            Operation::Search => SEARCH_FIXTURE,
            Operation::Product => PRODUCT_FIXTURE,
        }
    }
}

/// The product page embeds its data as one JSON object assigned to `window.__cache`.
fn page_cache(operation: &'static str, body: &[u8]) -> Result<Map<String, Value>, ScrapeError> {
    let html = String::from_utf8_lossy(body);
    let start = html
        .find(PAGE_CACHE_MARKER)
        .ok_or_else(|| parse_err(operation, "page has no embedded data".to_owned()))?
        + PAGE_CACHE_MARKER.len();
    serde_json::Deserializer::from_str(&html[start..])
        .into_iter::<Map<String, Value>>()
        .next()
        .ok_or_else(|| parse_err(operation, "embedded data is empty".to_owned()))?
        .map_err(|err| parse_err(operation, err.to_string()))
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

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Tokopedia,
        operation,
        message,
    }
}

fn rupiah_label(raw: &str) -> Option<u64> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    let amount = digits.parse::<u64>().ok()?;
    (amount > 0).then_some(amount)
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
}

#[derive(Deserialize)]
struct RawSearchPrice {
    text: Option<String>,
    number: Option<u64>,
}
