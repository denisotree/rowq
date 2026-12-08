use crate::data::dataframe::DataFrame;
use color_eyre::eyre::eyre;
use color_eyre::Result;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

/// Write a DataFrame to a binary file on disk (swap-out for memory savings), streamed
/// a batch of rows at a time: a sheet of gigabytes must not need as much again for its
/// bytes on the way out.
///
/// The Polars frame goes first, in Polars' own format, and the rest of the struct after
/// it as MessagePack — which could not hold the frame: its byte strings end at 4 GiB.
pub fn swap_out(df: &DataFrame, path: &Path) -> Result<()> {
    let mut out = BufWriter::new(File::create(path)?);
    df.df
        .clone()
        .serialize_into_writer(&mut out)
        .map_err(|e| eyre!(e.to_string()))?;
    df.serialize(&mut rmp_serde::Serializer::new(&mut out))
        .map_err(|e| eyre!(e.to_string()))?;
    out.flush()?;
    Ok(())
}

/// Read a DataFrame back from its swap file (swap-in), streamed the same way.
pub fn swap_in(path: &Path) -> Result<DataFrame> {
    let mut input = BufReader::new(File::open(path)?);
    let frame = polars::prelude::DataFrame::deserialize_from_reader(&mut input)
        .map_err(|e| eyre!(e.to_string()))?;
    let mut rest = rmp_serde::Deserializer::new(input);
    // The default of 1024 is barely the longest formula; the file is our own.
    rest.set_max_depth(usize::MAX);
    let mut df = DataFrame::deserialize(&mut rest).map_err(|e| eyre!(e.to_string()))?;
    df.df = frame;
    Ok(df)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::expression::Expr;
    use crate::data::io::db_write::DbRows;
    use polars::prelude::{df, DataType, TimeUnit};
    use std::sync::Arc;

    fn round_trip(df: &DataFrame) -> DataFrame {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sheet.bin");
        swap_out(df, &path).unwrap();
        swap_in(&path).unwrap()
    }

    fn assert_same(back: &DataFrame, df: &DataFrame) {
        assert_eq!(back.df.schema(), df.df.schema());
        assert!(back.df.equals_missing(&df.df));
        assert_eq!(format!("{:?}", back.columns), format!("{:?}", df.columns));
        assert_eq!(back.row_order, df.row_order);
        assert_eq!(back.original_order, df.original_order);
        assert_eq!(back.selected_rows, df.selected_rows);
        assert_eq!(back.modified, df.modified);
        assert_eq!(back.transposed, df.transposed);
        assert_eq!(format!("{:?}", back.db_rows), format!("{:?}", df.db_rows));
    }

    #[test]
    fn a_sheet_comes_back_as_it_was() {
        let mut pdf = df!(
            "i" => [Some(1i64), None, Some(-3)],
            "f" => [Some(0.5), Some(f64::NAN), None],
            "s" => [Some("строка"), Some(""), None],
            "b" => [Some(true), None, Some(false)]
        )
        .unwrap();
        let when = pdf
            .column("i")
            .unwrap()
            .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
            .unwrap()
            .with_name("d".into());
        pdf.with_column(when).unwrap();
        let mut df = crate::data::io::wrap_polars_df(pdf).unwrap();
        df.row_order = Arc::new(vec![2, 0]);
        df.selected_rows.insert(2);
        df.modified = true;
        df.transposed = true;
        df.db_rows = Some(DbRows {
            ids: vec![Some(-1), None, Some(i64::MAX)],
            deleted: vec![7],
        });
        df.columns[0].expression = Some(Expr::parse("if(f > 1, len(s), 0)").unwrap());
        df.columns[4].backup_datetime_str = Some(vec![Some("2026-12-08 10:00".into()), None, None]);

        assert_same(&round_trip(&df), &df);
    }

    #[test]
    fn an_empty_sheet_comes_back_empty() {
        assert_same(&round_trip(&DataFrame::empty()), &DataFrame::empty());

        let no_rows = df!("a" => Vec::<i64>::new(), "b" => Vec::<String>::new()).unwrap();
        let df = crate::data::io::wrap_polars_df(no_rows).unwrap();
        assert_same(&round_trip(&df), &df);
    }

    /// The longest formula `Expr::parse` takes, on the stack of the main thread: a tree too
    /// deep for the format would take the app down on the way back to the sheet.
    #[test]
    fn the_longest_formula_survives() {
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(|| {
                let mut df = crate::data::io::wrap_polars_df(df!("a" => [1i64]).unwrap()).unwrap();
                df.columns[0].expression = Some(Expr::parse(&vec!["a"; 1001].join(" + ")).unwrap());
                assert_same(&round_trip(&df), &df);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
