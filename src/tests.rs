use std::str::FromStr;
use std::time::Duration;

use crate::http::{HttpMethod, HttpRequest, HttpResponse, classify};
use crate::marketplace::Adapter;
use crate::marketplace::blibli::Blibli;
use crate::marketplace::shopee::{Affiliate, Shopee};
use crate::marketplace::tokopedia::{Tokopedia, sold_label};
use crate::transport::{Pipeline, RateLimiter, retry_delay, send};
use crate::{
    Catalog, Config, Idr, Limit, Marketplace, Page, ProductId, Query, ScrapeError, Search, Sort,
};

const AGENT: &str = "scrape-commerce/test";
const TOKOPEDIA_ID: &str = "clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";
const TOKOPEDIA_URL: &str = "https://www.tokopedia.com/clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";

fn fixture_config() -> Config {
    Config::fixture(AGENT, Duration::from_millis(1)).unwrap()
}

fn live_config() -> Config {
    Config::live(AGENT, Duration::from_millis(1)).unwrap()
}

fn catalog() -> Catalog {
    Catalog::new(fixture_config())
}

fn search(query: &str) -> Search {
    Search::new(Query::try_new(query).unwrap())
}

fn limit(value: u16) -> Limit {
    Limit::new(value).unwrap()
}

fn idr(rupiah: u64) -> Option<Idr> {
    Some(Idr::from_rupiah(rupiah))
}

fn shopee_web() -> Shopee {
    Shopee::new(None)
}

fn shopee_affiliate() -> Shopee {
    Shopee::new(Some(Affiliate {
        app_id: "123456".to_owned(),
        secret: "secret".to_owned(),
    }))
}

/// The query string of a request, decoded into pairs.
fn pairs(raw: &str) -> Vec<(String, String)> {
    url::form_urlencoded::parse(raw.as_bytes())
        .into_owned()
        .collect()
}

fn pair<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

// ---------------------------------------------------------------- domain

#[test]
fn marketplace_slugs_roundtrip() {
    for marketplace in Marketplace::ALL {
        let parsed = Marketplace::from_str(marketplace.as_str()).unwrap();
        assert_eq!(parsed, *marketplace);
    }
    assert_eq!(
        Marketplace::from_str(" Tokopedia ").unwrap(),
        Marketplace::Tokopedia
    );
    assert!(matches!(
        Marketplace::from_str("amazon"),
        Err(ScrapeError::InvalidMarketplace(_))
    ));
}

#[test]
fn search_options_reject_values_out_of_range() {
    assert_eq!(Limit::new(1).unwrap().get(), 1);
    assert_eq!(Limit::new(100).unwrap().get(), 100);
    assert!(matches!(Limit::new(0), Err(ScrapeError::InvalidLimit(0))));
    assert!(matches!(
        Limit::new(101),
        Err(ScrapeError::InvalidLimit(101))
    ));

    assert_eq!(Page::new(1).unwrap(), Page::FIRST);
    assert!(matches!(Page::new(0), Err(ScrapeError::InvalidPage(0))));
    assert!(matches!(Page::new(501), Err(ScrapeError::InvalidPage(501))));

    for sort in Sort::ALL {
        assert_eq!(Sort::from_str(sort.as_str()).unwrap(), *sort);
    }
    assert_eq!(Sort::from_str(" Price-ASC ").unwrap(), Sort::PriceAsc);
    assert!(matches!(
        Sort::from_str("cheapest"),
        Err(ScrapeError::InvalidSort(_))
    ));

    assert!(search("x").price_range(idr(10), idr(10)).is_ok());
    assert!(search("x").price_range(None, idr(10)).is_ok());
    assert!(matches!(
        search("x").price_range(idr(11), idr(10)),
        Err(ScrapeError::InvalidPriceRange { .. })
    ));
    assert!(matches!(Query::try_new("  "), Err(ScrapeError::EmptyQuery)));
}

#[test]
fn product_ids_follow_each_shop() {
    assert_eq!(
        ProductId::try_new(Marketplace::Shopee, " 123456.987654321 ")
            .unwrap()
            .as_str(),
        "123456.987654321"
    );
    for raw in ["987654321", "1.2.3", "0.1", "1.0", "1.x"] {
        assert!(
            matches!(
                ProductId::try_new(Marketplace::Shopee, raw),
                Err(ScrapeError::InvalidProductId {
                    marketplace: Marketplace::Shopee,
                    ..
                })
            ),
            "{raw}"
        );
    }

    assert_eq!(
        ProductId::try_new(Marketplace::Tokopedia, "Kopi-Kita/Arabika-Gayo")
            .unwrap()
            .as_str(),
        "kopi-kita/arabika-gayo"
    );
    for raw in [
        "13052767863",
        "shop/",
        "/slug",
        "shop/slug/extra",
        "shop/slug?x=1",
        "shop/..",
        "./slug",
    ] {
        assert!(
            matches!(
                ProductId::try_new(Marketplace::Tokopedia, raw),
                Err(ScrapeError::InvalidProductId {
                    marketplace: Marketplace::Tokopedia,
                    ..
                })
            ),
            "{raw}"
        );
    }
    assert!(matches!(
        ProductId::try_new(Marketplace::Blibli, "  "),
        Err(ScrapeError::EmptyProductId)
    ));
}

#[test]
fn product_ids_are_read_from_page_addresses() {
    let cases = [
        (
            "https://www.tokopedia.com/Kopi-Kita/arabika-gayo-250g?extParam=src%3Dsearch",
            Marketplace::Tokopedia,
            "kopi-kita/arabika-gayo-250g",
        ),
        (
            "https://shopee.co.id/product/123456/987654321",
            Marketplace::Shopee,
            "123456.987654321",
        ),
        (
            " https://shopee.co.id/Logitech-MX-Master-3S-i.123456.987654321?sp_atk=abc ",
            Marketplace::Shopee,
            "123456.987654321",
        ),
        (
            "https://www.blibli.com/p/samsung-galaxy-s24-fe/ps--SAM-60045-01234?ds=x",
            Marketplace::Blibli,
            "ps--SAM-60045-01234",
        ),
    ];
    for (url, marketplace, id) in cases {
        let found = ProductId::from_url(url).unwrap();
        assert_eq!(found.marketplace(), marketplace, "{url}");
        assert_eq!(found.as_str(), id, "{url}");
    }

    for url in [
        "not a url",
        "https://www.amazon.com/dp/B000",
        "https://nottokopedia.com/shop/slug",
        "https://www.tokopedia.com/",
        "https://www.tokopedia.com/only-a-shop",
        "https://shopee.co.id/some-category",
    ] {
        assert!(
            matches!(
                ProductId::from_url(url),
                Err(ScrapeError::UnknownProductUrl(_))
            ),
            "{url}"
        );
    }
}

// ------------------------------------------------------------- transport

#[test]
fn http_status_maps_onto_scrape_errors() {
    let found = HttpResponse {
        status: 200,
        retry_after_secs: None,
        body: b"{}".to_vec(),
    };
    let body = classify(Marketplace::Tokopedia, found).unwrap();
    assert_eq!(body, b"{}".to_vec());

    let respond = |status: u16, retry_after_secs: Option<u64>| HttpResponse {
        status,
        retry_after_secs,
        body: Vec::new(),
    };
    assert!(
        classify(Marketplace::Tokopedia, respond(204, None))
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        classify(Marketplace::Shopee, respond(429, Some(30))),
        Err(ScrapeError::RateLimited {
            marketplace: Marketplace::Shopee,
            retry_after: Some(after),
        }) if after == Duration::from_secs(30)
    ));
    for status in [403_u16, 503] {
        assert!(matches!(
            classify(Marketplace::Blibli, respond(status, None)),
            Err(ScrapeError::Blocked {
                marketplace: Marketplace::Blibli,
                status: got,
            }) if got == status
        ));
    }
    assert!(matches!(
        classify(Marketplace::Tokopedia, respond(500, None)),
        Err(ScrapeError::HttpStatus {
            marketplace: Marketplace::Tokopedia,
            status: 500,
        })
    ));
}

#[test]
fn only_errors_that_may_pass_are_retried() {
    let shop = Marketplace::Tokopedia;
    let limited = |retry_after| ScrapeError::RateLimited {
        marketplace: shop,
        retry_after,
    };
    assert_eq!(
        retry_delay(&limited(Some(Duration::from_secs(3))), 0),
        Some(Duration::from_secs(3))
    );
    // A wait longer than the cap is the shop asking to be left alone for now.
    assert_eq!(
        retry_delay(&limited(Some(Duration::from_secs(3600))), 0),
        None
    );
    assert_eq!(
        retry_delay(&limited(Some(Duration::from_secs(30))), 0),
        Some(Duration::from_secs(30))
    );
    assert_eq!(
        retry_delay(&limited(None), 0),
        Some(Duration::from_millis(500))
    );
    assert_eq!(retry_delay(&limited(None), 2), Some(Duration::from_secs(2)));
    let server_error = ScrapeError::HttpStatus {
        marketplace: shop,
        status: 502,
    };
    assert!(retry_delay(&server_error, 0).is_some());

    for fatal in [
        ScrapeError::Blocked {
            marketplace: shop,
            status: 403,
        },
        ScrapeError::Timeout { marketplace: shop },
        ScrapeError::HttpStatus {
            marketplace: shop,
            status: 404,
        },
    ] {
        assert_eq!(retry_delay(&fatal, 0), None, "{fatal}");
    }
}

/// Answers each connection with the next canned response and returns what it was sent.
async fn serve(responses: Vec<&'static str>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut requests = Vec::new();
        for response in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut seen = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
                let read = socket.read(&mut chunk).await.unwrap();
                seen.extend_from_slice(&chunk[..read]);
            }
            socket.write_all(response.as_bytes()).await.unwrap();
            requests.push(String::from_utf8(seen).unwrap().to_ascii_lowercase());
        }
        requests
    });
    (url, server)
}

const BLOCKED: &str = "HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
const LIMITED: &str = "HTTP/1.1 429 Too Many Requests\r\nretry-after: 0\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
const LIMITED_FOR_AN_HOUR: &str = "HTTP/1.1 429 Too Many Requests\r\nretry-after: 3600\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
const FOUND: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok";

#[tokio::test]
async fn live_requests_carry_the_session_cookies_and_report_a_block() {
    let (url, server) = serve(vec![BLOCKED]).await;
    let config = live_config()
        .with_cookies(Marketplace::Shopee, "SPC_EC=abc; csrftoken=t")
        .unwrap();
    let request = HttpRequest::get(url::Url::parse(&url).unwrap());
    let cookies = config.cookies.get(&Marketplace::Shopee).cloned();
    let response = send(&config.client, Marketplace::Shopee, request, cookies)
        .await
        .unwrap();
    assert!(matches!(
        classify(Marketplace::Shopee, response),
        Err(ScrapeError::Blocked { status: 403, .. })
    ));

    let requests = server.await.unwrap();
    assert!(
        requests[0].contains("cookie: spc_ec=abc; csrftoken=t"),
        "{requests:?}"
    );
    assert!(
        requests[0].contains("user-agent: scrape-commerce/test"),
        "{requests:?}"
    );
}

#[tokio::test]
async fn a_rate_limited_request_is_sent_again_and_a_blocked_one_is_not() {
    let shop = Marketplace::Tokopedia;
    let get = |url: &str| {
        let url = url::Url::parse(url).unwrap();
        move || Ok(HttpRequest::get(url.clone()))
    };
    let whole = |body: &[u8]| Ok(body.to_vec());

    let (url, server) = serve(vec![LIMITED, FOUND]).await;
    let pipeline = Pipeline::new(live_config().retries(2));
    let body = pipeline.execute(shop, b"", get(&url), whole).await.unwrap();
    assert_eq!(body, b"ok");
    assert_eq!(server.await.unwrap().len(), 2);

    let (url, server) = serve(vec![BLOCKED]).await;
    assert!(matches!(
        pipeline.execute(shop, b"", get(&url), whole).await,
        Err(ScrapeError::Blocked { status: 403, .. })
    ));
    assert_eq!(server.await.unwrap().len(), 1);

    let (url, server) = serve(vec![LIMITED_FOR_AN_HOUR]).await;
    assert!(matches!(
        pipeline.execute(shop, b"", get(&url), whole).await,
        Err(ScrapeError::RateLimited { .. })
    ));
    assert_eq!(server.await.unwrap().len(), 1);

    let (url, server) = serve(vec![LIMITED]).await;
    let pipeline = Pipeline::new(live_config().retries(0));
    assert!(matches!(
        pipeline.execute(shop, b"", get(&url), whole).await,
        Err(ScrapeError::RateLimited { .. })
    ));
    assert_eq!(server.await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_rate_limit_reported_in_the_body_is_sent_again_with_a_fresh_request() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (url, server) = serve(vec![FOUND, FOUND]).await;
    let pipeline = Pipeline::new(live_config().retries(2));
    let url = url::Url::parse(&url).unwrap();
    let built = AtomicUsize::new(0);
    let parsed = AtomicUsize::new(0);
    let answer = pipeline
        .execute(
            Marketplace::Shopee,
            b"",
            || {
                let attempt = built.fetch_add(1, Ordering::SeqCst);
                Ok(HttpRequest::get(url.clone()).header("x-attempt", &attempt.to_string()))
            },
            |_| {
                if parsed.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err(ScrapeError::RateLimited {
                        marketplace: Marketplace::Shopee,
                        retry_after: Some(Duration::ZERO),
                    })
                } else {
                    Ok("read")
                }
            },
        )
        .await
        .unwrap();
    assert_eq!(answer, "read");

    let requests = server.await.unwrap();
    assert!(requests[0].contains("x-attempt: 0"), "{requests:?}");
    assert!(requests[1].contains("x-attempt: 1"), "{requests:?}");
}

#[tokio::test]
async fn rate_limiter_paces_one_shop_and_not_the_others() {
    let limiter = RateLimiter::new(Duration::from_millis(200));
    let started = std::time::Instant::now();
    for marketplace in Marketplace::ALL {
        limiter.wait(*marketplace).await;
    }
    let first_pass = started.elapsed();
    assert!(
        first_pass < Duration::from_millis(150),
        "shops shared one wait: {first_pass:?}"
    );

    let paced = std::time::Instant::now();
    limiter.wait(Marketplace::Tokopedia).await;
    let waited = paced.elapsed();
    assert!(
        waited >= Duration::from_millis(180),
        "same shop was not paced: {waited:?}"
    );
}

// --------------------------------------------------------------- cookies

#[test]
fn cookies_come_from_a_header_line_or_a_browser_export() {
    let sent = |marketplace: Marketplace, raw: &str| {
        let config = live_config().with_cookies(marketplace, raw).unwrap();
        config.cookies[&marketplace].to_str().unwrap().to_owned()
    };

    assert_eq!(
        sent(Marketplace::Shopee, "Cookie: SPC_EC=abc; csrftoken=x=y ;\n"),
        "SPC_EC=abc; csrftoken=x=y"
    );
    assert_eq!(
        sent(Marketplace::Blibli, "cf_clearance=tok"),
        "cf_clearance=tok"
    );

    let export = "# Netscape HTTP Cookie File\n\
        .blibli.com\tTRUE\t/\tTRUE\t9900000000\tcf_clearance\ttok\n\
        #HttpOnly_www.blibli.com\tFALSE\t/\tTRUE\t0\tsession\ts1\n\
        .blibli.com\tTRUE\t/\tTRUE\t0\tcf_clearance\tduplicate\n\
        .blibli.com\tTRUE\t/\tTRUE\t1000000000\texpired\told\n\
        seller.blibli.com\tFALSE\t/\tTRUE\t0\tseller_session\tx\n\
        .shopee.co.id\tTRUE\t/\tTRUE\t0\tSPC_EC\tabc\n\
        .notblibli.com\tTRUE\t/\tTRUE\t0\tevil\t1\n";
    assert_eq!(
        sent(Marketplace::Blibli, export),
        "cf_clearance=tok; session=s1"
    );
    assert_eq!(sent(Marketplace::Shopee, export), "SPC_EC=abc");

    for raw in ["", "   ", "no pairs here", "=orphan", export] {
        assert!(
            matches!(
                live_config().with_cookies(Marketplace::Tokopedia, raw),
                Err(ScrapeError::NoCookies {
                    marketplace: Marketplace::Tokopedia
                })
            ),
            "{raw:?}"
        );
    }
    assert!(matches!(
        live_config().with_cookies(Marketplace::Shopee, "a=b\u{7f}"),
        Err(ScrapeError::InvalidCookies {
            marketplace: Marketplace::Shopee,
            ..
        })
    ));
}

// -------------------------------------------------------------- requests

#[test]
fn search_requests_carry_the_query_page_order_and_price_range() {
    let plain = search("kopi arabika").limit(limit(5));
    let tuned = search("kopi arabika")
        .limit(limit(20))
        .page(Page::new(3).unwrap())
        .sort(Sort::PriceAsc)
        .price_range(idr(50_000), idr(100_000))
        .unwrap();

    let tokopedia = Tokopedia.build_search(&plain).unwrap();
    assert_eq!(tokopedia.method, HttpMethod::Post);
    assert_eq!(
        tokopedia.url.as_str(),
        "https://gql.tokopedia.com/graphql/SearchProductV5Query"
    );
    let payload: serde_json::Value =
        serde_json::from_slice(tokopedia.body.as_ref().unwrap()).unwrap();
    assert_eq!(payload["operationName"], "SearchProductV5Query");
    let params = pairs(payload["variables"]["params"].as_str().unwrap());
    assert_eq!(pair(&params, "q"), Some("kopi arabika"));
    assert_eq!(pair(&params, "rows"), Some("5"));
    assert_eq!(pair(&params, "start"), Some("0"));
    assert_eq!(pair(&params, "ob"), Some("23"));
    assert_eq!(pair(&params, "pmin"), None);

    let tokopedia = Tokopedia.build_search(&tuned).unwrap();
    let payload: serde_json::Value =
        serde_json::from_slice(tokopedia.body.as_ref().unwrap()).unwrap();
    let params = pairs(payload["variables"]["params"].as_str().unwrap());
    assert_eq!(pair(&params, "rows"), Some("20"));
    assert_eq!(pair(&params, "start"), Some("40"));
    assert_eq!(pair(&params, "page"), Some("3"));
    assert_eq!(pair(&params, "ob"), Some("3"));
    assert_eq!(pair(&params, "pmin"), Some("50000"));
    assert_eq!(pair(&params, "pmax"), Some("100000"));

    let shopee = shopee_web().build_search(&tuned).unwrap();
    assert_eq!(shopee.method, HttpMethod::Get);
    assert_eq!(shopee.url.path(), "/api/v4/search/search_items");
    let params = pairs(shopee.url.query().unwrap());
    assert_eq!(pair(&params, "keyword"), Some("kopi arabika"));
    assert_eq!(pair(&params, "limit"), Some("20"));
    assert_eq!(pair(&params, "newest"), Some("40"));
    assert_eq!(pair(&params, "by"), Some("price"));
    assert_eq!(pair(&params, "order"), Some("asc"));
    assert_eq!(pair(&params, "price_min"), Some("50000"));

    let blibli = Blibli.build_search(&tuned).unwrap();
    assert_eq!(blibli.method, HttpMethod::Get);
    assert_eq!(blibli.url.path(), "/backend/search/products");
    let params = pairs(blibli.url.query().unwrap());
    assert_eq!(pair(&params, "searchTerm"), Some("kopi arabika"));
    assert_eq!(pair(&params, "itemPerPage"), Some("20"));
    assert_eq!(pair(&params, "start"), Some("40"));
    assert_eq!(pair(&params, "page"), Some("3"));
}

#[test]
fn product_requests_carry_the_id() {
    let tokopedia =
        ProductId::try_new(Marketplace::Tokopedia, "kopi-kita/arabika-gayo-250g").unwrap();
    let request = Tokopedia.build_product(&tokopedia).unwrap();
    assert_eq!(request.method, HttpMethod::Get);
    assert_eq!(
        request.url.as_str(),
        "https://www.tokopedia.com/kopi-kita/arabika-gayo-250g"
    );

    let shopee = ProductId::try_new(Marketplace::Shopee, "123456.987654321").unwrap();
    let request = shopee_web().build_product(&shopee).unwrap();
    let params = pairs(request.url.query().unwrap());
    assert_eq!(pair(&params, "shop_id"), Some("123456"));
    assert_eq!(pair(&params, "item_id"), Some("987654321"));

    let blibli = ProductId::try_new(Marketplace::Blibli, "ps--SAM-60045-01234").unwrap();
    let request = Blibli.build_product(&blibli).unwrap();
    assert_eq!(
        request.url.as_str(),
        "https://www.blibli.com/backend/product-detail/products/ps--SAM-60045-01234/_summary"
    );
}

#[test]
fn shops_that_are_not_asked_to_sort_or_filter_say_so() {
    let plain = search("mouse");
    let sorted = search("mouse").sort(Sort::PriceAsc);
    let ranged = search("mouse").price_range(None, idr(100_000)).unwrap();
    let both = search("mouse")
        .sort(Sort::PriceAsc)
        .price_range(None, idr(100_000))
        .unwrap();

    for options in [&plain, &sorted, &ranged, &both] {
        assert_eq!(Tokopedia.left_to_the_page(options), None);
        assert_eq!(shopee_web().left_to_the_page(options), None);
    }
    assert_eq!(Blibli.left_to_the_page(&plain), None);
    assert_eq!(Blibli.left_to_the_page(&sorted), Some("order"));
    assert_eq!(Blibli.left_to_the_page(&ranged), Some("price range"));
    assert_eq!(
        Blibli.left_to_the_page(&both),
        Some("order and price range")
    );
    assert_eq!(shopee_affiliate().left_to_the_page(&sorted), None);
    assert_eq!(
        shopee_affiliate().left_to_the_page(&both),
        Some("price range")
    );

    // Sample data is the whole result set, so nothing is left on another page.
    let shop = Marketplace::Blibli;
    assert_eq!(catalog().left_to_the_page(shop, &sorted), None);
    assert_eq!(
        Catalog::new(live_config()).left_to_the_page(shop, &sorted),
        Some("order")
    );
}

// ---------------------------------------------------------------- parsers

#[test]
fn malformed_json_is_a_parse_error() {
    let cases: [(&dyn Adapter, Marketplace); 4] = [
        (&Tokopedia, Marketplace::Tokopedia),
        (&shopee_web(), Marketplace::Shopee),
        (&shopee_affiliate(), Marketplace::Shopee),
        (&Blibli, Marketplace::Blibli),
    ];
    for (adapter, marketplace) in cases {
        assert!(
            matches!(
                adapter.parse_search(b"{not json"),
                Err(ScrapeError::Parse {
                    marketplace: found,
                    operation: "search",
                    ..
                }) if found == marketplace
            ),
            "{marketplace}"
        );
    }
}

#[test]
fn tokopedia_search_reads_labels_and_skips_rows_that_are_not_products() {
    let body = br#"{
        "data": {
            "searchProductV5": {
                "data": {
                    "products": [{
                        "id": 42,
                        "name": "Label Only",
                        "price": { "text": "Rp12.500", "number": 0, "original": "Rp20.000" },
                        "rating": "4.85",
                        "shop": { "name": "Toko Label", "city": " " },
                        "labelGroups": [
                            { "position": "x", "title": "Bisa COD" },
                            { "position": "y", "title": "2,5rb+ terjual" }
                        ],
                        "url": "https://www.tokopedia.com/shop/label-only?extParam=src%3Dsearch"
                    }, {
                        "id": 43,
                        "name": "Promo Banner",
                        "price": { "text": "Rp1", "number": 1 },
                        "url": "https://www.tokopedia.com/promo/landing/page"
                    }, {
                        "id": 44,
                        "name": "Other Host",
                        "price": { "text": "Rp1", "number": 1 },
                        "url": "https://ta.tokopedia.com/shop/label-only"
                    }]
                }
            }
        }
    }"#;
    let hits = Tokopedia.parse_search(body).unwrap();
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!(hit.id().as_str(), "shop/label-only");
    assert_eq!(hit.price(), Idr::from_rupiah(12_500));
    assert_eq!(hit.original_price(), idr(20_000));
    assert_eq!(
        hit.url().as_str(),
        "https://www.tokopedia.com/shop/label-only"
    );
    assert_eq!(hit.seller(), Some("Toko Label"));
    assert_eq!(hit.location(), None);
    assert_eq!(hit.rating(), Some(4.85));
    assert_eq!(hit.sold(), Some(2_500));
    assert_eq!(hit.image(), None);

    let blank = br#"{"data": {"searchProductV5": {"data": {"products": [{
        "id": 7,
        "name": "  ",
        "price": { "text": "Rp1.000", "number": 1000 },
        "url": "https://www.tokopedia.com/shop/blank"
    }]}}}}"#;
    assert!(matches!(
        Tokopedia.parse_search(blank),
        Err(ScrapeError::Parse {
            marketplace: Marketplace::Tokopedia,
            operation: "search",
            ..
        })
    ));
}

#[test]
fn tokopedia_sold_labels_become_counts() {
    assert_eq!(sold_label("11 terjual"), Some(11));
    assert_eq!(sold_label("40+ terjual"), Some(40));
    assert_eq!(sold_label("1rb+ terjual"), Some(1_000));
    assert_eq!(sold_label("2,5rb+ terjual"), Some(2_500));
    assert_eq!(sold_label("10 rb+ Terjual"), Some(10_000));
    assert_eq!(sold_label("1,2jt+ terjual"), Some(1_200_000));
    assert_eq!(sold_label("Bisa COD"), None);
    assert_eq!(sold_label("terjual"), None);
}

#[test]
fn tokopedia_product_page_reads_inline_values_and_rejects_pages_without_data() {
    let page = br#"<html><script>window.__cache={
        "pdpBasicInfo9": {"shopName": "Kopi Kita", "url": "https://www.tokopedia.com/kopi-kita/arabika-gayo-250g"},
        "a-bundle": {"name": "Bundle Hemat", "price": {"value": 1}, "__typename": "pdpDataBundle"},
        "content": {
            "name": "Arabika Gayo 250g",
            "price": {"value": 85000, "slashPriceFmt": "Rp100.000"},
            "stock": {"value": "12"},
            "__typename": "pdpDataProductContent"
        }
    };</script></html>"#;
    let product = Tokopedia.parse_product(page).unwrap().unwrap();
    assert_eq!(product.id().as_str(), "kopi-kita/arabika-gayo-250g");
    assert_eq!(product.title(), "Arabika Gayo 250g");
    assert_eq!(product.price(), Idr::from_rupiah(85_000));
    assert_eq!(product.original_price(), idr(100_000));
    assert_eq!(product.stock(), Some(12));
    assert_eq!(product.seller(), "Kopi Kita");
    assert_eq!(product.rating(), None);
    assert!(product.images().is_empty());
    assert!(Tokopedia.product_is_missing(410));
    assert!(!shopee_web().product_is_missing(404));

    for page in [
        &b"<html><body>challenge</body></html>"[..],
        &b"<script>window.__cache={\"ROOT_QUERY\":{}};</script>"[..],
        &b"<script>window.__cache={not json"[..],
    ] {
        assert!(matches!(
            Tokopedia.parse_product(page),
            Err(ScrapeError::Parse {
                marketplace: Marketplace::Tokopedia,
                operation: "product",
                ..
            })
        ));
    }
}

#[test]
fn a_shop_answer_without_the_product_is_not_a_parse_error() {
    assert!(
        shopee_web()
            .parse_product(br#"{"error": 4, "data": null}"#)
            .unwrap()
            .is_none()
    );
    assert!(
        Blibli
            .parse_product(br#"{"code": 404, "data": null}"#)
            .unwrap()
            .is_none()
    );
    assert!(
        shopee_affiliate()
            .parse_product(br#"{"data": {"productOfferV2": {"nodes": []}}}"#)
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_shop_answer_that_reports_a_failure_is_not_an_empty_result() {
    let blibli_failure = br#"{"code": 500, "status": "INTERNAL_SERVER_ERROR"}"#;
    assert!(matches!(
        Blibli.parse_search(blibli_failure),
        Err(ScrapeError::Parse { .. })
    ));
    assert!(matches!(
        Blibli.parse_product(blibli_failure),
        Err(ScrapeError::Parse { .. })
    ));
    assert!(
        Blibli
            .parse_search(br#"{"code": 200, "data": {"products": []}}"#)
            .unwrap()
            .is_empty()
    );

    let shopee_failure = br#"{"error": 90309999, "error_msg": "blocked", "data": null}"#;
    for outcome in [
        shopee_web().parse_search(shopee_failure).map(drop),
        shopee_web().parse_product(shopee_failure).map(drop),
    ] {
        match outcome {
            Err(ScrapeError::Api { code, message, .. }) => {
                assert_eq!(code, Some(90_309_999));
                assert_eq!(message, "error 90309999: blocked");
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(matches!(
        shopee_web().parse_search(b"{}"),
        Err(ScrapeError::Parse { .. })
    ));
    assert!(matches!(
        shopee_web().parse_product(br#"{"error": 0, "data": null}"#),
        Err(ScrapeError::Parse { .. })
    ));
    assert!(
        shopee_web()
            .parse_search(br#"{"error": 0, "items": null}"#)
            .unwrap()
            .is_empty()
    );
}

// ------------------------------------------------------- shopee affiliate

#[test]
fn shopee_affiliate_requests_are_signed_with_the_app_secret() {
    let affiliate = Affiliate {
        app_id: "123456".to_owned(),
        secret: "secret".to_owned(),
    };
    // sha256("123456" + "1700000000" + body + "secret")
    assert_eq!(
        affiliate.authorization(1_700_000_000, br#"{"query":"x"}"#),
        "SHA256 Credential=123456, Timestamp=1700000000, \
         Signature=6ab391edd24d6c78b3f98c8cdcc341d9c3c8b0e662f02d9e1337382ee4d7d4f2"
    );

    let tuned = search(r#"mouse "silent""#)
        .limit(limit(50))
        .page(Page::new(2).unwrap())
        .sort(Sort::PriceDesc);
    let request = shopee_affiliate().build_search(&tuned).unwrap();
    assert_eq!(request.method, HttpMethod::Post);
    assert_eq!(
        request.url.as_str(),
        "https://open-api.affiliate.shopee.co.id/graphql"
    );
    let authorization = request
        .headers
        .iter()
        .find(|(name, _)| name == "authorization")
        .map(|(_, value)| value.as_str())
        .unwrap();
    assert!(authorization.starts_with("SHA256 Credential=123456, Timestamp="));
    assert!(!authorization.contains("secret"));
    let payload: serde_json::Value =
        serde_json::from_slice(request.body.as_ref().unwrap()).unwrap();
    let query = payload["query"].as_str().unwrap();
    assert!(query.contains(r#"keyword: "mouse \"silent\"""#), "{query}");
    assert!(query.contains("sortType: 3"), "{query}");
    assert!(query.contains("page: 2"), "{query}");
    assert!(query.contains("limit: 50"), "{query}");

    // The API cuts a longer page short, which would shift every later page.
    assert!(matches!(
        shopee_affiliate().build_search(&search("mouse").limit(limit(51))),
        Err(ScrapeError::LimitTooHigh {
            marketplace: Marketplace::Shopee,
            limit: 51,
            max: 50,
        })
    ));
    assert!(
        shopee_web()
            .build_search(&search("mouse").limit(limit(100)))
            .is_ok()
    );

    let id = ProductId::try_new(Marketplace::Shopee, "123456.987654321").unwrap();
    let request = shopee_affiliate().build_product(&id).unwrap();
    let payload: serde_json::Value =
        serde_json::from_slice(request.body.as_ref().unwrap()).unwrap();
    let query = payload["query"].as_str().unwrap();
    assert!(
        query.contains("shopId: 123456, itemId: 987654321"),
        "{query}"
    );
}

#[test]
fn shopee_affiliate_credentials_are_checked_before_use() {
    assert!(
        live_config()
            .with_shopee_affiliate(" 123456 ", " s3cret ")
            .is_ok()
    );
    for (app_id, secret) in [("", "secret"), ("abc", "secret"), ("123456", "  ")] {
        assert!(
            matches!(
                live_config().with_shopee_affiliate(app_id, secret),
                Err(ScrapeError::InvalidCredentials {
                    marketplace: Marketplace::Shopee,
                    ..
                })
            ),
            "{app_id:?} {secret:?}"
        );
    }
}

#[tokio::test]
async fn shopee_affiliate_answers_become_hits_products_and_errors() {
    let config = fixture_config()
        .with_shopee_affiliate("123456", "secret")
        .unwrap();
    let catalog = Catalog::new(config);

    let hits = catalog
        .search(Marketplace::Shopee, &search("mouse"))
        .await
        .unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].id().as_str(), "123456.987654321");
    assert_eq!(hits[0].price(), Idr::from_rupiah(1_499_000));
    // 12% off: 1 499 000 / 0.88
    assert_eq!(hits[0].original_price(), idr(1_703_409));
    assert_eq!(hits[0].seller(), Some("Logitech Official Shop"));
    assert_eq!(hits[0].rating(), Some(4.9));
    assert_eq!(hits[0].sold(), Some(830));
    assert_eq!(
        hits[0].url().as_str(),
        "https://shopee.co.id/product/123456/987654321"
    );
    assert_eq!(hits[1].original_price(), None);

    let id = ProductId::try_new(Marketplace::Shopee, "123456.987654321").unwrap();
    let product = catalog.product(&id).await.unwrap();
    assert_eq!(product.id(), &id);
    assert_eq!(product.seller(), "Logitech Official Shop");
    assert_eq!(product.images().len(), 1);

    let other = ProductId::try_new(Marketplace::Shopee, "1.2").unwrap();
    assert!(matches!(
        catalog.product(&other).await,
        Err(ScrapeError::NotFound { .. })
    ));

    let refused = br#"{"errors":[{"message":"error [10035]: no access","extensions":{"code":10035,"message":"no access"}}]}"#;
    assert!(matches!(
        shopee_affiliate().parse_search(refused),
        Err(ScrapeError::Api {
            marketplace: Marketplace::Shopee,
            code: Some(10035),
            ..
        })
    ));
    let throttled = br#"{"errors":[{"message":"slow down","extensions":{"code":10030}}]}"#;
    assert!(matches!(
        shopee_affiliate().parse_search(throttled),
        Err(ScrapeError::RateLimited {
            marketplace: Marketplace::Shopee,
            ..
        })
    ));
}

// --------------------------------------------------------------- catalog

#[tokio::test]
async fn fixture_search_returns_each_shop_snapshot() {
    let catalog = catalog();
    let query = search("not-in-titles");

    let tokopedia = catalog
        .search(Marketplace::Tokopedia, &query)
        .await
        .unwrap();
    assert_eq!(tokopedia.len(), 3);
    let first = &tokopedia[0];
    assert_eq!(first.id().as_str(), TOKOPEDIA_ID);
    assert_eq!(
        first.title(),
        "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104"
    );
    assert_eq!(first.price(), Idr::from_rupiah(575_000));
    assert_eq!(first.original_price(), None);
    assert_eq!(first.url().as_str(), TOKOPEDIA_URL);
    assert_eq!(first.seller(), Some("Clover Gaming Indonesia"));
    assert_eq!(first.location(), Some("Bandung"));
    assert_eq!(first.rating(), Some(5.0));
    assert_eq!(first.sold(), Some(40));
    assert!(first.image().is_some());
    assert_eq!(tokopedia[1].price(), Idr::from_rupiah(319_500));
    assert_eq!(tokopedia[1].original_price(), idr(700_000));
    assert!(tokopedia[2].id().as_str().starts_with("winskamera/"));

    let row = serde_json::to_value(first).unwrap();
    let keys: Vec<&str> = row
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "id",
            "image",
            "location",
            "marketplace",
            "original_price_idr",
            "price_idr",
            "rating",
            "seller",
            "sold",
            "title",
            "url"
        ]
    );
    assert_eq!(row["marketplace"], "tokopedia");
    assert_eq!(row["id"], TOKOPEDIA_ID);
    assert_eq!(row["price_idr"], 575_000);
    assert!(row["original_price_idr"].is_null());
    assert_eq!(row["rating"], 5.0);

    let shopee = catalog.search(Marketplace::Shopee, &query).await.unwrap();
    assert_eq!(shopee.len(), 2);
    assert_eq!(shopee[0].id().as_str(), "123456.987654321");
    assert_eq!(shopee[0].price(), Idr::from_rupiah(1_499_000));
    assert_eq!(shopee[0].original_price(), idr(1_699_000));
    assert_eq!(shopee[0].seller(), Some("Logitech Official Shop"));
    assert_eq!(shopee[0].location(), Some("KOTA JAKARTA BARAT"));
    assert_eq!(shopee[0].rating(), Some(4.95));
    assert_eq!(shopee[0].sold(), Some(830));
    assert_eq!(
        shopee[0].url().as_str(),
        "https://shopee.co.id/product/123456/987654321"
    );
    assert_eq!(shopee[1].original_price(), None);

    let blibli = catalog.search(Marketplace::Blibli, &query).await.unwrap();
    assert_eq!(blibli.len(), 2);
    assert_eq!(blibli[0].id().as_str(), "ps--SAM-60045-01234");
    assert_eq!(blibli[0].price(), Idr::from_rupiah(8_999_000));
    assert_eq!(blibli[0].original_price(), idr(9_999_000));
    assert_eq!(blibli[0].seller(), Some("Samsung Official Store"));
    assert_eq!(blibli[0].location(), Some("Kota Jakarta Selatan"));
    assert_eq!(blibli[0].rating(), Some(4.9));
    assert_eq!(blibli[0].sold(), Some(310));
    assert_eq!(
        blibli[1].url().as_str(),
        "https://www.blibli.com/p/anker-nano-ii-65w-gan/ps--ANR-70012-09911"
    );
}

#[tokio::test]
async fn search_pages_sorts_and_filters() {
    let catalog = catalog();
    let prices = |hits: &[crate::SearchHit]| -> Vec<u64> {
        hits.iter().map(|hit| hit.price().rupiah()).collect()
    };
    let tokopedia = |options: Search| {
        let catalog = &catalog;
        async move {
            let hits = catalog
                .search(Marketplace::Tokopedia, &options)
                .await
                .unwrap();
            prices(&hits)
        }
    };

    assert_eq!(tokopedia(search("x")).await, [575_000, 319_500, 869_000]);
    assert_eq!(tokopedia(search("x").limit(limit(2))).await.len(), 2);
    let second_page = search("x").limit(limit(2)).page(Page::new(2).unwrap());
    assert_eq!(tokopedia(second_page).await, [869_000]);
    let past_the_end = search("x").page(Page::new(9).unwrap());
    assert!(tokopedia(past_the_end).await.is_empty());

    assert_eq!(
        tokopedia(search("x").sort(Sort::PriceAsc)).await,
        [319_500, 575_000, 869_000]
    );
    assert_eq!(
        tokopedia(search("x").sort(Sort::PriceDesc)).await,
        [869_000, 575_000, 319_500]
    );
    let ranged = search("x").price_range(idr(400_000), idr(600_000)).unwrap();
    assert_eq!(tokopedia(ranged).await, [575_000]);
    let capped = search("x").price_range(None, idr(575_000)).unwrap();
    assert_eq!(tokopedia(capped).await, [575_000, 319_500]);

    // Pages are cut after sorting and filtering, so no product shows up twice.
    let page = |number: u16, options: Search| {
        tokopedia(options.limit(limit(1)).page(Page::new(number).unwrap()))
    };
    let dearest_first = || search("x").sort(Sort::PriceDesc);
    assert_eq!(page(1, dearest_first()).await, [869_000]);
    assert_eq!(page(2, dearest_first()).await, [575_000]);
    assert_eq!(page(3, dearest_first()).await, [319_500]);
    let cheap = || search("x").price_range(None, idr(575_000)).unwrap();
    assert_eq!(page(1, cheap()).await, [575_000]);
    assert_eq!(page(2, cheap()).await, [319_500]);
    assert!(page(3, cheap()).await.is_empty());

    let everywhere = catalog.search_many(Marketplace::ALL, &search("x")).await;
    let found: Vec<(Marketplace, usize)> = everywhere
        .iter()
        .map(|(marketplace, hits)| (*marketplace, hits.as_ref().unwrap().len()))
        .collect();
    assert_eq!(
        found,
        [
            (Marketplace::Tokopedia, 3),
            (Marketplace::Shopee, 2),
            (Marketplace::Blibli, 2)
        ]
    );
}

#[tokio::test]
async fn fixture_product_returns_each_shop_snapshot() {
    let catalog = catalog();

    let id = ProductId::try_new(Marketplace::Tokopedia, TOKOPEDIA_ID).unwrap();
    let tokopedia = catalog.product(&id).await.unwrap();
    assert_eq!(tokopedia.id(), &id);
    assert_eq!(
        tokopedia.title(),
        "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104 - Blue Switch"
    );
    assert_eq!(tokopedia.price(), Idr::from_rupiah(575_000));
    assert_eq!(tokopedia.url().as_str(), TOKOPEDIA_URL);
    assert_eq!(tokopedia.seller(), "Clover Gaming Indonesia");
    assert_eq!(tokopedia.rating(), Some(5.0));
    assert_eq!(tokopedia.review_count(), Some(16));
    assert_eq!(tokopedia.sold(), Some(40));
    assert_eq!(tokopedia.stock(), Some(1));
    assert_eq!(tokopedia.category(), Some("Keyboard Gaming"));
    assert!(
        tokopedia
            .description()
            .unwrap()
            .starts_with("Clover Gaming Indonesia")
    );
    assert_eq!(tokopedia.images().len(), 3);

    let row = serde_json::to_value(&tokopedia).unwrap();
    let keys: Vec<&str> = row
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "category",
            "description",
            "id",
            "images",
            "location",
            "marketplace",
            "original_price_idr",
            "price_idr",
            "rating",
            "review_count",
            "seller",
            "sold",
            "stock",
            "title",
            "url"
        ]
    );

    let id = ProductId::try_new(Marketplace::Shopee, "123456.987654321").unwrap();
    let shopee = catalog.product(&id).await.unwrap();
    assert_eq!(
        shopee.title(),
        "Logitech MX Master 3S Wireless Performance Mouse"
    );
    assert_eq!(shopee.price(), Idr::from_rupiah(1_499_000));
    assert_eq!(shopee.original_price(), idr(1_699_000));
    assert_eq!(shopee.seller(), "Logitech Official Shop");
    assert_eq!(shopee.location(), Some("KOTA JAKARTA BARAT"));
    assert_eq!(shopee.rating(), Some(4.95));
    assert_eq!(shopee.review_count(), Some(390));
    assert_eq!(shopee.stock(), Some(62));
    assert_eq!(shopee.category(), Some("Komputer & Aksesoris / Mouse"));
    assert_eq!(
        shopee.images()[0].as_str(),
        "https://down-id.img.susercontent.com/file/id-11134207-7r98o-mxmaster3s-graphite"
    );

    let id = ProductId::try_new(Marketplace::Blibli, "ps--SAM-60045-01234").unwrap();
    let blibli = catalog.product(&id).await.unwrap();
    assert_eq!(
        blibli.title(),
        "Samsung Galaxy S24 FE 8/256GB Garansi Resmi SEIN"
    );
    assert_eq!(blibli.price(), Idr::from_rupiah(8_999_000));
    assert_eq!(blibli.original_price(), idr(9_999_000));
    assert_eq!(blibli.seller(), "Samsung Official Store");
    assert_eq!(blibli.location(), Some("Kota Jakarta Selatan"));
    assert_eq!(blibli.review_count(), Some(94));
    assert_eq!(blibli.sold(), Some(310));
    assert_eq!(blibli.stock(), Some(18));
    assert_eq!(blibli.images().len(), 1);
    assert_eq!(
        blibli.url().as_str(),
        "https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234"
    );
}

#[tokio::test]
async fn missing_product_and_empty_agent_fail_offline() {
    let catalog = catalog();
    let missing = [
        (Marketplace::Tokopedia, "some-shop/some-product"),
        (Marketplace::Shopee, "1.2"),
        (Marketplace::Blibli, "missing"),
    ];
    for (marketplace, id) in missing {
        let product_id = ProductId::try_new(marketplace, id).unwrap();
        let err = catalog.product(&product_id).await.unwrap_err();
        assert!(
            matches!(
                err,
                ScrapeError::NotFound {
                    marketplace: found,
                    ref id,
                } if found == marketplace && id == product_id.as_str()
            ),
            "{marketplace}"
        );
    }

    assert!(matches!(
        Config::fixture("  ", Duration::from_millis(1)),
        Err(ScrapeError::EmptyUserAgent)
    ));
    assert!(matches!(
        Config::live("  ", Duration::from_millis(1)),
        Err(ScrapeError::EmptyUserAgent)
    ));
}

/// Hits the real site. Run with `cargo test -- --ignored`.
#[tokio::test]
#[ignore = "needs network access to tokopedia.com"]
async fn live_tokopedia_search_then_product_agree() {
    const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    let catalog = Catalog::new(Config::live(BROWSER, Duration::from_secs(1)).unwrap());

    let cheapest_first = search("keyboard")
        .limit(limit(5))
        .sort(Sort::PriceAsc)
        .price_range(idr(100_000), idr(500_000))
        .unwrap();
    let hits = catalog
        .search(Marketplace::Tokopedia, &cheapest_first)
        .await
        .unwrap();
    // Tokopedia matches the range against the pre-discount price. Rows whose selling
    // price falls outside are dropped here, so the page may be shorter than the limit.
    assert!((1..=5).contains(&hits.len()), "{}", hits.len());
    let prices: Vec<u64> = hits.iter().map(|hit| hit.price().rupiah()).collect();
    assert!(prices.is_sorted(), "{prices:?}");
    assert!(
        prices
            .iter()
            .all(|price| (100_000..=500_000).contains(price)),
        "{prices:?}"
    );
    assert!(hits.iter().all(|hit| hit.seller().is_some()));

    let product = catalog.product(hits[0].id()).await.unwrap();
    assert_eq!(product.id(), hits[0].id());
    assert_eq!(product.url(), hits[0].url());
    assert!(product.price().rupiah() > 0);
    assert!(!product.images().is_empty());
}
