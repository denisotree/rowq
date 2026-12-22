//! Integer epoch columns read as datetimes, and written back as the integers they were.

use rowq::data::io::{load_file, save_file_as};
use rowq::mcp::{handle_message, Server};
use rowq::types::ColumnType;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Inside the project, never the system temp dir.
fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tmp")
        .join("epoch-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn csv(name: &str, text: &str) -> PathBuf {
    let path = tmp(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn call(server: &mut Server, name: &str, arguments: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                         "params": {"name": name, "arguments": arguments}});
    let response = handle_message(server, &message.to_string()).unwrap();
    let result = &response["result"];
    assert_eq!(
        result["isError"],
        json!(false),
        "{} failed: {}",
        name,
        result
    );
    result["structuredContent"].clone()
}

fn column<'a>(inspect: &'a Value, name: &str) -> &'a Value {
    inspect["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no column {} in {}", name, inspect))
}

#[test]
fn epoch_ms_column_named_time_becomes_datetime() {
    let path = csv("grafana.csv", "Time,v\n1787569800000,1\n1787570400000,2\n");
    let out = call(&mut Server::new(), "rowq_inspect", json!({"source": path}));
    let time = column(&out, "Time");
    assert_eq!(time["type"], "datetime", "{}", out);
    assert!(
        time["note"].as_str().unwrap_or("").contains("epoch ms"),
        "{}",
        out
    );
    assert_eq!(
        out["sample_rows"][0][0],
        json!("2026-08-24 11:10:00"),
        "{}",
        out
    );
    assert_eq!(column(&out, "v")["type"], "integer");
}

#[test]
fn epoch_detection_leaves_other_integers_alone() {
    // The name does not say time.
    let ids = csv("ids.csv", "id\n1787569800000\n1787570400000\n");
    // The name says time, the values are not epochs.
    let small = csv("small_ts.csv", "ts\n1\n2\n3\n");
    // One value outside the range, so not every value is an epoch in the same unit.
    let mixed = csv("mixed_ts.csv", "ts\n1787569800000\n1787569800\n");
    for path in [ids, small, mixed] {
        let df = load_file(&path, None).unwrap();
        assert_eq!(
            df.columns[0].col_type,
            ColumnType::Integer,
            "{}",
            path.display()
        );
        assert!(df.columns[0].epoch_unit.is_none());
    }
}

#[test]
fn seconds_and_microseconds_are_told_apart() {
    let s = csv("s.csv", "created_at\n1787569800\n");
    let us = csv("us.csv", "event_ts\n1787569800000000\n");
    let out = call(&mut Server::new(), "rowq_inspect", json!({"source": s}));
    assert!(column(&out, "created_at")["note"]
        .as_str()
        .unwrap()
        .contains("epoch s"));
    assert_eq!(out["sample_rows"][0][0], json!("2026-08-24 11:10:00"));
    let out = call(&mut Server::new(), "rowq_inspect", json!({"source": us}));
    assert!(column(&out, "event_ts")["note"]
        .as_str()
        .unwrap()
        .contains("epoch us"));
}

#[test]
fn detect_epoch_false_keeps_the_integers() {
    let path = csv("off.csv", "Time\n1787569800000\n");
    let out = call(
        &mut Server::new(),
        "rowq_inspect",
        json!({"source": {"path": path, "detect_epoch": false}}),
    );
    assert_eq!(column(&out, "Time")["type"], "integer", "{}", out);
    assert_eq!(out["sample_rows"][0][0], json!(1787569800000i64));
}

/// The file on disk holds integers; reading them as datetimes must not turn a save
/// into a rewrite of every value.
#[test]
fn saving_a_detected_epoch_column_writes_the_original_integers() {
    let path = csv("roundtrip.csv", "Time,v\n1787569800000,1\n");
    let df = load_file(&path, None).unwrap();
    assert_eq!(df.columns[0].col_type, ColumnType::Datetime);
    let out = tmp("roundtrip-out.csv");
    save_file_as(&df, None, &out, rowq::data::io::doc_io::Shape::Records, "t").unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("1787569800000"), "{}", text);
}

#[test]
fn retyping_a_detected_epoch_column_to_integer_restores_it() {
    let path = csv("retype.csv", "ts\n1787569800\n");
    let mut df = load_file(&path, None).unwrap();
    assert_eq!(df.columns[0].col_type, ColumnType::Datetime);
    df.set_column_type(0, ColumnType::Integer).unwrap();
    assert_eq!(df.columns[0].col_type, ColumnType::Integer);
    assert!(df.columns[0].epoch_unit.is_none());
    assert_eq!(df.get_physical(0, 0), "1787569800");
}

#[test]
fn a_glob_of_epoch_files_keeps_the_detection() {
    csv("glob-a.csv", "Time,v\n1787569800000,1\n");
    csv("glob-b.csv", "Time,v\n1787570400000,2\n");
    let pattern = tmp("glob-*.csv").to_string_lossy().into_owned();
    let out = call(
        &mut Server::new(),
        "rowq_inspect",
        json!({"source": pattern}),
    );
    assert_eq!(out["row_count"], 2, "{}", out);
    assert!(column(&out, "Time")["note"]
        .as_str()
        .unwrap()
        .contains("epoch ms"));
}

#[test]
fn hour_of_a_detected_column_groups_into_integers() {
    let path = csv(
        "hours.csv",
        "Time\n1787569800000\n1787571600000\n1787573400000\n",
    );
    let out = call(
        &mut Server::new(),
        "rowq_query",
        json!({"source": path, "ops": [
            {"compute": {"name": "h", "expr": "hour(Time)"}},
            {"group_by": {"by": ["h"], "agg": [{"col": "*", "fn": "count"}]}}
        ]}),
    );
    let h = out["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "h")
        .unwrap();
    assert_eq!(h["type"], "integer", "{}", out);
    assert_eq!(
        out["row_count"], 2,
        "11:10, 11:40 and 12:10 → hours 11 and 12"
    );
}

/// One table read from CSV and from Parquet comes back with the same column types —
/// the CSV loader used to keep a dtype mapping of its own.
#[test]
fn parquet_load_and_csv_load_report_the_same_types() {
    let path = csv(
        "types.csv",
        "n,x,s,flag,created_at\n1,1.5,a,true,1787569800\n2,2.5,b,false,1787570400\n",
    );
    let from_csv = load_file(&path, None).unwrap();
    let pq = tmp("types.parquet");
    save_file_as(
        &from_csv,
        None,
        &pq,
        rowq::data::io::doc_io::Shape::Records,
        "t",
    )
    .unwrap();
    let from_parquet = load_file(&pq, None).unwrap();
    let types = |df: &rowq::data::dataframe::DataFrame| -> Vec<ColumnType> {
        df.columns.iter().map(|c| c.col_type).collect()
    };
    assert_eq!(types(&from_csv), types(&from_parquet));
    assert_eq!(from_parquet.columns[4].col_type, ColumnType::Datetime);
}

/// Saving wrote numbers the way the screen shows them — two decimals by default — so
/// 1.23456 went to disk as 1.23, and Parquet got the text "1.23".
#[test]
fn saving_keeps_every_digit_and_the_number_type() {
    let path = csv("digits.csv", "x\n1.23456\n2.5\n");
    let df = load_file(&path, None).unwrap();
    let out = tmp("digits-out.csv");
    save_file_as(&df, None, &out, rowq::data::io::doc_io::Shape::Records, "t").unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("1.23456"), "{}", text);
    let pq = tmp("digits.parquet");
    save_file_as(&df, None, &pq, rowq::data::io::doc_io::Shape::Records, "t").unwrap();
    let back = load_file(&pq, None).unwrap();
    assert_eq!(back.columns[0].col_type, ColumnType::Float);
    assert_eq!(back.get_physical(0, 0), "1.23456");
}

/// A datetime column against a datetime written as text: compared as text, the
/// column read `2026-08-24 11:10:00.000` (milliseconds) or `.000000` (microseconds),
/// and `eq "2026-08-24 11:10:00"` matched nothing.
#[test]
fn a_datetime_filter_matches_the_moment_it_names() {
    let ms = csv(
        "moments.csv",
        "Time,v\n1787569800000,1\n1787570400000,2\n1787571000000,3\n",
    );
    let parquet = tmp("moments-us.parquet");
    {
        use polars::prelude::*;
        let stamps = Series::new(
            "Time".into(),
            [1787569800000000i64, 1787570400000000, 1787571000000000],
        )
        .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
        .unwrap();
        let mut df = polars::prelude::DataFrame::new_infer_height(vec![
            stamps.into(),
            Series::new("v".into(), [1i64, 2, 3]).into(),
        ])
        .unwrap();
        let file = std::fs::File::create(&parquet).unwrap();
        ParquetWriter::new(file).finish(&mut df).unwrap();
    }
    for path in [ms, parquet] {
        let count = |filter: Value| -> Value {
            call(
                &mut Server::new(),
                "rowq_query",
                json!({"source": path, "ops": [{"filter": filter}, {"aggregate": [{"col": "*", "fn": "count"}]}]}),
            )["rows"][0][0]
                .clone()
        };
        assert_eq!(
            count(json!({"col": "Time", "op": "eq", "value": "2026-08-24 11:10:00"})),
            json!(1),
            "{}",
            path.display()
        );
        assert_eq!(
            count(json!({"col": "Time", "op": "ne", "value": "2026-08-24 11:10:00"})),
            json!(2)
        );
        assert_eq!(
            count(json!({"col": "Time", "op": "ge", "value": "2026-08-24 11:20"})),
            json!(2)
        );
        assert_eq!(
            count(
                json!({"col": "Time", "op": "between", "value": ["2026-08-24 11:15", "2026-08-24 11:30:00"]})
            ),
            json!(2)
        );
        assert_eq!(
            count(json!({"col": "Time", "op": "lt", "value": "2026-08-25"})),
            json!(3)
        );
        // Not a moment at all: still the text comparison it always was.
        assert_eq!(
            count(json!({"col": "Time", "op": "contains", "value": "11:20"})),
            json!(1)
        );
    }
}

/// A join keeps what each side knew about its columns: an epoch column joined in is
/// still written back as the integers it was read from.
#[test]
fn a_joined_epoch_column_saves_as_its_integers() {
    use rowq::data::join::{join_dataframes, JoinType};
    let left = load_file(&csv("join-left.csv", "k,Time\na,1787569800000\n"), None).unwrap();
    let right = load_file(&csv("join-right.csv", "k,sent_at\na,1787569800\n"), None).unwrap();
    let joined = join_dataframes(
        &left,
        &right,
        &["k".to_string()],
        &["k".to_string()],
        JoinType::Left,
    )
    .unwrap();
    let out = tmp("join-out.csv");
    save_file_as(
        &joined,
        None,
        &out,
        rowq::data::io::doc_io::Shape::Records,
        "t",
    )
    .unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("1787569800000") && text.contains(",1787569800\n"),
        "{}",
        text
    );
}

/// An epoch past 2262 — `9999999999`, the "never expires" sentinel — saves back as the
/// integer it was, in seconds and in milliseconds.
#[test]
fn an_epoch_past_2262_saves_back_as_its_integer() {
    for (name, big) in [
        ("expires_at", "9999999999"),
        ("expires_ts", "9999999999999"),
    ] {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tmp")
            .join("epoch-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.csv", name));
        let small = if big.len() == 10 {
            "1704092400"
        } else {
            "1704092400000"
        };
        std::fs::write(&path, format!("id,{}\n1,{}\n2,{}\n", name, small, big)).unwrap();
        let df = rowq::data::io::open_target(&path, None, None).unwrap().df;
        let c = df.column_index(name).unwrap();
        assert!(
            df.columns[c].epoch_unit.is_some(),
            "{} is read as an epoch",
            name
        );
        let out = dir.join(format!("{}-out.csv", name));
        rowq::data::io::save_file_as(&df, None, &out, rowq::data::io::doc_io::Shape::Records, "t")
            .unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains(&format!("2,{}", big)), "{}", text);
    }
}

/// The column `expr` computes over the file at `path`: its unit, and its cells as shown.
fn computed(path: &std::path::Path, expr: &str) -> (polars::prelude::TimeUnit, Vec<String>) {
    let mut df = load_file(path, None).unwrap();
    let expr = rowq::data::expression::Expr::parse(expr).unwrap();
    df.add_computed_column("made", &expr, 0).unwrap();
    let at = df.columns.iter().position(|c| c.name == "made").unwrap();
    let unit = match df.df.column("made").unwrap().dtype() {
        polars::prelude::DataType::Datetime(unit, None) => *unit,
        other => panic!("not a datetime: {other}"),
    };
    let cells = (0..df.df.height())
        .map(|row| df.get_physical(row, at))
        .collect();
    (unit, cells)
}

/// A datetime a formula makes row by row keeps its microseconds, on both sides of 1970
/// and past 2262, where nanoseconds end; it used to be cut to milliseconds.
#[test]
fn a_datetime_computed_row_by_row_keeps_its_microseconds() {
    let path = csv(
        "computed-us.csv",
        "t,v\n2026-01-15 10:30:00.123456,1\n,2\n1960-01-15 10:30:00.123456,3\n9999-12-30 10:30:00.123456,4\n",
    );
    let (unit, cells) = computed(&path, "t + 1");
    assert_eq!(unit, polars::prelude::TimeUnit::Microseconds);
    assert_eq!(
        cells,
        [
            "2026-01-15 10:30:01.123456",
            "",
            "1960-01-15 10:30:01.123456",
            "9999-12-30 10:30:01.123456",
        ]
    );
}

/// Nanoseconds are kept too, by a column in nanoseconds.
#[test]
fn a_datetime_computed_row_by_row_keeps_its_nanoseconds() {
    let path = csv(
        "computed-ns.csv",
        "time,v\n1768473000123456789,1\n1768473000000000000,2\n",
    );
    let (unit, cells) = computed(&path, "time + 1");
    assert_eq!(unit, polars::prelude::TimeUnit::Nanoseconds);
    assert_eq!(
        cells,
        ["2026-01-15 10:30:01.123456789", "2026-01-15 10:30:01"]
    );
}

/// One column has one unit. When a moment beside the nanoseconds is outside the years
/// nanoseconds reach (1677–2262), the column is in microseconds and every moment stays;
/// what is finer than a microsecond is cut.
#[test]
fn nanoseconds_beside_a_far_moment_are_cut_to_microseconds() {
    let path = csv(
        "computed-ns-far.csv",
        "t,v\n2026-01-15 10:30:00.123456789,1\n9999-12-30 00:00:00,2\n",
    );
    let (unit, cells) = computed(&path, "t + 1");
    assert_eq!(unit, polars::prelude::TimeUnit::Microseconds);
    assert_eq!(cells, ["2026-01-15 10:30:01.123456", "9999-12-30 00:00:01"]);
}

/// The same fractions of a second whichever way a formula runs: over text it goes row by
/// row, over datetime columns through Polars.
#[test]
fn a_difference_keeps_its_fraction_over_text_and_over_datetimes() {
    let path = csv(
        "computed-difference.csv",
        "t,u\n2026-01-15 10:30:00.123456,2026-01-15 10:29:59.623456\n2026-01-15 10:29:59.623456,2026-01-15 10:30:00.123456\n2026-01-15 10:30:00.1,2025-01-15 10:30:00\n,2026-01-15 10:30:00\n",
    );
    let expr = rowq::data::expression::Expr::parse("t - u").unwrap();
    let seconds = |as_datetimes: bool| -> Vec<Option<f64>> {
        let mut df = load_file(&path, None).unwrap();
        if as_datetimes {
            for col in 0..2 {
                df.set_column_type(col, ColumnType::Datetime).unwrap();
            }
        }
        df.add_computed_column("made", &expr, 0).unwrap();
        let made = df.df.column("made").unwrap().f64().unwrap().clone();
        made.iter().collect()
    };
    let want = [Some(0.5), Some(-0.5), Some(31_536_000.1), None];
    assert_eq!(seconds(true), want, "over datetimes");
    assert_eq!(seconds(false), want, "over text");
}

/// The fraction reaches the answer of a query over a file.
#[test]
fn a_query_counts_fractions_of_a_second() {
    let path = csv(
        "query-fractions.csv",
        "t,u\n2026-01-15 10:30:00.123456,2026-01-15 10:29:59.623456\n",
    );
    let out = call(
        &mut Server::new(),
        "rowq_query",
        json!({"source": path, "ops": [
            {"compute": {"name": "later", "expr": "t + 0.5"}},
            {"compute": {"name": "sooner", "expr": "t - 0.5"}},
            {"compute": {"name": "gap", "expr": "t - u"}},
            {"select": ["later", "sooner", "gap"]},
        ]}),
    );
    assert_eq!(
        out["rows"][0],
        json!([
            "2026-01-15 10:30:00.623456",
            "2026-01-15 10:29:59.623456",
            0.5
        ]),
        "{}",
        out
    );
}

/// Seconds are added alike to text that reads as a datetime and to a datetime column.
#[test]
fn seconds_are_added_alike_over_text_and_over_datetimes() {
    let path = csv("computed-moved.csv", "t,v\n2026-01-15 10:30:00.123456,1\n");
    for (expr, want) in [
        ("t + 0.5", "2026-01-15 10:30:00.623456"),
        ("t - 0.5", "2026-01-15 10:29:59.623456"),
        ("t + 1", "2026-01-15 10:30:01.123456"),
        ("t - 1", "2026-01-15 10:29:59.123456"),
        ("t + v", "2026-01-15 10:30:01.123456"),
        ("t + v / 2", "2026-01-15 10:30:00.623456"),
    ] {
        let parsed = rowq::data::expression::Expr::parse(expr).unwrap();
        for as_datetime in [false, true] {
            let mut df = load_file(&path, None).unwrap();
            if as_datetime {
                df.set_column_type(0, ColumnType::Datetime).unwrap();
            }
            df.add_computed_column("made", &parsed, 0).unwrap();
            let at = df.columns.iter().position(|c| c.name == "made").unwrap();
            assert_eq!(
                df.get_physical(0, at),
                want,
                "{expr}, a datetime column: {as_datetime}"
            );
        }
    }
}
