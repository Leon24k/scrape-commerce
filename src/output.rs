//! Turns search hits and products into the text the CLI prints.

use clap::ValueEnum;
use scrape_commerce::{Product, SearchHit};
use serde_json::Value;

/// Column order for a search hit in CSV output.
pub const HIT_COLUMNS: &[&str] = &[
    "marketplace",
    "id",
    "title",
    "price_idr",
    "original_price_idr",
    "rating",
    "sold",
    "seller",
    "location",
    "url",
    "image",
];

/// Column order for a product in CSV and table output.
pub const PRODUCT_COLUMNS: &[&str] = &[
    "marketplace",
    "id",
    "title",
    "price_idr",
    "original_price_idr",
    "rating",
    "review_count",
    "sold",
    "stock",
    "seller",
    "location",
    "category",
    "url",
    "images",
    "description",
];

const TITLE_WIDTH: usize = 40;
const SELLER_WIDTH: usize = 22;
const DESCRIPTION_WIDTH: usize = 160;
const URL_WIDTH: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// One JSON document.
    Json,
    /// One JSON object per line.
    Jsonl,
    /// Comma-separated values with a header row.
    Csv,
    /// Aligned columns for reading in a terminal.
    Table,
}

pub fn hits(hits: &[SearchHit], format: Format) -> Result<String, serde_json::Error> {
    Ok(match format {
        Format::Json => serde_json::to_string(hits)?,
        Format::Jsonl => lines(hits.iter().map(serde_json::to_string))?,
        Format::Csv => csv(HIT_COLUMNS, hits.iter().map(serde_json::to_value))?,
        Format::Table => hit_table(hits),
    })
}

pub fn product(product: &Product, format: Format) -> Result<String, serde_json::Error> {
    Ok(match format {
        Format::Json | Format::Jsonl => serde_json::to_string(product)?,
        Format::Csv => csv(PRODUCT_COLUMNS, [serde_json::to_value(product)])?,
        Format::Table => product_table(&serde_json::to_value(product)?),
    })
}

fn lines(
    rows: impl Iterator<Item = Result<String, serde_json::Error>>,
) -> Result<String, serde_json::Error> {
    Ok(rows.collect::<Result<Vec<_>, _>>()?.join("\n"))
}

fn csv(
    columns: &[&str],
    rows: impl IntoIterator<Item = Result<Value, serde_json::Error>>,
) -> Result<String, serde_json::Error> {
    let mut out = vec![columns.join(",")];
    for row in rows {
        let row = row?;
        let cells: Vec<String> = columns
            .iter()
            .map(|column| {
                let value = &row[*column];
                let text = cell_text(value);
                // Numbers are the tool's own; text is whatever a seller typed.
                if value.is_number() {
                    text
                } else {
                    csv_cell(&plain_text(text))
                }
            })
            .collect();
        out.push(cells.join(","));
    }
    Ok(out.join("\n"))
}

/// A spreadsheet runs a cell that starts with one of these as a formula. A
/// leading apostrophe makes it show the text instead.
fn plain_text(text: String) -> String {
    if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text
    }
}

fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A JSON value as plain text: nothing for null, and list items separated by spaces.
fn cell_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(cell_text).collect::<Vec<_>>().join(" "),
        other => other.to_string(),
    }
}

fn hit_table(hits: &[SearchHit]) -> String {
    let header = [
        "marketplace",
        "title",
        "price",
        "rating",
        "sold",
        "seller",
        "location",
    ]
    .map(str::to_owned)
    .to_vec();
    let rows = hits.iter().map(|hit| {
        vec![
            hit.id().marketplace().to_string(),
            clip(hit.title(), TITLE_WIDTH),
            rupiah(hit.price().rupiah()),
            hit.rating().map(stars).unwrap_or_default(),
            hit.sold().map(|sold| sold.to_string()).unwrap_or_default(),
            clip(hit.seller().unwrap_or_default(), SELLER_WIDTH),
            hit.location().unwrap_or_default().to_owned(),
        ]
    });
    align(std::iter::once(header).chain(rows).collect())
}

fn product_table(product: &Value) -> String {
    let rows = PRODUCT_COLUMNS
        .iter()
        .filter(|column| !product[**column].is_null())
        .map(|column| {
            let value = &product[*column];
            let text = match *column {
                "price_idr" | "original_price_idr" => rupiah(value.as_u64().unwrap_or_default()),
                "images" => match value.as_array().map(Vec::as_slice) {
                    Some([first, rest @ ..]) if !rest.is_empty() => {
                        let first = clip(&cell_text(first), URL_WIDTH);
                        format!("{first} (+{} more)", rest.len())
                    }
                    _ => cell_text(value),
                },
                "description" => clip(&one_line(&cell_text(value)), DESCRIPTION_WIDTH),
                _ => cell_text(value),
            };
            vec![(*column).to_owned(), text]
        })
        .filter(|row| !row[1].is_empty())
        .collect();
    align(rows)
}

/// A review score with one decimal, or two when the second one says something.
fn stars(score: f64) -> String {
    let text = format!("{score:.2}");
    text.strip_suffix('0').unwrap_or(&text).to_owned()
}

/// `1599000` as `Rp1.599.000`.
pub fn rupiah(amount: u64) -> String {
    let digits = amount.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("Rp{grouped}")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

fn align(rows: Vec<Vec<String>>) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
    let widths: Vec<usize> = (0..columns)
        .map(|index| {
            rows.iter()
                .filter_map(|row| row.get(index))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or_default()
        })
        .collect();
    rows.iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(index, cell)| format!("{cell:<width$}", width = widths[index]))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field added to the data model must also get a CSV column.
    #[tokio::test]
    async fn columns_name_every_field() {
        use scrape_commerce::{Catalog, Config, Marketplace, ProductId, Query, Search};

        fn sorted_keys(value: &Value) -> Vec<String> {
            value.as_object().unwrap().keys().cloned().collect()
        }
        fn sorted(columns: &[&str]) -> Vec<String> {
            let mut columns: Vec<String> = columns.iter().map(|name| (*name).to_owned()).collect();
            columns.sort();
            columns
        }

        let config = Config::fixture("test", std::time::Duration::ZERO).unwrap();
        let catalog = Catalog::new(config);
        let search = Search::new(Query::try_new("x").unwrap());
        let hits = catalog.search(Marketplace::Blibli, &search).await.unwrap();
        let hit = serde_json::to_value(&hits[0]).unwrap();
        assert_eq!(sorted_keys(&hit), sorted(HIT_COLUMNS));

        let id = ProductId::try_new(Marketplace::Blibli, "ps--SAM-60045-01234").unwrap();
        let product = serde_json::to_value(catalog.product(&id).await.unwrap()).unwrap();
        assert_eq!(sorted_keys(&product), sorted(PRODUCT_COLUMNS));
    }

    #[test]
    fn stars_show_one_or_two_decimals() {
        assert_eq!(stars(5.0), "5.0");
        assert_eq!(stars(4.8), "4.8");
        assert_eq!(stars(4.95), "4.95");
    }

    #[test]
    fn rupiah_groups_thousands() {
        assert_eq!(rupiah(0), "Rp0");
        assert_eq!(rupiah(999), "Rp999");
        assert_eq!(rupiah(1_000), "Rp1.000");
        assert_eq!(rupiah(1_599_000), "Rp1.599.000");
    }

    #[test]
    fn csv_text_cannot_run_as_a_spreadsheet_formula() {
        let row = serde_json::json!({
            "title": "=HYPERLINK(\"http://x\",\"Promo\")",
            "seller": "@shop",
            "price_idr": 1500,
            "rating": 4.5,
            "images": ["-a", "b"],
            "sold": null,
        });
        let columns = ["title", "seller", "price_idr", "rating", "images", "sold"];
        let text = csv(&columns, [Ok(row)]).unwrap();
        assert_eq!(
            text.lines().nth(1).unwrap(),
            "\"'=HYPERLINK(\"\"http://x\"\",\"\"Promo\"\")\",'@shop,1500,4.5,'-a b,"
        );
    }

    #[test]
    fn csv_quotes_only_cells_that_need_it() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell("two\nlines"), "\"two\nlines\"");
    }

    #[test]
    fn clip_keeps_short_text_and_marks_cut_text() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("exactly ten", 11), "exactly ten");
        assert_eq!(clip("a longer title here", 9), "a longer…");
    }
}
