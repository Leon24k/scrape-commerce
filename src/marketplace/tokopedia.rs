use serde::Deserialize;
use serde_json::json;

use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url, vendor_id};

const SEARCH_ENDPOINT: &str = "https://gql.tokopedia.com/graphql/SearchProductQueryV4";
const PRODUCT_ENDPOINT: &str = "https://gql.tokopedia.com/graphql/PDPBasicInfoQuery";
const SEARCH_GQL: &str = "query SearchProductQueryV4($params: String!) { ace_search_product_v4(params: $params) { header { totalData } data { products { id name price priceInt originalPrice ratingAverage countSold url shop { name city } } } } }";
const PRODUCT_GQL: &str = "query PDPBasicInfoQuery($productID: String!) { pdpBasicInfo(productID: $productID) { productID name url price { value original } stock { value } rating { score count } countSold category description shop { name city } images variants { name price stock } } }";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/tokopedia_product.json");

pub(crate) struct Tokopedia;

impl Adapter for Tokopedia {
    fn build_search(&self, query: &Query, limit: Limit) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Search.as_str();
        let url = absolute_url(Marketplace::Tokopedia, operation, SEARCH_ENDPOINT)?;
        let params = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", query.as_str())
            .append_pair("rows", &limit.get().to_string())
            .append_pair("start", "0")
            .append_pair("source", "search")
            .append_pair("device", "desktop")
            .finish();
        let payload = json!({
            "operationName": "SearchProductQueryV4",
            "variables": { "params": params },
            "query": SEARCH_GQL,
        });
        let body =
            serde_json::to_vec(&payload).map_err(|err| parse_err(operation, err.to_string()))?;
        Ok(HttpRequest::post_json(url, body)
            .header("origin", "https://www.tokopedia.com")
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
            .ace_search_product_v4
            .data
            .products
            .into_iter()
            .take(limit.as_usize())
        {
            let price = priced(operation, &raw)?;
            let id = vendor_id(Marketplace::Tokopedia, operation, &raw.id.into_string())?;
            let url = absolute_url(Marketplace::Tokopedia, operation, &raw.url)?;
            hits.push(SearchHit::try_new(id, &raw.name, price, url, operation)?);
        }
        Ok(hits)
    }

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError> {
        let operation = Operation::Product.as_str();
        let url = absolute_url(Marketplace::Tokopedia, operation, PRODUCT_ENDPOINT)?;
        let payload = json!({
            "operationName": "PDPBasicInfoQuery",
            "variables": { "productID": id.as_str() },
            "query": PRODUCT_GQL,
        });
        let body =
            serde_json::to_vec(&payload).map_err(|err| parse_err(operation, err.to_string()))?;
        Ok(HttpRequest::post_json(url, body)
            .header("origin", "https://www.tokopedia.com")
            .header("referer", "https://www.tokopedia.com/")
            .header("x-source", "tokopedia-lite"))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Product, ScrapeError> {
        let operation = Operation::Product.as_str();
        let envelope: RawProductEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let raw = envelope.data.pdp_basic_info;
        let id = vendor_id(
            Marketplace::Tokopedia,
            operation,
            &raw.product_id.into_string(),
        )?;
        let url = absolute_url(Marketplace::Tokopedia, operation, &raw.url)?;
        Product::try_new(
            id,
            &raw.name,
            raw.price.value,
            url,
            &raw.shop.name,
            operation,
        )
    }

    fn fixture(&self, operation: Operation) -> &'static [u8] {
        match operation {
            Operation::Search => SEARCH_FIXTURE,
            Operation::Product => PRODUCT_FIXTURE,
        }
    }
}

fn priced(operation: &'static str, raw: &RawSearchProduct) -> Result<u64, ScrapeError> {
    if let Some(amount) = raw.price_int.filter(|amount| *amount > 0) {
        return Ok(amount);
    }
    if let Some(amount) = raw.price.as_deref().and_then(rupiah_label) {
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
#[serde(untagged)]
enum StringOrInt {
    Int(u64),
    Str(String),
}

impl StringOrInt {
    fn into_string(self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Str(value) => value,
        }
    }
}

#[derive(Deserialize)]
struct RawSearchEnvelope {
    data: RawSearchData,
}

#[derive(Deserialize)]
struct RawSearchData {
    ace_search_product_v4: RawAceSearch,
}

#[derive(Deserialize)]
struct RawAceSearch {
    data: RawProductList,
}

#[derive(Deserialize)]
struct RawProductList {
    products: Vec<RawSearchProduct>,
}

#[derive(Deserialize)]
struct RawSearchProduct {
    id: StringOrInt,
    name: String,
    price: Option<String>,
    #[serde(rename = "priceInt")]
    price_int: Option<u64>,
    url: String,
}

#[derive(Deserialize)]
struct RawProductEnvelope {
    data: RawProductData,
}

#[derive(Deserialize)]
struct RawProductData {
    #[serde(rename = "pdpBasicInfo")]
    pdp_basic_info: RawPdp,
}

#[derive(Deserialize)]
struct RawPdp {
    #[serde(rename = "productID")]
    product_id: StringOrInt,
    name: String,
    url: String,
    price: RawPdpPrice,
    shop: RawShop,
}

#[derive(Deserialize)]
struct RawPdpPrice {
    value: u64,
}

#[derive(Deserialize)]
struct RawShop {
    name: String,
}
