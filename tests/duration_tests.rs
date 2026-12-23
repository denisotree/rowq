//! Columns of lengths of time, as Parquet and Arrow hold them: a number of seconds to every
//! filter and formula, whichever way it is computed.

use polars::prelude::*;
use rowq::mcp::{handle_message, Server};
use serde_json::{json, Value};
use std::path::PathBuf;

/// `k` holds 500 ms, nothing, 90 s and 0 in `unit`, beside a row number `n` and a text
/// moment `t`.
fn lengths(unit: TimeUnit) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join("duration-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let (name, per) = match unit {
        TimeUnit::Nanoseconds => ("ns", 1_000_000),
        TimeUnit::Microseconds => ("us", 1_000),
        TimeUnit::Milliseconds => ("ms", 1),
    };
    let path = dir.join(format!("{name}-{:?}.parquet", std::thread::current().id()));
    let k = Series::new(
        "k".into(),
        [Some(500i64), None, Some(90_000), Some(0)].map(|ms| ms.map(|ms| ms * per)),
    )
    .cast(&DataType::Duration(unit))
    .unwrap();
    let n = Series::new("n".into(), [1i64, 2, 3, 4]);
    let t = Series::new("t".into(), ["2026-01-15 10:30:00"; 4]);
    let mut df = DataFrame::new(4, vec![n.into(), k.into(), t.into()]).unwrap();
    ParquetWriter::new(std::fs::File::create(&path).unwrap())
        .finish(&mut df)
        .unwrap();
    path
}

const UNITS: [TimeUnit; 3] = [
    TimeUnit::Milliseconds,
    TimeUnit::Microseconds,
    TimeUnit::Nanoseconds,
];

/// What `rowq_query` answers, the same read as a plan and loaded whole.
fn query(unit: TimeUnit, ops: Value) -> Value {
    let path = lengths(unit);
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "rowq_query", "arguments": {"source": path, "ops": ops}}});
    let ask = |mut server: Server| {
        handle_message(&mut server, &message.to_string()).unwrap()["result"].clone()
    };
    let streamed = ask(Server::new());
    let loaded = ask(Server {
        stream_from: Some(u64::MAX),
        ..Server::new()
    });
    assert_eq!(streamed, loaded, "paths differ for {ops}");
    streamed
}

/// The first column of the rows a query keeps.
fn column(answer: &Value, i: usize) -> Vec<Value> {
    assert_eq!(answer["isError"], json!(false), "{answer}");
    answer["structuredContent"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[i].clone())
        .collect()
}

#[test]
fn a_filter_takes_a_length_of_time_as_seconds() {
    for unit in UNITS {
        for (filter, rows) in [
            (json!({"col": "k", "op": "is_empty"}), vec![2]),
            (json!({"col": "k", "op": "not_empty"}), vec![1, 3, 4]),
            (
                json!({"not": {"col": "k", "op": "is_empty"}}),
                vec![1, 3, 4],
            ),
            (json!({"col": "k", "op": "eq", "value": 0.5}), vec![1]),
            (json!({"col": "k", "op": "eq", "value": "0.5"}), vec![1]),
            (json!({"col": "k", "op": "ne", "value": 0.5}), vec![3, 4]),
            (json!({"col": "k", "op": "gt", "value": 1}), vec![3]),
            (
                json!({"col": "k", "op": "between", "value": [0.1, 90]}),
                vec![1, 3],
            ),
            (
                json!({"col": "k", "op": "in", "value": [0.5, 90]}),
                vec![1, 3],
            ),
            (
                json!({"col": "k", "op": "in", "value": ["0", "90"]}),
                vec![3, 4],
            ),
        ] {
            let got = column(&query(unit, json!([{"filter": [filter]}])), 0);
            let want: Vec<Value> = rows.into_iter().map(|n| json!(n)).collect();
            assert_eq!(got, want, "{filter} in {unit:?}");
        }
    }
}

/// The table shows `500ms`, but a filter compares seconds: asked for text, it says so.
#[test]
fn a_filter_on_a_length_of_time_refuses_text_and_says_what_to_write() {
    for (filter, asked) in [
        (json!({"col": "k", "op": "eq", "value": "500ms"}), "500ms"),
        (
            json!({"col": "k", "op": "in", "value": [1, "1m 30s"]}),
            "1m 30s",
        ),
        (
            json!({"col": "k", "op": "contains", "value": "ms"}),
            "contains",
        ),
    ] {
        let answer = query(TimeUnit::Microseconds, json!([{"filter": [filter]}]));
        assert_eq!(answer["isError"], json!(true), "{filter}");
        let text = answer["content"][0]["text"].as_str().unwrap();
        for part in [asked, "'k'", "seconds", "0.5"] {
            assert!(text.contains(part), "{filter}: no {part} in {text}");
        }
    }
}

/// `t` is text, which only the row-by-row path reads a moment from.
#[test]
fn a_formula_run_row_by_row_takes_a_length_of_time_as_seconds() {
    for unit in UNITS {
        for (expr, want) in [
            (
                "t - k",
                json!([
                    "2026-01-15 10:29:59.500",
                    null,
                    "2026-01-15 10:28:30",
                    "2026-01-15 10:30:00"
                ]),
            ),
            ("hour(t) * k", json!([5.0, null, 900.0, 0.0])),
            ("hour(t) > 0 and k > 1", json!([false, null, true, false])),
            ("if(hour(t) == 10, k, 0)", json!([0.5, null, 90.0, 0.0])),
            (
                "concat(t, \" \", k)",
                json!([
                    "2026-01-15 10:30:00 0.5",
                    "2026-01-15 10:30:00 ",
                    "2026-01-15 10:30:00 90",
                    "2026-01-15 10:30:00 0"
                ]),
            ),
        ] {
            let ops = json!([{"compute": {"name": "m", "expr": expr}}, {"select": ["m"]}]);
            let got = column(&query(unit, ops), 0);
            assert_eq!(json!(got), want, "{expr} in {unit:?}");
        }
    }
}
