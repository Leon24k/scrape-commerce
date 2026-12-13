use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const TOKOPEDIA_ID: &str = "clover-gaming/sades-ryunix-fo104-fo-104-mechanical-gaming-keyboard-fullsize-fo-104-blue-switch-32c26";

fn run(args: &[&str]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_scrape-commerce"))
        .args(args)
        .env_remove("SCRAPE_COMMERCE_COOKIE_FILE")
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

#[test]
fn offline_search_writes_json_to_stdout_and_the_table_to_stderr() {
    let plain = run(&[
        "search",
        "--marketplace",
        "tokopedia",
        "--query",
        "keyboard",
        "--limit",
        "2",
    ]);
    assert!(plain.status.success(), "stderr {}", text(&plain.stderr));
    assert!(plain.stderr.is_empty());
    let hits: serde_json::Value = serde_json::from_slice(plain.stdout.trim_ascii()).unwrap();
    let hits = hits.as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["marketplace"], "tokopedia");
    assert_eq!(hits[0]["id"], TOKOPEDIA_ID);
    assert_eq!(hits[0]["price_idr"], 575_000);

    let pretty = run(&[
        "search",
        "--marketplace",
        "shopee",
        "--query",
        "mouse",
        "--pretty",
    ]);
    assert!(pretty.status.success(), "stderr {}", text(&pretty.stderr));
    let hits: serde_json::Value = serde_json::from_slice(pretty.stdout.trim_ascii()).unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 2);
    let table = text(&pretty.stderr);
    assert!(table.contains("marketplace"));
    assert!(table.contains("Logitech MX Master 3S Wireless Performance Mouse"));
    assert!(table.contains("1499000"));

    let blibli = run(&[
        "search",
        "--marketplace",
        "blibli",
        "--query",
        "galaxy",
        "--limit",
        "10",
    ]);
    assert!(blibli.status.success(), "stderr {}", text(&blibli.stderr));
    let hits: serde_json::Value = serde_json::from_slice(blibli.stdout.trim_ascii()).unwrap();
    assert_eq!(hits.as_array().unwrap()[0]["id"], "ps--SAM-60045-01234");
}

#[test]
fn offline_product_writes_json_and_optional_table() {
    let plain = run(&[
        "product",
        "--marketplace",
        "tokopedia",
        "--id",
        TOKOPEDIA_ID,
    ]);
    assert!(plain.status.success(), "stderr {}", text(&plain.stderr));
    assert!(plain.stderr.is_empty());
    let product: serde_json::Value = serde_json::from_slice(plain.stdout.trim_ascii()).unwrap();
    assert_eq!(product["seller"], "Clover Gaming Indonesia");

    let shopee = run(&[
        "product",
        "--marketplace",
        "shopee",
        "--id",
        "123456.987654321",
    ]);
    assert!(shopee.status.success(), "stderr {}", text(&shopee.stderr));
    let product: serde_json::Value = serde_json::from_slice(shopee.stdout.trim_ascii()).unwrap();
    assert_eq!(product["price_idr"], 1_499_000);

    let pretty = run(&[
        "product",
        "--marketplace",
        "blibli",
        "--id",
        "ps--SAM-60045-01234",
        "--pretty",
    ]);
    assert!(pretty.status.success(), "stderr {}", text(&pretty.stderr));
    let product: serde_json::Value = serde_json::from_slice(pretty.stdout.trim_ascii()).unwrap();
    assert_eq!(product["seller"], "Samsung Official Store");
    let table = text(&pretty.stderr);
    assert!(table.contains("seller"));
    assert!(table.contains("Samsung Official Store"));
    assert!(table.contains("8999000"));
}

#[test]
fn bad_args_fail_before_a_fetch() {
    for args in [
        &[
            "search",
            "--marketplace",
            "tokopedia",
            "--query",
            "keyboard",
            "--limit",
            "0",
        ][..],
        &[
            "search",
            "--marketplace",
            "tokopedia",
            "--query",
            "keyboard",
            "--limit",
            "101",
        ][..],
        &["search", "--marketplace", "amazon", "--query", "keyboard"][..],
    ] {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}\n{}",
            text(&output.stderr)
        );
    }

    let empty = run(&["search", "--marketplace", "tokopedia", "--query", "   "]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(text(&empty.stderr).contains("query is empty"));

    let bad_id = run(&["product", "--marketplace", "shopee", "--id", "987654321"]);
    assert_eq!(bad_id.status.code(), Some(1));
    assert!(text(&bad_id.stderr).contains("invalid product id"));

    let offline = run(&[
        "--cookie-file",
        "/nonexistent/cookies.txt",
        "search",
        "--marketplace",
        "tokopedia",
        "--query",
        "keyboard",
    ]);
    assert!(offline.status.success(), "{}", text(&offline.stderr));

    let numeric = run(&[
        "product",
        "--marketplace",
        "tokopedia",
        "--id",
        "13052767863",
    ]);
    assert_eq!(numeric.status.code(), Some(1));
    assert!(text(&numeric.stderr).contains("invalid product id"));
}
