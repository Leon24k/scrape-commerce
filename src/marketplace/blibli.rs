use serde_json::Value;
use url::Url;

use crate::domain::{Product, ProductId, Search, SearchHit, Sort};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{
    Adapter, Marketplace, absolute_url, join_url, number, rupiah_label, vendor_id, whole,
};

const BASE_URL: &str = "https://www.blibli.com";
const SEARCH_ENDPOINT: &str = "https://www.blibli.com/backend/search/products";
const PRODUCT_ENDPOINT: &str = "https://www.blibli.com/backend/product-detail/products";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/blibli_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/blibli_product.json");

pub(crate) struct Blibli;

impl Adapter for Blibli {
    fn build_search(&self, search: &Search) -> Result<HttpRequest, ScrapeError> {
        let mut url = absolute_url(
            Marketplace::Blibli,
            Operation::Search.as_str(),
            SEARCH_ENDPOINT,
        )?;
        url.query_pairs_mut()
            .append_pair("searchTerm", search.query().as_str())
            .append_pair("page", &search.page_value().get().to_string())
            .append_pair("start", &search.offset().to_string())
            .append_pair("itemPerPage", &search.limit_value().get().to_string());
        Ok(request(url))
    }

    fn parse_search(&self, body: &[u8]) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let raw = json_body(operation, body)?;
        let products = raw["data"]["products"]
            .as_array()
            .ok_or_else(|| parse_err(operation, "answer has no product list".to_owned()))?;
        let mut hits = Vec::new();
        for product in products {
            let id = vendor_id(
                Marketplace::Blibli,
                operation,
                product["formattedId"].as_str().unwrap_or_default(),
            )?;
            let url = page_url(operation, &product["url"])?;
            let price = &product["price"];
            let amount = whole(&price["minPrice"])
                .filter(|rupiah| *rupiah > 0)
                .ok_or_else(|| parse_err(operation, "product has no price".to_owned()))?;
            let hit = SearchHit::try_new(
                id,
                product["name"].as_str().unwrap_or_default(),
                amount,
                url,
                operation,
            )?
            .with_original_price(
                price["strikeThroughPriceDisplay"]
                    .as_str()
                    .and_then(rupiah_label),
            )
            .with_seller(
                product["merchantName"].as_str(),
                product["location"].as_str(),
            )
            .with_rating(number(&product["review"]["absoluteRating"]))
            .with_sold(whole(&product["soldCount"]))
            .with_image(images(&product["images"]).into_iter().next());
            hits.push(hit);
        }
        Ok(hits)
    }

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Product.as_str();
        let mut url = absolute_url(Marketplace::Blibli, operation, PRODUCT_ENDPOINT)?;
        url.path_segments_mut()
            .map_err(|()| parse_err(operation, "product url cannot take a path".to_owned()))?
            .push(id.as_str())
            .push("_summary");
        Ok(request(url))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Option<Product>, ScrapeError> {
        let operation = Operation::Product.as_str();
        let raw = json_body(operation, body)?;
        let data = &raw["data"];
        if !data.is_object() {
            // Blibli repeats the HTTP status in the body; only its 404 means "no such product".
            if raw["code"].as_u64() == Some(404) {
                return Ok(None);
            }
            return Err(parse_err(operation, "answer has no product".to_owned()));
        }
        let id = vendor_id(
            Marketplace::Blibli,
            operation,
            data["id"].as_str().unwrap_or_default(),
        )?;
        let url = page_url(operation, &data["url"])?;
        let price = &data["price"];
        let amount = whole(&price["offered"])
            .filter(|rupiah| *rupiah > 0)
            .ok_or_else(|| parse_err(operation, "product has no price".to_owned()))?;
        let merchant = &data["merchant"];
        let review = &data["review"];
        let product = Product::try_new(
            id,
            data["name"].as_str().unwrap_or_default(),
            amount,
            url,
            merchant["name"].as_str().unwrap_or_default(),
            operation,
        )?
        .with_original_price(whole(&price["listed"]))
        .with_location(merchant["location"].as_str())
        .with_reviews(number(&review["absoluteRating"]), whole(&review["count"]))
        .with_sold(whole(&data["soldCount"]))
        .with_stock(whole(&data["stock"]))
        .with_category(data["category"].as_str())
        .with_description(data["description"].as_str())
        .with_images(images(&data["images"]));
        Ok(Some(product))
    }

    fn fixture(&self, operation: Operation) -> &'static [u8] {
        match operation {
            Operation::Search => SEARCH_FIXTURE,
            Operation::Product => PRODUCT_FIXTURE,
        }
    }

    /// The search request carries no order and no price range: Blibli's names
    /// for them are not known, so it answers in its own order.
    fn left_to_the_page(&self, search: &Search) -> Option<&'static str> {
        let ordered = search.sort_value() != Sort::Relevance;
        let ranged = search.min_price().is_some() || search.max_price().is_some();
        match (ordered, ranged) {
            (true, true) => Some("order and price range"),
            (true, false) => Some("order"),
            (false, true) => Some("price range"),
            (false, false) => None,
        }
    }
}

fn request(url: Url) -> HttpRequest {
    HttpRequest::get(url)
        .header("accept", "application/json")
        .header("referer", "https://www.blibli.com/")
}

fn json_body(operation: &'static str, body: &[u8]) -> Result<Value, ScrapeError> {
    serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))
}

/// Blibli sends page addresses relative to its site root.
fn page_url(operation: &'static str, raw: &Value) -> Result<Url, ScrapeError> {
    let path = raw
        .as_str()
        .filter(|path| !path.trim().is_empty())
        .ok_or_else(|| parse_err(operation, "product has no url".to_owned()))?;
    join_url(Marketplace::Blibli, operation, BASE_URL, path)
}

fn images(raw: &Value) -> Vec<Url> {
    raw.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|image| Url::parse(image).ok())
        .collect()
}

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Blibli,
        operation,
        message,
    }
}
