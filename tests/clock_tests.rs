//! `now()`, `today()` and a file's time against the clock — in a binary of their own,
//! since the test sets the process's time zone.

use rowq::data::io::{load_directory, load_files_list};
use rowq::data::temporal;
use rowq::mcp::{handle_message, Server};
use serde_json::{json, Value};

/// Every datetime column is held in UTC, so the clock the expressions read is UTC too:
/// off UTC, a local clock would compare an event from an hour ago as one to come.
#[test]
fn now_and_today_read_the_utc_clock() {
    std::env::set_var("TZ", "Pacific/Kiritimati"); // UTC+14
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(".tmp")
        .join("clock-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("one.csv");
    std::fs::write(&path, "a\n1\n").unwrap();
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "rowq_query", "arguments": {"source": path, "ops": [
            {"compute": {"name": "n", "expr": "text(now())"}},
            {"compute": {"name": "d", "expr": "text(today())"}}]}}});
    let out: Value =
        handle_message(&mut Server::new(), &message.to_string()).unwrap()["result"].clone();
    let row = &out["structuredContent"]["rows"][0];
    let utc = temporal::now();
    let now = temporal::parse_datetime(row[1].as_str().unwrap())
        .unwrap_or_else(|| panic!("not a datetime: {}", out));
    assert!(
        temporal::seconds_between(now, utc).abs() < 60.0,
        "now() {} against UTC {}",
        now,
        utc
    );
    assert_eq!(row[2], json!(utc.date().to_string()), "{}", out);

    // A directory shows when a file changed on the clock of whoever looks.
    let noon = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_767_268_800_900);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(noon).unwrap();
    let listed = [
        load_directory(&dir).unwrap(),
        load_files_list(std::slice::from_ref(&path)).unwrap().0,
    ];
    for df in listed {
        let modified = df
            .columns
            .iter()
            .position(|c| c.name == "Modified")
            .unwrap();
        assert_eq!(df.get_physical(0, modified), "2026-01-02 02:00:00");
    }
}
