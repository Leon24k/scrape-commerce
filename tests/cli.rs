use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const TOKOPEDIA_ID: &str = "clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";

fn run(args: &[&str]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_scrape-commerce"))
        .args(args)
        .env_remove("SCRAPE_COMMERCE_COOKIE_FILE")
        .env_remove("SHOPEE_AFFILIATE_APP_ID")
        .env_remove("SHOPEE_AFFILIATE_SECRET")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn cli");
    let started = Instant::now();
    let limit = Duration::from_secs(5);
    loop {
        match child.try_wait().expect("poll cli") {
            Some(status) => {
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                if let Some(mut pipe) = child.stdout.take() {
                    pipe.read_to_end(&mut stdout).expect("read stdout");
                }
                if let Some(mut pipe) = child.stderr.take() {
                    pipe.read_to_end(&mut stderr).expect("read stderr");
                }
                return std::process::Output {
                    status,
                    stdout,
                    stderr,
                };
            }
            None if started.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("cli hung past {limit:?}: {args:?}");
            }
            None => thread::sleep(Duration::from_millis(15)),
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &std::process::Output) -> serde_json::Value {
    assert!(output.status.success(), "stderr {}", text(&output.stderr));
    serde_json::from_slice(output.stdout.trim_ascii()).unwrap()
}

#[test]
fn offline_search_writes_json_to_stdout_and_nothing_to_stderr() {
    let plain = run(&[
        "search",
        "--marketplace",
        "tokopedia",
        "--query",
        "keyboard",
        "--limit",
        "2",
    ]);
    assert!(plain.stderr.is_empty(), "{}", text(&plain.stderr));
    let hits = json(&plain);
    let hits = hits.as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["marketplace"], "tokopedia");
    assert_eq!(hits[0]["id"], TOKOPEDIA_ID);
    assert_eq!(hits[0]["price_idr"], 575_000);
    assert_eq!(hits[0]["seller"], "Clover Gaming Indonesia");
    assert_eq!(hits[0]["sold"], 40);

    let pretty = run(&["search", "-m", "shopee", "-q", "mouse", "--pretty"]);
    assert_eq!(json(&pretty).as_array().unwrap().len(), 2);
    let table = text(&pretty.stderr);
    assert!(table.contains("marketplace"), "{table}");
    assert!(table.contains("Logitech MX Master 3S Wireless Performance Mouse"));
    assert!(table.contains("Rp1.499.000"), "{table}");
}

#[test]
fn search_covers_several_shops_and_sorts_filters_and_pages() {
    let all = json(&run(&["search", "-m", "all", "-q", "x"]));
    let shops: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["marketplace"].as_str().unwrap())
        .collect();
    assert_eq!(
        shops,
        [
            "tokopedia",
            "tokopedia",
            "tokopedia",
            "shopee",
            "shopee",
            "blibli",
            "blibli"
        ]
    );

    let cheap = json(&run(&[
        "search",
        "-m",
        "shopee,blibli",
        "-m",
        "blibli",
        "-q",
        "x",
        "--sort",
        "price-asc",
        "--max-price",
        "1000000",
    ]));
    let prices: Vec<u64> = cheap
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["price_idr"].as_u64().unwrap())
        .collect();
    assert_eq!(prices, [499_000, 549_000]);

    let second = json(&run(&[
        "search",
        "-m",
        "tokopedia",
        "-q",
        "x",
        "-n",
        "2",
        "--page",
        "2",
    ]));
    assert_eq!(second.as_array().unwrap().len(), 1);
}

#[test]
fn formats_and_output_file() {
    let csv = run(&["search", "-m", "blibli", "-q", "x", "--format", "csv"]);
    let csv = text(&csv.stdout);
    let mut lines = csv.lines();
    assert_eq!(
        lines.next().unwrap(),
        "marketplace,id,title,price_idr,original_price_idr,rating,sold,seller,location,url,image"
    );
    assert_eq!(
        lines.next().unwrap(),
        "blibli,ps--SAM-60045-01234,Samsung Galaxy S24 FE 8/256GB Garansi Resmi SEIN,8999000,9999000,4.9,310,Samsung Official Store,Kota Jakarta Selatan,https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234,"
    );
    assert_eq!(lines.count(), 1);

    let quoted = run(&["search", "-m", "tokopedia", "-q", "x", "-f", "csv"]);
    assert!(
        text(&quoted.stdout).contains(
            "\"GAMEN TITAN  10 Mechanical Keyboard  Dengan Custom Silver Switch Respons Tercepat ,82 Keys"
        ),
        "a title with a comma must be quoted"
    );

    let jsonl = run(&["search", "-m", "shopee", "-q", "x", "-f", "jsonl"]);
    let rows: Vec<serde_json::Value> = text(&jsonl.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["id"], "778899.112233445");

    let table = run(&["search", "-m", "all", "-q", "x", "-f", "table"]);
    let table = text(&table.stdout);
    assert_eq!(table.lines().count(), 8);
    assert!(
        table
            .lines()
            .next()
            .unwrap()
            .starts_with("marketplace  title")
    );
    assert!(table.contains("Rp8.999.000"), "{table}");

    let path = std::env::temp_dir().join(format!("scrape-commerce-{}.csv", std::process::id()));
    let saved = run(&[
        "search",
        "-m",
        "blibli",
        "-q",
        "x",
        "-f",
        "csv",
        "-o",
        path.to_str().unwrap(),
    ]);
    assert!(saved.status.success(), "{}", text(&saved.stderr));
    assert!(saved.stdout.is_empty());
    let written = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(written.lines().count(), 3);
    assert!(written.ends_with('\n'));
}

#[test]
fn offline_product_by_id_or_page_address() {
    let by_id = run(&[
        "product",
        "--marketplace",
        "tokopedia",
        "--id",
        TOKOPEDIA_ID,
    ]);
    assert!(by_id.stderr.is_empty());
    let product = json(&by_id);
    assert_eq!(product["seller"], "Clover Gaming Indonesia");
    assert_eq!(product["review_count"], 16);
    assert_eq!(product["images"].as_array().unwrap().len(), 3);

    let by_url = json(&run(&[
        "product",
        "--url",
        "https://shopee.co.id/Logitech-MX-Master-3S-i.123456.987654321?sp_atk=1",
    ]));
    assert_eq!(by_url["marketplace"], "shopee");
    assert_eq!(by_url["price_idr"], 1_499_000);

    let table = run(&[
        "product",
        "--url",
        "https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234",
        "--format",
        "table",
    ]);
    let table = text(&table.stdout);
    assert!(
        table.contains("seller              Samsung Official Store"),
        "{table}"
    );
    assert!(table.contains("price_idr           Rp8.999.000"), "{table}");
    assert!(table.contains("original_price_idr  Rp9.999.000"), "{table}");

    let csv = run(&[
        "product",
        "-m",
        "blibli",
        "--id",
        "ps--SAM-60045-01234",
        "-f",
        "csv",
    ]);
    let csv = text(&csv.stdout);
    assert!(csv.starts_with("marketplace,id,title,price_idr,"), "{csv}");
    assert_eq!(csv.lines().count(), 2);

    let missing = run(&["product", "-m", "blibli", "--id", "nope"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(text(&missing.stderr).contains("no blibli product `nope`"));
}

#[test]
fn bad_args_fail_before_a_fetch() {
    let usage: &[&[&str]] = &[
        &[
            "search",
            "-m",
            "tokopedia",
            "-q",
            "keyboard",
            "--limit",
            "0",
        ],
        &[
            "search",
            "-m",
            "tokopedia",
            "-q",
            "keyboard",
            "--limit",
            "101",
        ],
        &["search", "-m", "tokopedia", "-q", "keyboard", "--page", "0"],
        &[
            "search",
            "-m",
            "tokopedia",
            "-q",
            "keyboard",
            "--sort",
            "cheapest",
        ],
        &[
            "search",
            "-m",
            "tokopedia",
            "-q",
            "keyboard",
            "--format",
            "xml",
        ],
        &["search", "-m", "amazon", "-q", "keyboard"],
        &["search", "-q", "keyboard"],
        &["product"],
        &["product", "-m", "tokopedia"],
        &["product", "--id", "x"],
        &[
            "product",
            "--url",
            "https://shopee.co.id/product/1/2",
            "--id",
            "1.2",
        ],
    ];
    for args in usage {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}\n{}",
            text(&output.stderr)
        );
    }

    let failures: &[(&[&str], &str)] = &[
        (
            &["search", "-m", "tokopedia", "-q", "   "],
            "query is empty",
        ),
        (
            &[
                "search",
                "-m",
                "all",
                "-q",
                "x",
                "--min-price",
                "9",
                "--max-price",
                "1",
            ],
            "min price 9 is above max price 1",
        ),
        (
            &["product", "-m", "shopee", "--id", "987654321"],
            "invalid product id",
        ),
        (
            &["product", "-m", "tokopedia", "--id", "13052767863"],
            "invalid product id",
        ),
        (
            &["product", "--url", "https://www.amazon.com/dp/B000"],
            "is not a Tokopedia, Shopee, or Blibli product page",
        ),
    ];
    for (args, message) in failures {
        let output = run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(
            text(&output.stderr).contains(message),
            "{args:?}\n{}",
            text(&output.stderr)
        );
    }

    let offline = run(&[
        "--cookie-file",
        "/nonexistent/cookies.txt",
        "search",
        "-m",
        "tokopedia",
        "-q",
        "keyboard",
    ]);
    assert!(offline.status.success(), "{}", text(&offline.stderr));
}
