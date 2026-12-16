# Design

How `scrape-commerce` is put together, and why. For how to use it, read the [README](../README.md).

## The shape

```text
CLI (main.rs, output.rs)
      │  parses arguments, prints results, picks exit codes
      ▼
Catalog (catalog.rs)                       public API
      │  search · search_many · product
      ├──► Adapter, one per shop (marketplace/)
      │      builds a request, parses an answer, never sends anything
      └──► Pipeline (transport.rs)
             rate limit · retries · the only code that opens a connection
```

A search is three steps: the shop's adapter builds an `HttpRequest`, the pipeline turns it into bytes, and the adapter parses the bytes into `SearchHit`s. Adapters are synchronous and do no I/O, so every parser is tested against bytes on disk.

## Types

Values that are easy to mix up each get a type, so the compiler catches the mix-up.

| Type | Holds | Checked when built |
| --- | --- | --- |
| `Marketplace` | Tokopedia, Shopee, or Blibli | parsed from a slug |
| `ProductId` | a marketplace and that shop's id | format per shop, see below |
| `Query` | search text | not empty |
| `Limit` | results per shop | 1 to 100 |
| `Page` | result page | 1 to 500 |
| `Sort` | relevance, price ascending, price descending | parsed from a slug |
| `Idr` | a whole rupiah amount | |
| `Search` | query, limit, page, sort, price range | min price not above max |

`ProductId` carries its marketplace, so `Catalog::product` needs one argument and cannot be asked for a Blibli id on Tokopedia.

- **Tokopedia:** `<shop>/<product-slug>`, lowercased. The public page is addressed by that path. Tokopedia's product GraphQL endpoint takes a numeric id but drops requests from this client; the page does not.
- **Shopee:** `<shop_id>.<item_id>`, both non-zero integers.
- **Blibli:** the SKU.

`SearchHit` and `Product` have a fixed set of fields. A field the shop did not send is `None`, never missing, so JSON keys and CSV columns do not change from row to row. Setters normalise what shops send: an empty seller becomes `None`, a rating of 0 means "no reviews" and becomes `None`, and a struck-through price is kept only when it is above the selling price.

## Marketplaces

Each shop is a module under `src/marketplace/` implementing the crate-private `Adapter` trait. The list of shops lives in one macro call in `marketplace/mod.rs`, which defines the enum, `Marketplace::ALL`, and the slugs. `build` is an exhaustive match, so a new shop does not compile until it is registered.

Adapters answer one more question: which HTTP status on a product request means "no such product". Only Tokopedia names any (404 and 410, both seen on its product page). A 404 from a Shopee or Blibli API path stays an `HttpStatus` error, because it may mean the endpoint moved.

### Tokopedia

Search is the `SearchProductV5Query` GraphQL post. Page, order, and price range are sent as Tokopedia's own parameters.

A product is read from its page. The page assigns one JSON object to `window.__cache`, an Apollo-style store whose entries point at each other. The adapter decodes that object and follows the references. The product content is picked by its type name, not by position, because the store also holds bundles and recommendations that look similar.

### Shopee

Shopee has two paths:

- **Web API.** Used when no credentials are set. Shopee answers HTTP 403 to clients that do not carry its signed anti-bot headers, and this crate does not forge them. The path is kept because a caller's own session may be accepted.
- **Affiliate Open API.** Used when `Config::with_shopee_affiliate` is given an app id and secret. Each request is signed with SHA-256 over app id, timestamp, body, and secret. The API reports failures inside an HTTP 200 body, so the adapter maps its error codes: rate limiting becomes `RateLimited`, anything else becomes `Api`.

### Blibli

Blibli's JSON API sits behind a Cloudflare managed challenge. Requests are sent as built; a 403 is reported as `Blocked`.

## Transport

`Pipeline` owns the HTTP client. In fixture mode it returns the adapter's compiled-in sample bytes and opens no connection. In live mode it:

1. waits on that shop's rate limiter. Each shop has its own slot, so waiting for Tokopedia does not delay Blibli;
2. sends the request, with the caller's cookies for that shop if any;
3. classifies the status: 429 is `RateLimited`, 403 and 503 are `Blocked`, other failures are `HttpStatus`;
4. parses the answer inside the retry loop, because Shopee's official API reports a rate limit in the body of an HTTP 200;
5. retries after a rate limit, a 500, 502 or 504, or a dropped connection, with a doubling delay capped at 30 seconds. The request is built again for each attempt, since a signed request carries its own timestamp. A block or a timeout is final: the shop has already decided, and sending again only adds load. A rate limit whose `Retry-After` is longer than 30 seconds is final too.

After the adapter parses the answer, `Catalog::search` applies the price range and the sort order itself. Where a shop is not asked to do so (Blibli for both, Shopee's official API for the price range), this reaches only the page the shop sent; `Catalog::left_to_the_page` reports that, and the CLI prints a note. Shops do not agree on what a price filter matches (Tokopedia matches the pre-discount price), and not every shop's sort parameter is known, so the result is checked here and can be shorter than the limit.

## Credentials

- **Cookies** (`Config::with_cookies`) are the caller's own browser session. They are stored per shop and sent only to that shop. From a `cookies.txt` export only unexpired rows for the shop's own domain are kept.
- **Shopee app secret** is used to sign requests and is never sent. The CLI reads it from the environment only.

There is no username and password login. Shopee and Blibli gate that with a captcha or OTP, and this crate does not solve those.

## Command line

`main.rs` owns everything that is about a terminal: argument parsing, hints, exit codes, and the default user agent. Library errors state what happened; the CLI adds a `hint:` only when it applies to the flags that were passed.

Live mode defaults to a browser user agent because Tokopedia drops anything else. The library has no default: `Config::live` takes the agent from its caller.

`output.rs` renders from the serialised JSON value with an explicit column list. A test fails if a field is added to the model without a column.

## What was decided against

- **A public adapter trait or a generic `Catalog`.** Callers would have to name adapter types. They see `Catalog` only.
- **`async-trait`.** Adapters are synchronous. Only `Catalog` and `Pipeline` are async.
- **One rate limiter for every shop.** A wait for one shop would stall the others.
- **One JSON schema for every shop.** Tokopedia sends price labels such as `Rp12.500`, Shopee's web API sends rupiah times 100 000, and Blibli sends relative URLs. Each adapter reads its own payload.
- **`Deserialize` on the domain types.** A derived decode would skip the checks in the constructors.
- **An HTML parser dependency.** The one page read here carries its data as JSON, so the adapter finds that object and parses JSON.
- **Solving challenges, forging anti-bot headers, or imitating a browser's TLS fingerprint.** A block is reported, not worked around.
- **Variants.** A product is one row. Per-variant prices and stock are not modelled.

## History

The first version was chosen from three competing designs. The notes from that comparison are in [history/](history/).
