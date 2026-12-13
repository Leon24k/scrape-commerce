use std::str::FromStr;
use std::time::Duration;

use crate::domain::Limit;
use crate::http::{HttpMethod, HttpResponse, classify};
use crate::marketplace::Adapter;
use crate::marketplace::blibli::Blibli;
use crate::marketplace::shopee::Shopee;
use crate::marketplace::tokopedia::Tokopedia;
use crate::transport::RateLimiter;
use crate::{Catalog, Config, Idr, Marketplace, ProductId, Query, ScrapeError};

const AGENT: &str = "scrape-commerce/test";
const TOKOPEDIA_ID: &str = "clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";
const TOKOPEDIA_URL: &str = "https://www.tokopedia.com/clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";

fn catalog(rate_ms: u64) -> Catalog {
    Catalog::new(Config::fixture(AGENT, Duration::from_millis(rate_ms)).unwrap())
}

fn limit(value: u16) -> Limit {
    Limit::new(value).unwrap()
}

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
    assert_eq!(
        Marketplace::from_str("SHOPEE").unwrap(),
        Marketplace::Shopee
    );
    assert!(matches!(
        Marketplace::from_str("amazon"),
        Err(ScrapeError::InvalidMarketplace(_))
    ));
}

#[test]
fn limit_rejects_values_outside_1_to_100() {
    assert_eq!(Limit::new(1).unwrap().get(), 1);
    assert_eq!(Limit::new(100).unwrap().get(), 100);
    assert!(matches!(Limit::new(0), Err(ScrapeError::InvalidLimit(0))));
    assert!(matches!(
        Limit::new(101),
        Err(ScrapeError::InvalidLimit(101))
    ));
}

#[test]
fn product_ids_follow_each_shop() {
    assert!(ProductId::try_new(Marketplace::Shopee, "123456.987654321").is_ok());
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
    assert!(matches!(Query::try_new("  "), Err(ScrapeError::EmptyQuery)));
}

#[test]
fn http_status_maps_onto_scrape_errors() {
    let body = classify(Marketplace::Tokopedia, HttpResponse::ok(b"{}".to_vec())).unwrap();
    assert_eq!(body, b"{}".to_vec());

    let empty = classify(
        Marketplace::Tokopedia,
        HttpResponse {
            status: 204,
            retry_after_secs: None,
            body: Vec::new(),
        },
    )
    .unwrap();
    assert!(empty.is_empty());

    let limited = classify(
        Marketplace::Shopee,
        HttpResponse {
            status: 429,
            retry_after_secs: Some(30),
            body: Vec::new(),
        },
    )
    .unwrap_err();
    assert!(matches!(
        limited,
        ScrapeError::RateLimited {
            marketplace: Marketplace::Shopee,
            retry_after: Some(after),
        } if after == Duration::from_secs(30)
    ));

    for status in [403_u16, 503] {
        let blocked = classify(
            Marketplace::Blibli,
            HttpResponse {
                status,
                retry_after_secs: None,
                body: Vec::new(),
            },
        )
        .unwrap_err();
        assert!(matches!(
            blocked,
            ScrapeError::Blocked {
                marketplace: Marketplace::Blibli,
                status: got,
            } if got == status
        ));
    }

    let other = classify(
        Marketplace::Tokopedia,
        HttpResponse {
            status: 500,
            retry_after_secs: None,
            body: Vec::new(),
        },
    )
    .unwrap_err();
    assert!(matches!(
        other,
        ScrapeError::HttpStatus {
            marketplace: Marketplace::Tokopedia,
            status: 500,
        }
    ));
}

#[test]
fn search_requests_follow_each_shop() {
    let query = Query::try_new("kopi arabika").unwrap();
    let rows = limit(5);

    let tokopedia = Tokopedia.build_search(&query, rows).unwrap();
    assert_eq!(tokopedia.method, HttpMethod::Post);
    assert_eq!(
        tokopedia.url.as_str(),
        "https://gql.tokopedia.com/graphql/SearchProductV5Query"
    );
    assert!(
        tokopedia
            .headers
            .iter()
            .any(|(name, value)| { name == "content-type" && value == "application/json" })
    );
    let payload: serde_json::Value =
        serde_json::from_slice(tokopedia.body.as_ref().unwrap()).unwrap();
    assert_eq!(payload["operationName"], "SearchProductV5Query");
    let params = payload["variables"]["params"].as_str().unwrap();
    assert!(params.contains("kopi"), "{params}");
    assert!(params.contains("rows=5"), "{params}");

    let shopee = Shopee
        .build_search(&Query::try_new("laptop").unwrap(), limit(10))
        .unwrap();
    assert_eq!(shopee.method, HttpMethod::Get);
    assert!(
        shopee
            .url
            .as_str()
            .starts_with("https://shopee.co.id/api/v4/search/search_items?")
    );
    let shopee_query = shopee.url.query().unwrap();
    assert!(shopee_query.contains("keyword=laptop"), "{shopee_query}");
    assert!(shopee_query.contains("limit=10"), "{shopee_query}");

    let blibli = Blibli
        .build_search(&Query::try_new("laptop").unwrap(), limit(10))
        .unwrap();
    assert_eq!(blibli.method, HttpMethod::Get);
    assert!(
        blibli
            .url
            .as_str()
            .starts_with("https://www.blibli.com/backend/search/products?")
    );
    let blibli_query = blibli.url.query().unwrap();
    assert!(blibli_query.contains("searchTerm=laptop"), "{blibli_query}");
    assert!(blibli_query.contains("itemPerPage=10"), "{blibli_query}");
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
    let request = Shopee.build_product(&shopee).unwrap();
    let query = request.url.query().unwrap();
    assert!(query.contains("shop_id=123456"), "{query}");
    assert!(query.contains("item_id=987654321"), "{query}");

    let blibli = ProductId::try_new(Marketplace::Blibli, "ps--SAM-60045-01234").unwrap();
    let request = Blibli.build_product(&blibli).unwrap();
    assert_eq!(
        request.url.as_str(),
        "https://www.blibli.com/backend/product-detail/products/ps--SAM-60045-01234/_summary"
    );
}

#[test]
fn malformed_search_json_is_a_parse_error() {
    let rows = limit(5);
    let cases: [(&dyn Adapter, Marketplace); 3] = [
        (&Tokopedia, Marketplace::Tokopedia),
        (&Shopee, Marketplace::Shopee),
        (&Blibli, Marketplace::Blibli),
    ];
    for (adapter, marketplace) in cases {
        let err = adapter.parse_search(b"{not json", rows).unwrap_err();
        assert!(
            matches!(
                err,
                ScrapeError::Parse {
                    marketplace: found,
                    operation: "search",
                    ..
                } if found == marketplace
            ),
            "{marketplace}"
        );
    }
}

#[test]
fn tokopedia_search_accepts_a_rupiah_label_and_drops_tracking_params() {
    let body = br#"{
        "data": {
            "searchProductV5": {
                "data": {
                    "products": [{
                        "id": 42,
                        "name": "Label Only",
                        "price": { "text": "Rp12.500", "number": 0 },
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
    let hits = Tokopedia.parse_search(body, limit(5)).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id().as_str(), "shop/label-only");
    assert_eq!(hits[0].price(), Idr::from_rupiah(12_500));
    assert_eq!(
        hits[0].url().as_str(),
        "https://www.tokopedia.com/shop/label-only"
    );
}

#[test]
fn tokopedia_search_rejects_an_empty_title() {
    let body = br#"{
        "data": {
            "searchProductV5": {
                "data": {
                    "products": [{
                        "id": 7,
                        "name": "  ",
                        "price": { "text": "Rp1.000", "number": 1000 },
                        "url": "https://www.tokopedia.com/shop/blank"
                    }]
                }
            }
        }
    }"#;
    let err = Tokopedia.parse_search(body, limit(5)).unwrap_err();
    assert!(matches!(
        err,
        ScrapeError::Parse {
            marketplace: Marketplace::Tokopedia,
            operation: "search",
            ..
        }
    ));
}

#[test]
fn tokopedia_product_page_reads_inline_prices_and_rejects_pages_without_data() {
    let page = br#"<html><script>window.__cache={
        "pdpBasicInfo9": {"shopName": "Kopi Kita", "url": "https://www.tokopedia.com/kopi-kita/arabika-gayo-250g"},
        "a-bundle": {"name": "Bundle Hemat", "price": {"value": 1}, "__typename": "pdpDataBundle"},
        "content": {"name": "Arabika Gayo 250g", "price": {"value": 85000}, "__typename": "pdpDataProductContent"}
    };</script></html>"#;
    let product = Tokopedia.parse_product(page).unwrap();
    assert_eq!(product.id().as_str(), "kopi-kita/arabika-gayo-250g");
    assert_eq!(product.title(), "Arabika Gayo 250g");
    assert_eq!(product.price(), Idr::from_rupiah(85_000));
    assert_eq!(product.seller(), "Kopi Kita");
    assert!(Tokopedia.product_is_missing(410));
    assert!(!Shopee.product_is_missing(404));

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

#[tokio::test]
async fn fixture_search_returns_each_shop_snapshot_up_to_the_limit() {
    let catalog = catalog(1000);
    let query = Query::try_new("not-in-titles").unwrap();

    let tokopedia = catalog
        .search(Marketplace::Tokopedia, &query, limit(10))
        .await
        .unwrap();
    assert_eq!(tokopedia.len(), 3);
    assert!(!tokopedia[0].title().contains("not-in-titles"));
    assert_eq!(tokopedia[0].id().as_str(), TOKOPEDIA_ID);
    assert_eq!(
        tokopedia[0].title(),
        "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104"
    );
    assert_eq!(tokopedia[0].price(), Idr::from_rupiah(575_000));
    assert_eq!(tokopedia[0].url().as_str(), TOKOPEDIA_URL);
    assert_eq!(tokopedia[1].price(), Idr::from_rupiah(319_500));
    assert!(tokopedia[2].id().as_str().starts_with("winskamera/"));
    assert_eq!(
        serde_json::to_value(&tokopedia[0]).unwrap(),
        serde_json::json!({
            "marketplace": "tokopedia",
            "id": TOKOPEDIA_ID,
            "title": "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104",
            "price_idr": 575_000,
            "url": TOKOPEDIA_URL,
        })
    );

    let first = catalog
        .search(Marketplace::Tokopedia, &query, limit(1))
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].id().as_str(), TOKOPEDIA_ID);

    let shopee = catalog
        .search(Marketplace::Shopee, &query, limit(10))
        .await
        .unwrap();
    assert_eq!(shopee.len(), 2);
    assert_eq!(shopee[0].id().marketplace(), Marketplace::Shopee);
    assert_eq!(shopee[0].id().as_str(), "123456.987654321");
    assert_eq!(
        shopee[0].title(),
        "Logitech MX Master 3S Wireless Performance Mouse"
    );
    assert_eq!(shopee[0].price(), Idr::from_rupiah(1_499_000));
    assert_eq!(
        shopee[0].url().as_str(),
        "https://shopee.co.id/product/123456/987654321"
    );
    assert_eq!(shopee[1].id().as_str(), "778899.112233445");
    assert_eq!(shopee[1].price(), Idr::from_rupiah(549_000));

    let blibli = catalog
        .search(Marketplace::Blibli, &query, limit(10))
        .await
        .unwrap();
    assert_eq!(blibli.len(), 2);
    assert_eq!(blibli[0].id().as_str(), "ps--SAM-60045-01234");
    assert_eq!(blibli[0].price(), Idr::from_rupiah(8_999_000));
    assert_eq!(
        blibli[0].url().as_str(),
        "https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234"
    );
    assert_eq!(blibli[1].id().as_str(), "ps--ANR-70012-09911");
    assert_eq!(blibli[1].price(), Idr::from_rupiah(499_000));
    assert_eq!(
        blibli[1].url().as_str(),
        "https://www.blibli.com/p/anker-nano-ii-65w-gan/ps--ANR-70012-09911"
    );
}

#[tokio::test]
async fn fixture_product_returns_each_shop_snapshot() {
    let catalog = catalog(1000);
    let expected = [
        (
            Marketplace::Tokopedia,
            TOKOPEDIA_ID,
            "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104 - Blue Switch",
            575_000_u64,
            TOKOPEDIA_URL,
            "Clover Gaming Indonesia",
        ),
        (
            Marketplace::Shopee,
            "123456.987654321",
            "Logitech MX Master 3S Wireless Performance Mouse",
            1_499_000,
            "https://shopee.co.id/product/123456/987654321",
            "Logitech Official Shop",
        ),
        (
            Marketplace::Blibli,
            "ps--SAM-60045-01234",
            "Samsung Galaxy S24 FE 8/256GB Garansi Resmi SEIN",
            8_999_000,
            "https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234",
            "Samsung Official Store",
        ),
    ];

    for (marketplace, id, title, price, url, seller) in expected {
        let product_id = ProductId::try_new(marketplace, id).unwrap();
        let product = catalog.product(&product_id).await.unwrap();
        assert_eq!(product.id(), &product_id);
        assert_eq!(product.title(), title);
        assert_eq!(product.price(), Idr::from_rupiah(price));
        assert_eq!(product.url().as_str(), url);
        assert_eq!(product.seller(), seller);
    }

    let id = ProductId::try_new(Marketplace::Tokopedia, TOKOPEDIA_ID).unwrap();
    let product = catalog.product(&id).await.unwrap();
    assert_eq!(
        serde_json::to_value(&product).unwrap(),
        serde_json::json!({
            "marketplace": "tokopedia",
            "id": TOKOPEDIA_ID,
            "title": "Sades Ryunix FO104 / FO-104 Mechanical Gaming Keyboard Fullsize FO 104 - Blue Switch",
            "price_idr": 575_000,
            "url": TOKOPEDIA_URL,
            "seller": "Clover Gaming Indonesia",
        })
    );
}

#[tokio::test]
async fn missing_product_and_empty_agent_fail_offline() {
    let offline = catalog(1000);
    let missing = [
        (Marketplace::Tokopedia, "some-shop/some-product"),
        (Marketplace::Shopee, "1.2"),
        (Marketplace::Blibli, "missing"),
    ];
    for (marketplace, id) in missing {
        let product_id = ProductId::try_new(marketplace, id).unwrap();
        let err = offline.product(&product_id).await.unwrap_err();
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
#[test]
fn cookies_come_from_a_header_line_or_a_browser_export() {
    let config = || Config::live(AGENT, Duration::from_millis(1)).unwrap();
    let sent = |marketplace: Marketplace, raw: &str| {
        let config = config().with_cookies(marketplace, raw).unwrap();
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
                config().with_cookies(Marketplace::Tokopedia, raw),
                Err(ScrapeError::NoCookies {
                    marketplace: Marketplace::Tokopedia
                })
            ),
            "{raw:?}"
        );
    }
    assert!(matches!(
        config().with_cookies(Marketplace::Shopee, "a=b\u{7f}"),
        Err(ScrapeError::InvalidCookies {
            marketplace: Marketplace::Shopee,
            ..
        })
    ));
}

#[tokio::test]
async fn live_requests_carry_the_session_cookies_and_report_a_block() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        let mut chunk = [0_u8; 1024];
        while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = socket.read(&mut chunk).await.unwrap();
            seen.extend_from_slice(&chunk[..read]);
        }
        socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        String::from_utf8(seen).unwrap().to_ascii_lowercase()
    });

    let config = Config::live(AGENT, Duration::from_millis(1))
        .unwrap()
        .with_cookies(Marketplace::Shopee, "SPC_EC=abc; csrftoken=t")
        .unwrap();
    let request = crate::http::HttpRequest::get(url::Url::parse(&url).unwrap());
    let cookies = config.cookies.get(&Marketplace::Shopee).cloned();
    let response = crate::transport::send(&config.client, Marketplace::Shopee, request, cookies)
        .await
        .unwrap();
    assert!(matches!(
        classify(Marketplace::Shopee, response),
        Err(ScrapeError::Blocked { status: 403, .. })
    ));

    let head = server.await.unwrap();
    assert!(head.contains("cookie: spc_ec=abc; csrftoken=t"), "{head}");
    assert!(head.contains("user-agent: scrape-commerce/test"), "{head}");
}

/// Hits the real site. Run with `cargo test -- --ignored`.
#[tokio::test]
#[ignore = "needs network access to tokopedia.com"]
async fn live_tokopedia_search_then_product_agree() {
    const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    let catalog = Catalog::new(Config::live(BROWSER, Duration::from_secs(1)).unwrap());
    let hits = catalog
        .search(
            Marketplace::Tokopedia,
            &Query::try_new("keyboard").unwrap(),
            limit(3),
        )
        .await
        .unwrap();
    assert_eq!(hits.len(), 3);
    let product = catalog.product(hits[0].id()).await.unwrap();
    assert_eq!(product.id(), hits[0].id());
    assert_eq!(product.url(), hits[0].url());
    assert!(product.price().rupiah() > 0);
}
