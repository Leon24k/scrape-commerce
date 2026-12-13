# Rationale

`Catalog` searches and fetches products. The CLI parses arguments, calls `Catalog`, writes JSON to stdout, and writes a table to stderr when `--pretty` is set. The default reads compiled fixtures. `--live` is required before a network fetch.

## Types

`Marketplace` is an enum with Tokopedia, Shopee, and Blibli. `ProductId` holds a `Marketplace` and that shop's id. A Tokopedia id is `<shop>/<product-slug>`, lowercased, the path of the product page, because the public page is addressed by that path and not by the numeric id. A Shopee id is `<shop_id>.<item_id>`, and both parts are non-zero integers. `Query` holds the search text. `Limit` is a whole number from 1 to 100. `Idr` holds a whole rupiah amount. `SearchHit` is a search row. `Product` is a detail row and includes the seller. `SearchHit` and `Product` store the page address as `url::Url`.

`Catalog::product` takes a `ProductId` and routes on the marketplace stored in that id. `Catalog::search` takes a `Marketplace`, a `Query`, and a `Limit`.

`Config::fixture` and `Config::live` choose the transport. Both reject an empty user agent before they return.

## Registry

Each shop is a module under `src/marketplace/`. The module builds an HTTP request and parses response bytes. It does not send the request. Shop names live in one list in `src/marketplace/mod.rs`. That list defines the enum, `Marketplace::ALL`, and the slug strings. `FromStr` reads `ALL`, so the CLI accepts those slugs. `build` in the same file is an exhaustive match and the only adapter registration. `search` and `product` look up the map.

A new shop is one new module and one edit to `src/marketplace/mod.rs`. The name-list line creates the enum variant. The compiler then rejects `build` until the arm exists. The rate-limit map is built from `Marketplace::ALL`, so the new shop gets its own slot from that same list.

## Transport

Fixture mode reads the shop module's compiled payload, marks it HTTP 200, and parses it. The query is written onto the request a live call would send. The parsed rows are that vendor payload, cut to `Limit`.

Live mode waits on that shop's limiter, sends the request, and hands the status, `Retry-After`, and body to `classify`. A timeout becomes `Timeout`. Any other transport failure becomes `Network`. The first call for a shop does not wait. A later call for the same shop waits for `--rate-limit-ms`. Each shop stores its own next-allowed time. The wait table is a `HashMap` keyed from `Marketplace::ALL`.

`classify` reads the status line. HTTP 429 becomes `RateLimited`. HTTP 403 and 503 become `Blocked`. Any other non-success status becomes `HttpStatus`. Each adapter says which statuses on a product request mean the product does not exist, and `Catalog::product` turns those into `NotFound`. Only Tokopedia names any (404 and 410, seen on its product page); a 404 from a Shopee or Blibli API path stays `HttpStatus`, because it may mean the endpoint moved. This crate does not solve a challenge page or forge anti-bot headers. Shopee and Blibli answer 403 to it today, and that is reported as `Blocked`.

`Config::with_cookies` attaches the caller's own browser session to one shop. The transport adds it as the `Cookie` header on live requests to that shop only. It accepts the header text or a `cookies.txt` export, and from an export it keeps the rows for that shop's domain. A password login was rejected: Shopee and Blibli gate it with a captcha or OTP, and this crate does not solve those.

Tokopedia search is the `SearchProductV5Query` GraphQL post. Tokopedia product reads the product page and decodes the JSON object the page assigns to `window.__cache`. The product GraphQL endpoint drops requests from this client, and the page does not.

The HTTP client is reqwest on rustls. It is built for fixture mode and for live mode, so a bad user agent fails before a fetch.

## Rejected alternatives

Shop matches inside `search` and `product` were rejected. A fourth shop would edit every method. Those methods only look up the registry.

A phantom `ProductId<Shop>` and a generic `product` method were rejected. The CLI chooses the shop from a string at runtime, so the generic still needs a runtime match. `ProductId` stores the enum. `product` stays one method.

A split between `ProductId` and a second key type was rejected. Callers would have to keep the two values together. One id carries the shop.

Bare strings and integers on `Catalog` were rejected. The marketplace, the query, the product id, the limit, and the price could be passed in the wrong argument. The enum and the newtypes make those mixes a compile error.

`Deserialize` on `ProductId`, `Query`, `Limit`, and `Idr` was rejected. A derived decode would skip the checks in the constructors.

A second marketplace enum for clap was rejected. The two enums would diverge. Clap calls `Marketplace::from_str`.

A public adapter trait and a generic public `Catalog` were rejected. Callers would name adapter types to search and fetch. The trait stays `pub(crate)`. Callers see `Catalog`.

`async-trait` was rejected. Adapters are synchronous. They build a request and parse bytes. `Catalog` is the async caller, and it owns the transport.

One rate-limit mutex for every shop was rejected. A wait for Tokopedia would delay Shopee. Each shop has its own slot in the map.

A fixed array of three mutexes was rejected. The length would drift from `Marketplace::ALL`. The map is built from that list.

A shared JSON schema for every shop was rejected. Tokopedia search is a GraphQL post and can send a price as text such as `Rp12.500`. Shopee sends fixed-point rupiah, at `100_000` units per rupiah. Blibli sends a relative URL. Each shop parses its own payload.

Ratings, image lists, and variants were left out of `SearchHit` and `Product`. Those values are not part of the public rows. Shopee page URLs are built from the shop id and the item id.

A currency code next to `Idr` was rejected. Prices here are rupiah. `Idr` is the money type. Sen is omitted because these payloads are whole rupiah.

Blocking HTTP, a subprocess scraper, and an HTML parser dependency were rejected. The client is async reqwest with rustls. The one HTML page read here carries its data as a JSON object, so the parser finds that object and reads JSON. The tests run offline, and one ignored test hits Tokopedia.

A browser user agent as the default was rejected. The default names this tool. A caller who needs Tokopedia live passes `--user-agent`.

## Public API

Callers construct a `Config`, then a `Catalog`, then call `search` or `product`. Domain values are `Marketplace`, `ProductId`, `Query`, `Limit`, `Idr`, `SearchHit`, and `Product`. Failures are `ScrapeError`.
