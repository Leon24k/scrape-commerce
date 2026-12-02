use serde::Deserialize;

use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url, join_url, vendor_id};

const BASE_URL: &str = "https://www.blibli.com";
const SEARCH_ENDPOINT: &str = "https://www.blibli.com/backend/search/products";
const PRODUCT_ENDPOINT: &str = "https://www.blibli.com/backend/product-detail/products";

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/blibli_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/blibli_product.json");

pub(crate) struct Blibli;

impl Adapter for Blibli {
    fn build_search(&self, query: &Query, limit: Limit) -> Result<HttpRequest, ScrapeError> {
        let mut url = absolute_url(
            Marketplace::Blibli,
            Operation::Search.as_str(),
            SEARCH_ENDPOINT,
        )?;
        url.query_pairs_mut()
            .append_pair("searchTerm", query.as_str())
            .append_pair("start", "0")
            .append_pair("itemPerPage", &limit.get().to_string());
        Ok(HttpRequest::get(url)
            .header("accept", "application/json")
            .header("referer", "https://www.blibli.com/"))
    }

    fn parse_search(&self, body: &[u8], limit: Limit) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let raw: RawSearchEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let mut hits = Vec::new();
        for product in raw.data.products.into_iter().take(limit.as_usize()) {
            let id = vendor_id(Marketplace::Blibli, operation, &product.formatted_id)?;
            let url = join_url(Marketplace::Blibli, operation, BASE_URL, &product.url)?;
            hits.push(SearchHit::try_new(
                id,
                &product.name,
                product.price.min_price,
                url,
                operation,
            )?);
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
        Ok(HttpRequest::get(url)
            .header("accept", "application/json")
            .header("referer", "https://www.blibli.com/"))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Product, ScrapeError> {
        let operation = Operation::Product.as_str();
        let raw: RawProductEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let data = raw.data;
        let id = vendor_id(Marketplace::Blibli, operation, &data.id)?;
        let url = join_url(Marketplace::Blibli, operation, BASE_URL, &data.url)?;
        Product::try_new(
            id,
            &data.name,
            data.price.offered,
            url,
            &data.merchant.name,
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

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Blibli,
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
    #[serde(default)]
    products: Vec<RawSearchProduct>,
}

#[derive(Deserialize)]
struct RawSearchProduct {
    #[serde(rename = "formattedId")]
    formatted_id: String,
    name: String,
    price: RawSearchPrice,
    url: String,
}

#[derive(Deserialize)]
struct RawSearchPrice {
    #[serde(rename = "minPrice")]
    min_price: u64,
}

#[derive(Deserialize)]
struct RawProductEnvelope {
    data: RawProductData,
}

#[derive(Deserialize)]
struct RawProductData {
    id: String,
    name: String,
    url: String,
    price: RawProductPrice,
    merchant: RawMerchant,
}

#[derive(Deserialize)]
struct RawProductPrice {
    offered: u64,
}

#[derive(Deserialize)]
struct RawMerchant {
    name: String,
}
