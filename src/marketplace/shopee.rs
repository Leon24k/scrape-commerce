use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::domain::{Product, ProductId, Search, SearchHit, Sort};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url, number, vendor_id, whole};

const SEARCH_ENDPOINT: &str = "https://shopee.co.id/api/v4/search/search_items";
const PRODUCT_ENDPOINT: &str = "https://shopee.co.id/api/v4/pdp/get_pc";
const AFFILIATE_ENDPOINT: &str = "https://open-api.affiliate.shopee.co.id/graphql";
const IMAGE_BASE: &str = "https://down-id.img.susercontent.com/file/";

/// The web API sends prices as rupiah times 100 000.
const PRICE_SCALE: u64 = 100_000;

/// The Affiliate API returns at most this many products for one request.
const AFFILIATE_MAX_LIMIT: u16 = 50;
/// The web API's error code for an item that does not exist.
const WEB_ITEM_MISSING: i64 = 4;
const AFFILIATE_SORT_RELEVANCE: u8 = 1;
const AFFILIATE_SORT_PRICE_DESC: u8 = 3;
const AFFILIATE_SORT_PRICE_ASC: u8 = 4;
const AFFILIATE_RATE_LIMITED: i64 = 10030;
const AFFILIATE_FIELDS: &str = "itemId shopId productName priceMin priceMax priceDiscountRate sales ratingStar imageUrl shopName productLink";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/shopee_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/shopee_product.json");
const AFFILIATE_FIXTURE: &[u8] = include_bytes!("../../fixtures/shopee_affiliate_offers.json");

/// A Shopee Affiliate Open API application: the caller's own app id and secret.
#[derive(Clone)]
pub(crate) struct Affiliate {
    pub(crate) app_id: String,
    pub(crate) secret: String,
}

impl Affiliate {
    /// Shopee signs a request as SHA-256 over app id, timestamp, body, and secret.
    pub(crate) fn authorization(&self, timestamp: u64, body: &[u8]) -> String {
        let mut digest = Sha256::new();
        digest.update(self.app_id.as_bytes());
        digest.update(timestamp.to_string().as_bytes());
        digest.update(body);
        digest.update(self.secret.as_bytes());
        let signature: String = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!(
            "SHA256 Credential={}, Timestamp={timestamp}, Signature={signature}",
            self.app_id
        )
    }

    fn request(
        &self,
        operation: &'static str,
        arguments: &str,
    ) -> Result<HttpRequest, ScrapeError> {
        let url = absolute_url(Marketplace::Shopee, operation, AFFILIATE_ENDPOINT)?;
        let query =
            format!("{{ productOfferV2({arguments}) {{ nodes {{ {AFFILIATE_FIELDS} }} }} }}");
        let body = serde_json::to_vec(&json!({ "query": query }))
            .map_err(|err| parse_err(operation, err.to_string()))?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let authorization = self.authorization(timestamp, &body);
        Ok(HttpRequest::post_json(url, body).header("authorization", &authorization))
    }
}

/// Shopee through its public web API, or through the official Affiliate Open API
/// when the caller has supplied an application.
pub(crate) struct Shopee {
    affiliate: Option<Affiliate>,
}

impl Shopee {
    pub(crate) fn new(affiliate: Option<Affiliate>) -> Self {
        Self { affiliate }
    }
}

impl Adapter for Shopee {
    fn build_search(&self, search: &Search) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Search.as_str();
        if let Some(affiliate) = &self.affiliate {
            // Pages are counted in the caller's limit, so a limit the API would
            // cut short cannot be paged correctly.
            let limit = search.limit_value().get();
            if limit > AFFILIATE_MAX_LIMIT {
                return Err(ScrapeError::LimitTooHigh {
                    marketplace: Marketplace::Shopee,
                    limit,
                    max: AFFILIATE_MAX_LIMIT,
                });
            }
            let sort = match search.sort_value() {
                Sort::Relevance => AFFILIATE_SORT_RELEVANCE,
                Sort::PriceAsc => AFFILIATE_SORT_PRICE_ASC,
                Sort::PriceDesc => AFFILIATE_SORT_PRICE_DESC,
            };
            // A JSON string literal is also a valid GraphQL string literal.
            let keyword = Value::from(search.query().as_str()).to_string();
            let arguments = format!(
                "keyword: {keyword}, sortType: {sort}, page: {}, limit: {limit}",
                search.page_value().get(),
            );
            return affiliate.request(operation, &arguments);
        }

        let (by, order) = match search.sort_value() {
            Sort::Relevance => ("relevancy", "desc"),
            Sort::PriceAsc => ("price", "asc"),
            Sort::PriceDesc => ("price", "desc"),
        };
        let mut url = absolute_url(Marketplace::Shopee, operation, SEARCH_ENDPOINT)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("by", by)
                .append_pair("keyword", search.query().as_str())
                .append_pair("limit", &search.limit_value().get().to_string())
                .append_pair("newest", &search.offset().to_string())
                .append_pair("order", order)
                .append_pair("page_type", "search")
                .append_pair("scenario", "PAGE_GLOBAL_SEARCH")
                .append_pair("version", "2");
            if let Some(min) = search.min_price() {
                pairs.append_pair("price_min", &min.rupiah().to_string());
            }
            if let Some(max) = search.max_price() {
                pairs.append_pair("price_max", &max.rupiah().to_string());
            }
        }
        Ok(web_request(url))
    }

    fn parse_search(&self, body: &[u8]) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let raw = json_body(operation, body)?;
        if self.affiliate.is_some() {
            return affiliate_nodes(operation, &raw)?
                .iter()
                .map(|node| affiliate_hit(operation, node))
                .collect();
        }

        if let Some(err) = web_error(&raw) {
            return Err(err);
        }
        // A search that matches nothing has a null item list; an answer without one is not a result.
        let items = match raw.get("items") {
            Some(Value::Array(items)) => items.as_slice(),
            Some(Value::Null) => &[],
            _ => return Err(parse_err(operation, "answer has no item list".to_owned())),
        };
        let mut hits = Vec::new();
        for entry in items {
            let item = &entry["item_basic"];
            let (id, url) = identity(operation, &item["shopid"], &item["itemid"])?;
            let price = web_price(&item["price"])
                .ok_or_else(|| parse_err(operation, "item has no price".to_owned()))?;
            let hit = SearchHit::try_new(
                id,
                item["name"].as_str().unwrap_or_default(),
                price,
                url,
                operation,
            )?
            .with_original_price(web_price(&item["price_before_discount"]))
            .with_seller(item["shop_name"].as_str(), item["shop_location"].as_str())
            .with_rating(number(&item["item_rating"]["rating_star"]))
            .with_sold(whole(&item["historical_sold"]))
            .with_image(item["image"].as_str().and_then(image_url));
            hits.push(hit);
        }
        Ok(hits)
    }

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Product.as_str();
        let (shop_id, item_id) = id.shopee_parts()?;
        if let Some(affiliate) = &self.affiliate {
            let arguments = format!("shopId: {shop_id}, itemId: {item_id}, limit: 1");
            return affiliate.request(operation, &arguments);
        }
        let mut url = absolute_url(Marketplace::Shopee, operation, PRODUCT_ENDPOINT)?;
        url.query_pairs_mut()
            .append_pair("shop_id", &shop_id.to_string())
            .append_pair("item_id", &item_id.to_string());
        Ok(web_request(url))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Option<Product>, ScrapeError> {
        let operation = Operation::Product.as_str();
        let raw = json_body(operation, body)?;
        if self.affiliate.is_some() {
            let Some(node) = affiliate_nodes(operation, &raw)?.first() else {
                return Ok(None);
            };
            let hit = affiliate_hit(operation, node)?;
            let product = Product::try_new(
                hit.id().clone(),
                hit.title(),
                hit.price().rupiah(),
                hit.url().clone(),
                hit.seller().unwrap_or_default(),
                operation,
            )?
            .with_original_price(hit.original_price().map(|price| price.rupiah()))
            .with_reviews(hit.rating(), None)
            .with_sold(hit.sold())
            .with_images(hit.image().cloned().into_iter().collect());
            return Ok(Some(product));
        }

        if raw["error"].as_i64() == Some(WEB_ITEM_MISSING) {
            return Ok(None);
        }
        if let Some(err) = web_error(&raw) {
            return Err(err);
        }
        let item = &raw["data"]["item"];
        if !item.is_object() {
            return Err(parse_err(operation, "answer has no item".to_owned()));
        }
        let shop = &raw["data"]["shop_detailed"];
        let (id, url) = identity(operation, &item["shop_id"], &item["item_id"])?;
        let price = web_price(&item["price"])
            .ok_or_else(|| parse_err(operation, "item has no price".to_owned()))?;
        let rating = &item["item_rating"];
        let images = item["images"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(image_url)
            .collect();
        let product = Product::try_new(
            id,
            item["title"].as_str().unwrap_or_default(),
            price,
            url,
            shop["name"].as_str().unwrap_or_default(),
            operation,
        )?
        .with_original_price(web_price(&item["price_before_discount"]))
        .with_location(shop["shop_location"].as_str())
        .with_reviews(
            number(&rating["rating_star"]),
            whole(&rating["total_rating_count"]),
        )
        .with_sold(whole(&item["historical_sold"]))
        .with_stock(whole(&item["stock"]))
        .with_category(item["category_name"].as_str())
        .with_description(item["description"].as_str())
        .with_images(images);
        Ok(Some(product))
    }

    fn fixture(&self, operation: Operation) -> &'static [u8] {
        match (&self.affiliate, operation) {
            (Some(_), _) => AFFILIATE_FIXTURE,
            (None, Operation::Search) => SEARCH_FIXTURE,
            (None, Operation::Product) => PRODUCT_FIXTURE,
        }
    }

    /// The Affiliate API takes an order but no price range.
    fn left_to_the_page(&self, search: &Search) -> Option<&'static str> {
        let ranged = search.min_price().is_some() || search.max_price().is_some();
        (self.affiliate.is_some() && ranged).then_some("price range")
    }
}

fn web_request(url: Url) -> HttpRequest {
    HttpRequest::get(url)
        .header("accept", "application/json")
        .header("referer", "https://shopee.co.id/")
        .header("x-api-source", "pc")
        .header("x-requested-with", "XMLHttpRequest")
        .header("x-shopee-language", "id")
}

fn json_body(operation: &'static str, body: &[u8]) -> Result<Value, ScrapeError> {
    serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))
}

fn identity(
    operation: &'static str,
    shop_id: &Value,
    item_id: &Value,
) -> Result<(ProductId, Url), ScrapeError> {
    let (Some(shop_id), Some(item_id)) = (whole(shop_id), whole(item_id)) else {
        return Err(parse_err(
            operation,
            "item has no shop or item id".to_owned(),
        ));
    };
    let id = vendor_id(
        Marketplace::Shopee,
        operation,
        &format!("{shop_id}.{item_id}"),
    )?;
    let url = absolute_url(
        Marketplace::Shopee,
        operation,
        &format!("https://shopee.co.id/product/{shop_id}/{item_id}"),
    )?;
    Ok((id, url))
}

/// The web API reports a failure as a non-zero `error` in the body of an HTTP 200.
fn web_error(raw: &Value) -> Option<ScrapeError> {
    let code = raw["error"].as_i64().filter(|code| *code != 0)?;
    let message = raw["error_msg"].as_str().unwrap_or("no message");
    Some(ScrapeError::Api {
        marketplace: Marketplace::Shopee,
        code: Some(code),
        message: format!("error {code}: {message}"),
    })
}

fn web_price(raw: &Value) -> Option<u64> {
    raw.as_u64()
        .map(|scaled| scaled / PRICE_SCALE)
        .filter(|rupiah| *rupiah > 0)
}

/// The web API names an image by its file hash.
fn image_url(hash: &str) -> Option<Url> {
    let hash = hash.trim();
    if hash.is_empty() {
        return None;
    }
    Url::parse(hash)
        .or_else(|_| Url::parse(&format!("{IMAGE_BASE}{hash}")))
        .ok()
}

/// The offers in an Affiliate API answer, or the error the API reported.
fn affiliate_nodes<'a>(
    operation: &'static str,
    raw: &'a Value,
) -> Result<&'a [Value], ScrapeError> {
    if let Some(error) = raw["errors"].as_array().and_then(|errors| errors.first()) {
        let code = error["extensions"]["code"].as_i64();
        if code == Some(AFFILIATE_RATE_LIMITED) {
            return Err(ScrapeError::RateLimited {
                marketplace: Marketplace::Shopee,
                retry_after: None,
            });
        }
        return Err(ScrapeError::Api {
            marketplace: Marketplace::Shopee,
            code,
            message: error["message"]
                .as_str()
                .unwrap_or("unknown error")
                .to_owned(),
        });
    }
    raw["data"]["productOfferV2"]["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| parse_err(operation, "answer has no product offers".to_owned()))
}

fn affiliate_hit(operation: &'static str, node: &Value) -> Result<SearchHit, ScrapeError> {
    let (id, url) = identity(operation, &node["shopId"], &node["itemId"])?;
    let price = whole(&node["priceMin"])
        .filter(|rupiah| *rupiah > 0)
        .ok_or_else(|| parse_err(operation, "offer has no price".to_owned()))?;
    // `priceDiscountRate` is a percentage off the original price.
    let original = number(&node["priceDiscountRate"])
        .filter(|rate| *rate > 0.0 && *rate < 100.0)
        .map(|rate| (price as f64 / (1.0 - rate / 100.0)).round() as u64);
    let image = node["imageUrl"]
        .as_str()
        .and_then(|raw| Url::parse(raw).ok());
    Ok(SearchHit::try_new(
        id,
        node["productName"].as_str().unwrap_or_default(),
        price,
        url,
        operation,
    )?
    .with_original_price(original)
    .with_seller(node["shopName"].as_str(), None)
    .with_rating(number(&node["ratingStar"]))
    .with_sold(whole(&node["sales"]))
    .with_image(image))
}

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Shopee,
        operation,
        message,
    }
}
