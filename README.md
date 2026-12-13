# scrape-commerce

Pure Rust CLI and library for public product search and lookup on Tokopedia, Shopee, and Blibli.

## Status

| Marketplace | Offline fixtures | `--live` |
| --- | --- | --- |
| Tokopedia | search, product | search, product (needs a browser-like `--user-agent`) |
| Shopee | search, product | request is sent; Shopee answers HTTP 403 to clients without its signed anti-bot headers |
| Blibli | search, product | request is sent; Cloudflare answers HTTP 403 with a managed challenge |

This tool does not solve challenges or forge anti-bot tokens. A blocked request exits 1 with `<shop> blocked the request with HTTP 403 (bot challenge)`.

The Tokopedia fixtures are trimmed captures of real responses. The Shopee and Blibli fixtures follow the documented shape of their JSON APIs and have not been checked against a live response.

## Build

```bash
cargo build --release
cargo test                 # offline
cargo test -- --ignored    # also hits tokopedia.com
```

## Usage

The default mode reads compiled fixtures and never opens a socket. JSON always goes to stdout. `--pretty` adds a table on stderr.

```bash
scrape-commerce search --marketplace tokopedia --query keyboard --limit 2
scrape-commerce product --marketplace blibli --id 'ps--SAM-60045-01234' --pretty
```

`--live` sends real requests, spaced by `--rate-limit-ms` (default 1000) per marketplace.

```bash
UA='Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
scrape-commerce --live --user-agent "$UA" search --marketplace tokopedia --query 'kopi arabika' --limit 5 --pretty
scrape-commerce --live --user-agent "$UA" product --marketplace tokopedia --id 'shop-name/product-slug'
```

Tokopedia silently drops requests whose user agent is not a browser, so the default `scrape-commerce/0.1` agent times out after 20 seconds there.

### Product ids

| Marketplace | Id | Example |
| --- | --- | --- |
| Tokopedia | `<shop>/<product-slug>`, the path of the product page | `clover-gaming/sades-ryunix-fo104-...` |
| Shopee | `<shop_id>.<item_id>` | `123456.987654321` |
| Blibli | product SKU | `ps--SAM-60045-01234` |

Every search hit carries the id that `product` accepts.

### Exit codes

`0` success, `1` scrape failure (not found, blocked, rate limited, timeout, parse error), `2` bad arguments.

## Library

Callers build a `Config` (`Config::fixture` or `Config::live`), then a `Catalog`, then call `search` or `product`. Failures are `ScrapeError`. See [RATIONALE.md](RATIONALE.md) for the type model and rejected alternatives.
