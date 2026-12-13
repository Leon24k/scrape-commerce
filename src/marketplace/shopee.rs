use serde::Deserialize;

use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
use crate::error::ScrapeError;
use crate::http::{HttpRequest, Operation};
use crate::marketplace::{Adapter, Marketplace, absolute_url, vendor_id};

const SEARCH_ENDPOINT: &str = "https://shopee.co.id/api/v4/search/search_items";
const PRODUCT_ENDPOINT: &str = "https://shopee.co.id/api/v4/pdp/get_pc";

const PRICE_SCALE: u64 = 100_000;

const SEARCH_FIXTURE: &[u8] = include_bytes!("../../fixtures/shopee_search.json");
const PRODUCT_FIXTURE: &[u8] = include_bytes!("../../fixtures/shopee_product.json");

pub(crate) struct Shopee;

impl Adapter for Shopee {
    fn build_search(&self, query: &Query, limit: Limit) -> Result<HttpRequest, ScrapeError> {
        let mut url = absolute_url(
            Marketplace::Shopee,
            Operation::Search.as_str(),
            SEARCH_ENDPOINT,
        )?;
        url.query_pairs_mut()
            .append_pair("by", "relevancy")
            .append_pair("keyword", query.as_str())
            .append_pair("limit", &limit.get().to_string())
            .append_pair("newest", "0")
            .append_pair("order", "desc")
            .append_pair("page_type", "search")
            .append_pair("scenario", "PAGE_GLOBAL_SEARCH")
            .append_pair("version", "2");
        Ok(HttpRequest::get(url)
            .header("accept", "application/json")
            .header("referer", "https://shopee.co.id/")
            .header("x-api-source", "pc")
            .header("x-requested-with", "XMLHttpRequest")
            .header("x-shopee-language", "id"))
    }

    fn parse_search(&self, body: &[u8], limit: Limit) -> Result<Vec<SearchHit>, ScrapeError> {
        let operation = Operation::Search.as_str();
        let raw: RawSearch =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let mut hits = Vec::new();
        for entry in raw.items.into_iter().take(limit.as_usize()) {
            let item = entry.item_basic;
            let id = vendor_id(
                Marketplace::Shopee,
                operation,
                &format!("{}.{}", item.shopid, item.itemid),
            )?;
            let url = absolute_url(
                Marketplace::Shopee,
                operation,
                &format!(
                    "https://shopee.co.id/product/{}/{}",
                    item.shopid, item.itemid
                ),
            )?;
            hits.push(SearchHit::try_new(
                id,
                &item.name,
                whole_rupiah(item.price),
                url,
                operation,
            )?);
        }
        Ok(hits)
    }

    fn build_product(&self, id: &ProductId) -> Result<HttpRequest, ScrapeError> {
        let (shop_id, item_id) = id.shopee_parts()?;
        let mut url = absolute_url(
            Marketplace::Shopee,
            Operation::Product.as_str(),
            PRODUCT_ENDPOINT,
        )?;
        url.query_pairs_mut()
            .append_pair("shop_id", &shop_id.to_string())
            .append_pair("item_id", &item_id.to_string());
        Ok(HttpRequest::get(url)
            .header("accept", "application/json")
            .header("referer", "https://shopee.co.id/")
            .header("x-api-source", "pc")
            .header("x-requested-with", "XMLHttpRequest")
            .header("x-shopee-language", "id"))
    }

    fn parse_product(&self, body: &[u8]) -> Result<Product, ScrapeError> {
        let operation = Operation::Product.as_str();
        let raw: RawProductEnvelope =
            serde_json::from_slice(body).map_err(|err| parse_err(operation, err.to_string()))?;
        let item = raw.data.item;
        let seller = raw
            .data
            .shop_detailed
            .and_then(|shop| shop.name)
            .unwrap_or_default();
        let id = vendor_id(
            Marketplace::Shopee,
            operation,
            &format!("{}.{}", item.shop_id, item.item_id),
        )?;
        let url = absolute_url(
            Marketplace::Shopee,
            operation,
            &format!(
                "https://shopee.co.id/product/{}/{}",
                item.shop_id, item.item_id
            ),
        )?;
        Product::try_new(
            id,
            &item.title,
            whole_rupiah(item.price),
            url,
            &seller,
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

fn whole_rupiah(raw: u64) -> u64 {
    raw / PRICE_SCALE
}

fn parse_err(operation: &'static str, message: String) -> ScrapeError {
    ScrapeError::Parse {
        marketplace: Marketplace::Shopee,
        operation,
        message,
    }
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default)]
    items: Vec<RawSearchItemWrapper>,
}

#[derive(Deserialize)]
struct RawSearchItemWrapper {
    item_basic: RawSearchItem,
}

#[derive(Deserialize)]
struct RawSearchItem {
    itemid: u64,
    shopid: u64,
    name: String,
    price: u64,
}

#[derive(Deserialize)]
struct RawProductEnvelope {
    data: RawProductData,
}

#[derive(Deserialize)]
struct RawProductData {
    item: RawProductItem,
    shop_detailed: Option<RawShop>,
}

#[derive(Deserialize)]
struct RawProductItem {
    item_id: u64,
    shop_id: u64,
    title: String,
    price: u64,
}

#[derive(Deserialize)]
struct RawShop {
    name: Option<String>,
}
