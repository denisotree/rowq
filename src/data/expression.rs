use crate::data::temporal;
use jiff::civil::{Date, DateTime, Time};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A runtime value produced by evaluating an [`Expr`] against a data row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Number(f64),
    String(String),
    Boolean(bool),
    Date(Date),
    Datetime(DateTime),
    Null,
}

impl Value {
    /// Coerce to `f64`.  Strings are parsed; booleans map to `1.0`/`0.0`;
    /// `Null`, `Date`, and `Datetime` return `None`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::String(s) => s.parse().ok(),
            Value::Boolean(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    /// The boolean value.  Text `true`/`false` counts, as text that reads as a number
    /// counts for [`Value::as_f64`]: a text column of them is still a condition.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Boolean(b) => Some(*b),
            Value::String(s) => s.parse().ok(),
            _ => None,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Number(n) => write!(f, "{}", n),
            Value::String(s) => write!(f, "{}", s),
            Value::Boolean(b) => write!(f, "{}", b),
            Value::Date(d) => f.write_str(&temporal::date_text(*d)),
            Value::Datetime(dt) => f.write_str(&temporal::datetime_text(*dt)),
            Value::Null => write!(f, "Null"),
        }
    }
}

/// Simple expression AST for computed columns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Expr {
    /// Reference to a column by name — resolved at evaluation time.
    ColumnRef(String),
    /// Literal value
    Literal(Value),
    /// Binary operation: left op right.
    BinOp {
        op: Op,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// A built-in function call, e.g. `len(name)` or `round(price, 2)`.
    FunctionCall { name: String, args: Vec<Expr> },
    /// Ternary conditional: `if cond then then_branch else else_branch`.
    If {
        cond: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    /// Membership test: `left in (v1, v2, ...)`.  Evaluates to a boolean.
    InList { left: Box<Expr>, list: Vec<Expr> },
    /// Logical negation: `not cond`.
    Not(Box<Expr>),
    /// Whether a value is missing.
    ///
    /// Not expressible as `x == null`: in three-valued logic that comparison is
    /// itself null, never true, so a filter built on it matches nothing.
    IsNull(Box<Expr>),
}

/// Binary operator for [`Expr::BinOp`] nodes in the expression AST.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    NotEq,
    Lt,
    Gt,
    Leq,
    Geq,
    /// Logical conjunction — binds tighter than `Or`, looser than a comparison.
    And,
    /// Logical disjunction — the loosest binding of all.
    Or,
}

// ── Parser ──────────────────────────────────────────────────────────────────────
// Recursive descent parser, loosest binding first.
// Grammar:
//   expr       → or
//   or         → and ('or' and)*
//   and        → not ('and' not)*
//   not        → 'not' not | comparison
//   comparison → term_add (('<'|'>'|'=='|'!='|'<='|'>=') term_add | 'in' '(' list ')')*
//   term_add   → term_mul (('+' | '-') term_mul)*
//   term_mul   → factor (('*' | '/') factor)*
//   factor     → NUMBER | STRING | COLUMN_NAME | call | '(' expr ')'

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    StringLit(String),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    Comma,
    Eq,
    NotEq,
    Lt,
    Gt,
    Leq,
    Geq,
    In,
    And,
    Or,
    Not,
}

/// Every function the expression language knows, with how many arguments it takes
/// (fewest, most).  Checked when an expression is parsed: a name missing from here used
/// to evaluate to a column of NULLs with no error, and a wrong count could panic.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("concat", 1, usize::MAX),
    ("split", 2, 2),
    ("substring", 3, 3),
    ("len", 1, 1),
    ("contains", 2, 2),
    ("text", 1, 1),
    ("if", 3, 3),
    ("sum", 1, 1),
    ("count", 1, 1),
    ("mean", 1, 1),
    ("min", 1, 1),
    ("max", 1, 1),
    ("year", 1, 1),
    ("month", 1, 1),
    ("day", 1, 1),
    ("hour", 1, 1),
    ("minute", 1, 1),
    ("date", 1, 1),
    ("date_format", 2, 2),
    ("today", 0, 0),
    ("now", 0, 0),
    ("abs", 1, 1),
    ("round", 1, 2),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("sqrt", 1, 1),
    ("exp", 1, 1),
    ("ln", 1, 1),
    ("log10", 1, 1),
    ("log", 2, 2),
    ("regexp_replace", 3, 3),
    ("regexp_extract", 2, 3),
    ("from_epoch", 2, 2),
    ("time_bucket", 2, 2),
    ("json_get", 2, 2),
];

/// `json_get`'s path: a literal in quotes that [`crate::data::json_cols::path_steps`]
/// accepts.
fn json_path_of(arg: &Expr) -> Result<(String, Vec<crate::data::json_cols::Step>), String> {
    match arg {
        Expr::Literal(Value::String(p)) => {
            crate::data::json_cols::path_steps(p).map(|steps| (p.clone(), steps))
        }
        _ => Err("json_get() needs its path in quotes, as \"$.country_code\"".to_string()),
    }
}

/// Which kind of time a sub-expression produces, when the frame's types say.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Temporal {
    Date,
    Datetime,
}

/// Whether a sub-expression is text on both paths alike — a text column, a string
/// literal, or a function that returns text — so a text function over it gives the same
/// characters vectorised as row by row.  (A number turned into text is formatted
/// differently by the two, so those stay row by row.)
fn is_text(e: &Expr, schema: Option<&polars::prelude::Schema>) -> bool {
    match e {
        Expr::Literal(Value::String(_)) => true,
        Expr::ColumnRef(name) => matches!(
            schema.and_then(|s| s.get(name.as_str())),
            Some(polars::prelude::DataType::String)
        ),
        Expr::FunctionCall { name, .. } => matches!(
            name.as_str(),
            "regexp_replace" | "regexp_extract" | "concat" | "substring" | "split"
        ),
        _ => false,
    }
}

/// A value as the text the row-by-row path makes of it.  A datetime cast to text
/// carries its unit's fraction (`11:10:00.000`); `%.f` shows one only when
/// there is one, as the table does.
fn as_text(
    e: &Expr,
    schema: Option<&polars::prelude::Schema>,
) -> Result<polars::lazy::dsl::Expr, String> {
    use polars::prelude::DataType;
    let x = e.to_polars_expr_with(schema)?;
    // Seconds have a fraction as a rule, and the two engines write one differently.
    if schema.is_some_and(|s| {
        has_elapsed(e, s) && output_type(&x, s).is_none_or(|t| t.is_primitive_numeric())
    }) {
        return Err(
            "a length of time is a number of seconds here; its text is made row by row, in a \
             computed column"
                .to_string(),
        );
    }
    let float = matches!(e, Expr::ColumnRef(name)
        if matches!(schema.and_then(|s| s.get(name.as_str())), Some(DataType::Float32 | DataType::Float64)));
    Ok(match temporal_kind(e, schema) {
        Some(Temporal::Datetime) => x.dt().to_string("%Y-%m-%d %H:%M:%S%.f"),
        // A whole float without its `.0`, as the row-by-row path writes one.
        _ if float => polars::lazy::dsl::when(
            x.clone().eq(x.clone().floor()).and(
                x.clone()
                    .abs()
                    .lt(polars::lazy::dsl::lit(9_007_199_254_740_992.0)),
            ),
        )
        .then(x.clone().cast(DataType::Int64).cast(DataType::String))
        .otherwise(x.cast(DataType::String)),
        _ => x.cast(DataType::String),
    })
}

/// Whether a text function can be vectorised over `e`: text, or a date or datetime,
/// which [`as_text`] writes as the row-by-row path does.  A number is written
/// differently by the two engines, so a regex over one runs row by row.
fn reads_as_text(e: &Expr, schema: Option<&polars::prelude::Schema>) -> bool {
    is_text(e, schema) || temporal_kind(e, schema).is_some()
}

/// A whole-number literal at least zero, for `substring`'s start and length.
fn count_literal(e: &Expr) -> Option<u64> {
    match e {
        Expr::Literal(Value::Number(n)) if *n >= 0.0 && n.is_finite() => Some(*n as u64),
        _ => None,
    }
}

/// Whether `e` comes out as a date or a datetime, told by its form: the one place that
/// knows, so that a moment is one wherever it stands. [`moment_type`] adds the unit.
fn temporal_kind(e: &Expr, schema: Option<&polars::prelude::Schema>) -> Option<Temporal> {
    use polars::prelude::DataType;
    #[cfg(test)]
    work::visit();
    let kind = |e: &Expr| temporal_kind(e, schema);
    match e {
        Expr::Literal(Value::Date(_)) => Some(Temporal::Date),
        Expr::Literal(Value::Datetime(_)) => Some(Temporal::Datetime),
        Expr::If {
            then_branch,
            else_branch,
            ..
        } => match (kind(then_branch), kind(else_branch)) {
            // Polars makes one column of a date and a datetime: of datetimes.
            (Some(a), Some(b)) if a != b => Some(Temporal::Datetime),
            (a, b) => a.or(b),
        },
        // Moved by a number it is what it was; a moment less a moment is a number.
        Expr::BinOp { op, left, right } => match (op, kind(left), kind(right)) {
            (Op::Add | Op::Sub, moved @ Some(_), None) | (Op::Add, None, moved @ Some(_)) => moved,
            _ => None,
        },
        Expr::ColumnRef(name) => match schema?.get(name.as_str())? {
            DataType::Date => Some(Temporal::Date),
            DataType::Datetime(_, _) => Some(Temporal::Datetime),
            _ => None,
        },
        Expr::FunctionCall { name, args } => match name.as_str() {
            "from_epoch" => Some(Temporal::Datetime),
            "date" if temporal_kind(args.first()?, schema).is_some() => Some(Temporal::Date),
            "time_bucket" | "min" | "max" => temporal_kind(args.first()?, schema),
            "mean" => temporal_kind(args.first()?, schema).map(|_| Temporal::Datetime),
            _ => None,
        },
        _ => None,
    }
}

/// [`output_type`], read off `e` where its form tells: a column, or a cast, which every
/// moved moment ends with. Polars reads the whole of `e` to answer, so a chain that asked
/// it at each link would take time by the square of its length. A cast of what cannot run
/// has a type here; the formula around it fails to run all the same.
fn type_of(
    e: &polars::lazy::dsl::Expr,
    schema: &polars::prelude::Schema,
) -> Option<polars::prelude::DataType> {
    use polars::lazy::dsl::{DataTypeExpr, Expr};
    match e {
        Expr::Column(name) => schema.get(name).cloned(),
        Expr::Cast {
            dtype: DataTypeExpr::Literal(dtype),
            ..
        } => Some(dtype.clone()),
        _ => output_type(e, schema),
    }
}

/// The type of `e`, lowered to `lowered`, when it is a date or a datetime.
fn moment_type(
    e: &Expr,
    lowered: &polars::lazy::dsl::Expr,
    schema: &polars::prelude::Schema,
) -> Option<polars::prelude::DataType> {
    use polars::prelude::DataType;
    // A date literal is lowered to its midnight, but counts as a date.
    if matches!(e, Expr::Literal(Value::Date(_))) {
        return Some(DataType::Date);
    }
    temporal_kind(e, Some(schema))
        .and_then(|_| type_of(lowered, schema))
        .filter(|t| matches!(t, DataType::Date | DataType::Datetime(..)))
}

/// What lowering a formula costs, counted rather than timed: a clock measures the load of
/// the machine too.
#[cfg(test)]
mod work {
    use std::cell::Cell;

    thread_local! {
        static VISITS: Cell<usize> = const { Cell::new(0) };
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    /// A step into a part of the formula, by any function that walks one.
    pub fn visit() {
        VISITS.set(VISITS.get() + 1);
    }

    /// `e` is handed to Polars, which reads the whole of it.
    pub fn ask(e: &polars::lazy::dsl::Expr) {
        ASKED.set(ASKED.get() + e.into_iter().count());
    }

    /// The steps, and the size of all Polars was handed, since the last call.
    pub fn take() -> (usize, usize) {
        (VISITS.take(), ASKED.take())
    }
}

/// Whether `found` holds for `e` or any part of it.
fn any_part(e: &Expr, found: &dyn Fn(&Expr) -> bool) -> bool {
    #[cfg(test)]
    work::visit();
    let has = |e: &Expr| any_part(e, found);
    found(e)
        || match e {
            Expr::ColumnRef(_) | Expr::Literal(_) => false,
            Expr::BinOp { left, right, .. } => has(left) || has(right),
            Expr::FunctionCall { args, .. } => args.iter().any(has),
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => has(cond) || has(then_branch) || has(else_branch),
            Expr::InList { left, list } => has(left) || list.iter().any(has),
            Expr::Not(inner) | Expr::IsNull(inner) => has(inner),
        }
}

/// Whether a length of time takes part in `e`: a difference of moments, or a column of
/// durations.
fn has_elapsed(e: &Expr, schema: &polars::prelude::Schema) -> bool {
    use polars::prelude::DataType;
    any_part(e, &|e| match e {
        Expr::ColumnRef(name) => {
            matches!(schema.get(name.as_str()), Some(DataType::Duration(_)))
        }
        Expr::BinOp {
            op: Op::Sub,
            left,
            right,
        } => {
            temporal_kind(left, Some(schema)).is_some()
                && temporal_kind(right, Some(schema)).is_some()
        }
        _ => false,
    })
}

/// Whether `e` asks about the whole table, which the row-by-row path cannot answer.
fn has_aggregate(e: &Expr) -> bool {
    any_part(
        e,
        &|e| matches!(e, Expr::FunctionCall { name, .. } if matches!(name.as_str(), "sum" | "count" | "mean" | "min" | "max")),
    )
}

/// `l / r` as floats, rounded once, as the row-by-row path divides. Polars turns a division
/// by a single value into a multiplication by its reciprocal, which is off in the last digit
/// for one value in three; by a column of them it divides.
/// A division by zero is NULL, as it is there.
fn quotient(l: polars::lazy::dsl::Expr, r: polars::lazy::dsl::Expr) -> polars::lazy::dsl::Expr {
    use polars::prelude::{ChunkApply, ChunkFullNull, DataType, Field, Float64Chunked, IntoColumn};
    l.cast(DataType::Float64).map_many(
        |sides| {
            let l = sides[0].f64()?;
            let r = sides[1].f64()?.apply(|v| v.filter(|v| *v != 0.0));
            let out = match (r.len(), r.get(0)) {
                (1, Some(divisor)) => l.apply_values(|v| v / divisor),
                (1, None) => Float64Chunked::full_null(l.name().clone(), l.len()),
                _ => l / &r,
            };
            Ok(out.into_column())
        },
        &[r.cast(DataType::Float64)],
        |_, fields| Ok(Field::new(fields[0].name().clone(), DataType::Float64)),
    )
}

/// How many ticks of a column of durations make a second.
fn ticks_per_second(unit: polars::prelude::TimeUnit) -> f64 {
    use polars::prelude::TimeUnit;
    match unit {
        TimeUnit::Nanoseconds => 1e9,
        TimeUnit::Microseconds => 1e6,
        TimeUnit::Milliseconds => 1e3,
    }
}

/// How many nanoseconds one tick of a date or a datetime is.
fn tick_nanos(dtype: &polars::prelude::DataType) -> i128 {
    use polars::prelude::{DataType, TimeUnit};
    match dtype {
        DataType::Date => 86_400_000_000_000,
        DataType::Datetime(TimeUnit::Milliseconds, _) => 1_000_000,
        DataType::Datetime(TimeUnit::Microseconds, _) => 1_000,
        _ => 1,
    }
}

/// `l - r` over two moments, as a number: days between dates, seconds otherwise. A number
/// at once, for Polars' own `Duration` enters any formula around it as a count of ticks.
///
/// One function of both sides rather than a formula over them: a formula names a side more
/// than once, and doubles in size with each level of a nested one.
fn moments_apart(
    (l, lt): (polars::lazy::dsl::Expr, polars::prelude::DataType),
    (r, rt): (polars::lazy::dsl::Expr, polars::prelude::DataType),
) -> polars::lazy::dsl::Expr {
    use polars::prelude::{arity, DataType, Field, Float64Chunked, IntoColumn};
    let in_days = lt == DataType::Date && rt == DataType::Date;
    let (per_l, per_r) = (tick_nanos(&lt), tick_nanos(&rt));
    // Through the type first: a date literal is a datetime here.
    let ticks = |x: polars::lazy::dsl::Expr, t| x.cast(t).cast(DataType::Int64);
    ticks(l, lt).map_many(
        move |sides| {
            let apart: Float64Chunked = arity::broadcast_binary_elementwise(
                sides[0].i64()?,
                sides[1].i64()?,
                |l: Option<i64>, r: Option<i64>| {
                    let (l, r) = (i128::from(l?), i128::from(r?));
                    Some(if in_days {
                        (l - r) as f64
                    } else {
                        temporal::seconds_of(l * per_l - r * per_r)
                    })
                },
            );
            Ok(apart.with_name(sides[0].name().clone()).into_column())
        },
        &[ticks(r, rt)],
        |_, fields| Ok(Field::new(fields[0].name().clone(), DataType::Float64)),
    )
}

/// A moment moved by a number, forward or `back`, as the row-by-row path moves it: a date
/// by whole days, a datetime by seconds to the microsecond. NULL past what Polars can show,
/// and for a number that is not one.
fn moved(
    moment: polars::lazy::dsl::Expr,
    dtype: polars::prelude::DataType,
    by: polars::lazy::dsl::Expr,
    back: bool,
) -> polars::lazy::dsl::Expr {
    use polars::prelude::{arity, DataType, Field, Int64Chunked, IntoColumn, TimeUnit};
    let sign = if back { -1.0 } else { 1.0 };
    let per_tick = tick_nanos(&dtype);
    // In microseconds, which hold any fraction added, unless the column is finer.
    let out = match &dtype {
        DataType::Datetime(TimeUnit::Milliseconds, zone) => {
            DataType::Datetime(TimeUnit::Microseconds, zone.clone())
        }
        other => other.clone(),
    };
    let per_out = tick_nanos(&out);
    let last = i128::from(POLARS_LAST_SECOND) * 1_000_000_000;
    moment
        .cast(dtype.clone())
        .cast(DataType::Int64)
        .map_many(
            move |sides| {
                let moved: Int64Chunked = arity::broadcast_binary_elementwise(
                    sides[0].i64()?,
                    sides[1].f64()?,
                    |start: Option<i64>, by: Option<f64>| {
                        let (start, by) = (i128::from(start?) * per_tick, by? * sign);
                        let (step, scale) = if dtype == DataType::Date {
                            (by.trunc(), per_tick)
                        } else {
                            ((by * 1e6).round(), 1_000)
                        };
                        if step.is_nan() || step.abs() >= i64::MAX as f64 {
                            return None;
                        }
                        let end = start + step as i128 * scale;
                        (end.abs() <= last)
                            .then(|| i64::try_from(end / per_out).ok())
                            .flatten()
                    },
                );
                Ok(moved.with_name(sides[0].name().clone()).into_column())
            },
            &[by.cast(DataType::Float64)],
            |_, fields| Ok(Field::new(fields[0].name().clone(), DataType::Int64)),
        )
        // A date is 32 bits, and holds every day within `last`.
        .cast(if out == DataType::Date {
            DataType::Int32
        } else {
            DataType::Int64
        })
        .cast(out)
}

/// `left + right` or `left - right` where a moment takes part: the difference of two, or
/// one moved by a number. `None` for any other sum, which is Polars' own; so is a moment and
/// a number with no length of time or aggregate about them, which Polars refuses and the
/// row-by-row path answers.
fn moment_arithmetic(
    op: Op,
    (left, l): (&Expr, &polars::lazy::dsl::Expr),
    (right, r): (&Expr, &polars::lazy::dsl::Expr),
    schema: &polars::prelude::Schema,
) -> Option<polars::lazy::dsl::Expr> {
    let can_move =
        |by: &Expr| has_elapsed(by, schema) || has_aggregate(left) || has_aggregate(right);
    let kind = |e: &Expr| temporal_kind(e, Some(schema)).is_some();
    // By form first: the types are Polars' to tell, and it reads the whole of a side for one.
    let possible = match (kind(left), kind(right)) {
        (true, true) => true,
        (true, false) => can_move(right),
        (false, true) => op == Op::Add && can_move(left),
        (false, false) => false,
    };
    if !possible {
        return None;
    }
    let moves = |by: &Expr, x: &polars::lazy::dsl::Expr| {
        can_move(by) && type_of(x, schema).is_some_and(|t| t.is_primitive_numeric())
    };
    match (moment_type(left, l, schema), moment_type(right, r, schema)) {
        (Some(lt), Some(rt)) if op == Op::Sub => {
            Some(moments_apart((l.clone(), lt), (r.clone(), rt)))
        }
        (Some(lt), None) if moves(right, r) => Some(moved(l.clone(), lt, r.clone(), op == Op::Sub)),
        (None, Some(rt)) if op == Op::Add && moves(left, l) => {
            Some(moved(r.clone(), rt, l.clone(), false))
        }
        _ => None,
    }
}

/// `from_epoch`'s unit: `"s"`, `"ms"`, `"us"` or `"ns"`, in quotes.
fn epoch_unit_of(arg: &Expr) -> Result<crate::data::column::EpochUnit, String> {
    match arg {
        Expr::Literal(Value::String(u)) => {
            crate::data::column::EpochUnit::parse(u).ok_or_else(|| {
                format!(
                    "from_epoch(): unit is \"s\", \"ms\", \"us\" or \"ns\", got {:?}",
                    u
                )
            })
        }
        _ => Err(
            "from_epoch() needs its unit in quotes: \"s\", \"ms\", \"us\" or \"ns\"".to_string(),
        ),
    }
}

/// `time_bucket`'s width: a whole number of seconds, minutes, hours or days in quotes,
/// as `"10m"`, `"1h"`, `"1d"`, and no wider than a datetime spans.  Returned in the
/// form Polars reads.
fn bucket_of(arg: &Expr) -> Result<String, String> {
    match arg {
        Expr::Literal(Value::String(w)) if w.is_ascii() && bucket_nanos(w).is_some() => {
            Ok(w.clone())
        }
        _ => Err(
            "time_bucket() takes a width in quotes: a whole number of s, m, h or d, as \"10m\" or \"1h\", \
             no wider than about 290 years"
                .to_string(),
        ),
    }
}

/// The bucket width in nanoseconds; `None` for a width that is not one, or does not
/// fit a datetime.
fn bucket_nanos(w: &str) -> Option<i64> {
    let (n, unit) = w.split_at(w.len().checked_sub(1)?);
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: i64 = n.parse().ok().filter(|v| *v > 0)?;
    n.checked_mul(match unit {
        "s" => 1_000_000_000,
        "m" => 60_000_000_000,
        "h" => 3_600_000_000_000,
        "d" => 86_400_000_000_000,
        _ => return None,
    })
}

/// The last second Polars can show, `+262142-12-31 23:59:59`: past it, it panics. Its
/// limit, not the one of the dates the row-by-row path computes with, which is year 9999.
const POLARS_LAST_SECOND: i64 = 8_210_266_876_799;

/// `integral`: `x` is whole numbers already, scaled and cast in integers — a float
/// holds only 15–16 digits, and a nanosecond epoch has 19.
/// The type a Polars expression comes out as over a table of `schema` — run on one
/// with no rows, so nothing is read.  `None` when it cannot run on those types.
pub(crate) fn output_type(
    e: &polars::lazy::dsl::Expr,
    schema: &polars::prelude::Schema,
) -> Option<polars::prelude::DataType> {
    #[cfg(test)]
    work::ask(e);
    let out =
        polars::prelude::IntoLazy::lazy(polars::prelude::DataFrame::empty_with_schema(schema))
            .select([e.clone().alias("__out")])
            .collect()
            .ok()?;
    out.columns().first().map(|c| c.dtype().clone())
}

pub(crate) fn epoch_to_datetime(
    x: polars::lazy::dsl::Expr,
    unit: crate::data::column::EpochUnit,
    integral: bool,
) -> polars::lazy::dsl::Expr {
    use crate::data::column::EpochUnit;
    use polars::prelude::{DataType, RoundMode, TimeUnit};
    let whole = |e: polars::lazy::dsl::Expr| {
        if integral {
            e.cast(DataType::Int64)
        } else {
            e.cast(DataType::Float64)
                .round(0, RoundMode::HalfAwayFromZero)
                .cast(DataType::Int64)
        }
    };
    let x = if integral { x.cast(DataType::Int64) } else { x };
    // A count of ticks past what a datetime can hold is NULL — beyond it Polars cannot
    // show the value, and panics trying.
    let held = |ticks: polars::lazy::dsl::Expr, per_second: i64| {
        let most = POLARS_LAST_SECOND * per_second;
        polars::lazy::dsl::when(ticks.clone().abs().lt_eq(polars::lazy::dsl::lit(most)))
            .then(ticks)
            .otherwise(polars::lazy::dsl::lit(polars::prelude::Null {}).cast(DataType::Int64))
    };
    match unit {
        EpochUnit::Seconds if integral => (held(x, 1) * polars::lazy::dsl::lit(1000i64))
            .cast(DataType::Datetime(TimeUnit::Milliseconds, None)),
        EpochUnit::Seconds => held(whole(x * polars::lazy::dsl::lit(1000.0)), 1000)
            .cast(DataType::Datetime(TimeUnit::Milliseconds, None)),
        EpochUnit::Millis => {
            held(whole(x), 1000).cast(DataType::Datetime(TimeUnit::Milliseconds, None))
        }
        EpochUnit::Micros => {
            held(whole(x), 1_000_000).cast(DataType::Datetime(TimeUnit::Microseconds, None))
        }
        EpochUnit::Nanos => whole(x).cast(DataType::Datetime(TimeUnit::Nanoseconds, None)),
    }
}

/// The pattern argument of a regex function: a text literal that compiles.
fn regex_literal(name: &str, arg: &Expr) -> Result<regex::Regex, String> {
    let Expr::Literal(Value::String(pattern)) = arg else {
        return Err(format!(
            "{}() needs the pattern as a text literal in quotes",
            name
        ));
    };
    regex::Regex::new(pattern).map_err(|e| format!("{}(): bad pattern: {}", name, e))
}

/// `regexp_replace`'s replacement with `\1` turned into `${1}`, the form the regex
/// engine (and Polars, which uses it) reads; `$1` and `${name}` pass through.
fn replacement_of(name: &str, arg: &Expr) -> Result<String, String> {
    let Expr::Literal(Value::String(rep)) = arg else {
        return Err(format!(
            "{}() needs the replacement as a text literal in quotes",
            name
        ));
    };
    static BACKREF: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let backref = BACKREF.get_or_init(|| regex::Regex::new(r"\\(\d+)").unwrap());
    Ok(backref.replace_all(rep, "$${$1}").into_owned())
}

/// `regexp_extract`'s group: a whole-number literal the pattern actually has.
fn group_of(args: &[Expr], re: &regex::Regex) -> Result<usize, String> {
    let group = match args.get(2) {
        None => 0,
        Some(Expr::Literal(Value::Number(n))) if n.fract() == 0.0 && *n >= 0.0 => *n as usize,
        Some(_) => {
            return Err(
                "regexp_extract()'s group is a whole number literal, 0 for the whole match"
                    .to_string(),
            )
        }
    };
    if group >= re.captures_len() {
        return Err(format!(
            "regexp_extract(): the pattern has {} group(s), so there is no group {}",
            re.captures_len() - 1,
            group
        ));
    }
    Ok(group)
}

/// `round()`'s places: a whole-number literal, as in `rowq_calc`.
fn round_places(args: &[Expr]) -> Result<i32, String> {
    match args.get(1) {
        None => Ok(0),
        Some(Expr::Literal(Value::Number(n))) if n.fract() == 0.0 && n.abs() <= 28.0 => {
            Ok(*n as i32)
        }
        Some(_) => {
            Err("round()'s second argument is a whole number of places, -28 to 28".to_string())
        }
    }
}

/// Half away from zero, as a person rounds and as `rowq_calc` does.
fn round_half_away(x: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (x * scale).round() / scale
}

/// A result outside the function's domain — NaN, or an infinity — is NULL, not a number.
fn finite_or_null(e: polars::lazy::dsl::Expr) -> polars::lazy::dsl::Expr {
    use polars::lazy::dsl::{lit, when};
    when(e.clone().is_finite())
        .then(e)
        .otherwise(lit(polars::prelude::Null {}))
}

impl Expr {
    /// Parse an expression string into an AST.
    pub fn parse(input: &str) -> Result<Expr, String> {
        let tokens = tokenize(input)?;
        if tokens.is_empty() {
            return Err("Empty expression".to_string());
        }
        if depth_of(&tokens) > MAX_DEPTH {
            return Err(
                "The expression is too deeply nested; split it into several columns, or \
                 write a long chain of `or` as `in (…)`"
                    .to_string(),
            );
        }
        let mut parser = Parser { tokens, pos: 0 };
        let expr = parser.parse_expr()?;
        if parser.pos < parser.tokens.len() {
            return Err(format!("Unexpected token at position {}", parser.pos));
        }
        expr.check_functions()?;
        Ok(expr)
    }

    /// Refuse a function the language does not have, or one called with the wrong
    /// number of arguments — before anything is evaluated.
    fn check_functions(&self) -> Result<(), String> {
        match self {
            Expr::FunctionCall { name, args } => {
                let Some(&(_, fewest, most)) = FUNCTIONS.iter().find(|(n, _, _)| n == name) else {
                    let names: Vec<&str> = FUNCTIONS.iter().map(|(n, _, _)| *n).collect();
                    return Err(format!(
                        "Unknown function '{}'. Available: {}",
                        name,
                        names.join(", ")
                    ));
                };
                if args.len() < fewest || args.len() > most {
                    let wanted = if fewest == most {
                        format!("{}", fewest)
                    } else if most == usize::MAX {
                        format!("at least {}", fewest)
                    } else {
                        format!("{} to {}", fewest, most)
                    };
                    return Err(format!(
                        "'{}' takes {} argument{}, got {}",
                        name,
                        wanted,
                        if fewest == 1 && most == 1 { "" } else { "s" },
                        args.len()
                    ));
                }
                match name.as_str() {
                    "regexp_replace" => {
                        regex_literal(name, &args[1])?;
                        replacement_of(name, &args[2])?;
                    }
                    "regexp_extract" => {
                        let re = regex_literal(name, &args[1])?;
                        group_of(args, &re)?;
                    }
                    "from_epoch" => {
                        epoch_unit_of(&args[1])?;
                    }
                    "contains" if matches!(args.get(1), Some(Expr::Literal(Value::String(_)))) => {
                        regex_literal(name, &args[1])?;
                    }
                    "time_bucket" => {
                        bucket_of(&args[1])?;
                    }
                    "json_get" => {
                        json_path_of(&args[1])?;
                    }
                    "round" => {
                        round_places(args)?;
                    }
                    // A pattern that is not one is refused here rather than answered
                    // with NULLs on one path and an error on the other.
                    "date_format" => {
                        if let Some(Expr::Literal(Value::String(fmt))) = args.get(1) {
                            if !temporal::is_pattern(fmt) {
                                return Err(format!(
                                    "date_format(): '{}' holds a directive that is not one; \
                                     see the strftime directives, as %Y-%m-%d %H:%M",
                                    fmt
                                ));
                            }
                        }
                    }
                    _ => {}
                }
                args.iter().try_for_each(|a| a.check_functions())
            }
            Expr::BinOp { left, right, .. } => {
                left.check_functions()?;
                right.check_functions()
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.check_functions()?;
                then_branch.check_functions()?;
                else_branch.check_functions()
            }
            Expr::InList { left, list } => {
                left.check_functions()?;
                list.iter().try_for_each(|e| e.check_functions())
            }
            Expr::Not(inner) | Expr::IsNull(inner) => inner.check_functions(),
            Expr::ColumnRef(_) | Expr::Literal(_) => Ok(()),
        }
    }

    /// Refuse text that arithmetic can only turn into NULL.
    ///
    /// `"3" * 1` is a real conversion and stays; `"К выплате" * 1` is someone reaching
    /// for a column and getting a string literal, which Polars answers with a column of
    /// nulls and no error at all — the worst thing a query engine can do.  Only the
    /// arithmetic operators are checked: a string against `==` or `in` is the ordinary
    /// way to compare, whatever the columns happen to be called.
    /// Every column the expression reads, by name.
    pub fn columns(&self) -> Vec<&str> {
        let mut found = Vec::new();
        self.collect_columns(&mut found);
        found
    }

    fn collect_columns<'a>(&'a self, found: &mut Vec<&'a str>) {
        match self {
            Expr::ColumnRef(name) => found.push(name),
            Expr::Literal(_) => {}
            Expr::BinOp { left, right, .. } => {
                left.collect_columns(found);
                right.collect_columns(found);
            }
            Expr::FunctionCall { args, .. } => args.iter().for_each(|a| a.collect_columns(found)),
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.collect_columns(found);
                then_branch.collect_columns(found);
                else_branch.collect_columns(found);
            }
            Expr::InList { left, list } => {
                left.collect_columns(found);
                list.iter().for_each(|e| e.collect_columns(found));
            }
            Expr::Not(e) | Expr::IsNull(e) => e.collect_columns(found),
        }
    }

    pub fn check_text_arithmetic(&self, is_column: &dyn Fn(&str) -> bool) -> Result<(), String> {
        let complain = |s: &String| -> Result<(), String> {
            if s.parse::<f64>().is_ok() {
                return Ok(());
            }
            Err(if is_column(s) {
                format!(
                    "'{}' in double quotes is a text literal, not the column of that \
                     name — arithmetic on it can only produce NULL. Write it in \
                     backticks: `{}`",
                    s, s
                )
            } else {
                format!(
                    "'{}' is text and cannot be part of a calculation. If a column is \
                     meant, write its name in backticks: `{}`",
                    s, s
                )
            })
        };
        match self {
            Expr::BinOp { op, left, right } => {
                if matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div) {
                    for side in [left, right] {
                        if let Expr::Literal(Value::String(s)) = side.as_ref() {
                            complain(s)?;
                        }
                    }
                }
                left.check_text_arithmetic(is_column)?;
                right.check_text_arithmetic(is_column)
            }
            Expr::FunctionCall { args, .. } => args
                .iter()
                .try_for_each(|a| a.check_text_arithmetic(is_column)),
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                cond.check_text_arithmetic(is_column)?;
                then_branch.check_text_arithmetic(is_column)?;
                else_branch.check_text_arithmetic(is_column)
            }
            Expr::InList { left, list } => {
                left.check_text_arithmetic(is_column)?;
                list.iter()
                    .try_for_each(|e| e.check_text_arithmetic(is_column))
            }
            Expr::Not(inner) | Expr::IsNull(inner) => inner.check_text_arithmetic(is_column),
            Expr::ColumnRef(_) | Expr::Literal(_) => Ok(()),
        }
    }

    /// The expression as a Polars one; `Err` when it is not supported there, which
    /// sends the caller to the row-by-row path.  The column types of the frame let the
    /// date functions lower too: `hour(ts)` on a datetime column is vectorised, while
    /// on text it still parses row by row.
    pub fn to_polars_expr_with(
        &self,
        schema: Option<&polars::prelude::Schema>,
    ) -> Result<polars::lazy::dsl::Expr, String> {
        #[cfg(test)]
        work::visit();
        match self {
            Expr::ColumnRef(name) => {
                let x = crate::data::column_expr(name.as_str());
                // A length of time is a number of seconds, as a difference of moments is.
                use polars::prelude::DataType;
                Ok(match schema.and_then(|s| s.get(name.as_str())) {
                    Some(DataType::Duration(unit)) => quotient(
                        x.cast(DataType::Int64),
                        polars::lazy::dsl::lit(ticks_per_second(*unit)),
                    ),
                    _ => x,
                })
            }
            Expr::Literal(val) => match val {
                // An integral value is emitted as an integer. JSON has a single
                // number type, so an id arrives here as `f64`; comparing it
                // against an Int64 column promotes the column to float, and
                // above 2^53 neighbouring ids stop being distinguishable.
                Value::Number(n) if n.fract() == 0.0 && n.abs() <= i64::MAX as f64 => {
                    Ok(polars::lazy::dsl::lit(*n as i64))
                }
                Value::Number(n) => Ok(polars::lazy::dsl::lit(*n)),
                Value::String(s) => Ok(polars::lazy::dsl::lit(s.clone())),
                Value::Boolean(b) => Ok(polars::lazy::dsl::lit(*b)),
                Value::Date(d) => Ok(date_literal(*d)),
                // In microseconds: a nanosecond literal, Polars' own, cannot hold a moment
                // past 2262 or before 1677, and an SCD's `9999-12-31` is one.
                Value::Datetime(dt) => Ok(polars::lazy::dsl::lit(temporal::micros(*dt)).cast(
                    polars::prelude::DataType::Datetime(
                        polars::prelude::TimeUnit::Microseconds,
                        None,
                    ),
                )),
                Value::Null => Ok(polars::lazy::dsl::lit(polars::prelude::Null {})),
            },
            Expr::BinOp { op, left, right } => {
                let l = left.to_polars_expr_with(schema)?;
                let r = right.to_polars_expr_with(schema)?;
                if let (Op::Add | Op::Sub, Some(schema)) = (op, schema) {
                    if let Some(made) = moment_arithmetic(*op, (left, &l), (right, &r), schema) {
                        return Ok(made);
                    }
                }
                Ok(match op {
                    Op::Add => l + r,
                    Op::Sub => l - r,
                    Op::Mul => l * r,
                    Op::Div => quotient(l, r),
                    Op::Eq => l.eq(r),
                    Op::NotEq => l.neq(r),
                    Op::Lt => l.lt(r),
                    Op::Gt => l.gt(r),
                    Op::Leq => l.lt_eq(r),
                    Op::Geq => l.gt_eq(r),
                    Op::And => l.and(r),
                    Op::Or => l.or(r),
                })
            }
            Expr::Not(inner) => Ok(inner.to_polars_expr_with(schema)?.not()),
            Expr::IsNull(inner) => Ok(inner.to_polars_expr_with(schema)?.is_null()),
            // An IN list as a Series holds numbers and text. Any other is so many
            // equalities: a date is lowered against the column's own unit, a column
            // is compared row by row, and a NULL in it leaves a miss NULL.
            Expr::InList { left, list }
                if !list
                    .iter()
                    .all(|e| matches!(e, Expr::Literal(Value::Number(_) | Value::String(_)))) =>
            {
                list.iter()
                    .map(|item| {
                        Expr::BinOp {
                            op: Op::Eq,
                            left: left.clone(),
                            right: Box::new(item.clone()),
                        }
                        .to_polars_expr_with(schema)
                    })
                    .reduce(|a, b| Ok(a?.or(b?)))
                    .unwrap_or_else(|| Ok(polars::lazy::dsl::lit(false)))
            }
            Expr::InList { left, list } => {
                let l = left.to_polars_expr_with(schema)?;
                // Whole numbers as integers, as a literal on its own is: an integer
                // column compared as floats loses its neighbours past 2^53.
                let whole = list.iter().all(|e| match e {
                    Expr::Literal(Value::Number(n)) => {
                        n.fract() == 0.0 && n.abs() <= i64::MAX as f64
                    }
                    _ => true,
                });
                let mut polars_list = Vec::new();
                for item in list {
                    polars_list.push(match item {
                        Expr::Literal(Value::Number(n)) if whole => {
                            polars::prelude::AnyValue::Int64(*n as i64)
                        }
                        Expr::Literal(Value::Number(n)) => polars::prelude::AnyValue::Float64(*n),
                        Expr::Literal(Value::String(s)) => {
                            polars::prelude::AnyValue::StringOwned(s.clone().into())
                        }
                        _ => return Err("an IN list of numbers and text only".to_string()),
                    });
                }
                let s = polars::prelude::Series::from_any_values("".into(), &polars_list, true)
                    .map_err(|e| e.to_string())?;
                Ok(l.is_in(polars::lazy::dsl::lit(s).implode(true), false))
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = cond.to_polars_expr_with(schema)?;
                let t = then_branch.to_polars_expr_with(schema)?;
                let e = else_branch.to_polars_expr_with(schema)?;
                Ok(polars::lazy::dsl::when(c).then(t).otherwise(e))
            }
            Expr::FunctionCall { name, args } => match name.as_str() {
                "len" if args.len() == 1 => Ok(args[0]
                    .to_polars_expr_with(schema)?
                    .str()
                    .len_chars()
                    .cast(polars::prelude::DataType::Int64)),
                "sum" if args.len() == 1 => Ok(args[0]
                    .to_polars_expr_with(schema)?
                    .sum()
                    .cast(polars::prelude::DataType::Float64)),
                "count" if args.len() == 1 => Ok(args[0]
                    .to_polars_expr_with(schema)?
                    .count()
                    .cast(polars::prelude::DataType::Float64)),
                "mean" | "max" | "min" if args.len() == 1 => {
                    let x = args[0].to_polars_expr_with(schema)?;
                    // Of moments it is a moment: as a float it would be a count of ticks.
                    let moment = schema.is_some_and(|s| moment_type(&args[0], &x, s).is_some());
                    let x = match name.as_str() {
                        "mean" => x.mean(),
                        "max" => x.max(),
                        _ => x.min(),
                    };
                    Ok(if moment {
                        x
                    } else {
                        x.cast(polars::prelude::DataType::Float64)
                    })
                }
                // Casting to text so a value of any type can be compared with
                // a string — polars refuses `numeric == ""` outright.
                "text" if args.len() == 1 => as_text(&args[0], schema),
                // The pattern has to be a literal: a per-row regex would mean
                // recompiling it for every row, and no caller wants that.
                "contains" if args.len() == 2 => match &args[1] {
                    Expr::Literal(Value::String(pattern)) => Ok(as_text(&args[0], schema)?
                        .str()
                        .contains(polars::lazy::dsl::lit(pattern.clone()), true)),
                    _ => {
                        Err("contains() needs a literal pattern as its second argument".to_string())
                    }
                },
                "abs" | "round" | "floor" | "ceil" | "sqrt" | "exp" | "ln" | "log10" | "log" => {
                    let x = args[0]
                        .to_polars_expr_with(schema)?
                        .cast(polars::prelude::DataType::Float64);
                    let e = std::f64::consts::E;
                    Ok(finite_or_null(match name.as_str() {
                        "abs" => x.abs(),
                        "round" => {
                            let places = round_places(args)?;
                            let mode = polars::prelude::RoundMode::HalfAwayFromZero;
                            if places >= 0 {
                                // Polars' own kernel: no division the optimiser could turn
                                // into a multiplication by 0.1 in one engine and not another.
                                x.round(places as u32, mode)
                            } else {
                                let scale = polars::lazy::dsl::lit(10f64.powi(places));
                                (x * scale.clone()).round(0, mode) / scale
                            }
                        }
                        "floor" => x.floor(),
                        "ceil" => x.ceil(),
                        "sqrt" => x.sqrt(),
                        "exp" => x.exp(),
                        "ln" => x.log(polars::lazy::dsl::lit(e)),
                        "log10" => x.log(polars::lazy::dsl::lit(10.0)),
                        _ => {
                            let base = args[1]
                                .to_polars_expr_with(schema)?
                                .cast(polars::prelude::DataType::Float64);
                            quotient(
                                x.log(polars::lazy::dsl::lit(e)),
                                base.log(polars::lazy::dsl::lit(e)),
                            )
                        }
                    }))
                }
                "regexp_replace" if reads_as_text(&args[0], schema) => {
                    let pattern = regex_literal(name, &args[1])?;
                    let rep = replacement_of(name, &args[2])?;
                    Ok(as_text(&args[0], schema)?.str().replace_all(
                        polars::lazy::dsl::lit(pattern.as_str().to_string()),
                        polars::lazy::dsl::lit(rep),
                        false,
                    ))
                }
                "regexp_extract" if reads_as_text(&args[0], schema) => {
                    let pattern = regex_literal(name, &args[1])?;
                    let group = group_of(args, &pattern)?;
                    Ok(as_text(&args[0], schema)?
                        .str()
                        .extract(polars::lazy::dsl::lit(pattern.as_str().to_string()), group))
                }
                "substring" if is_text(&args[0], schema) => {
                    match (count_literal(&args[1]), count_literal(&args[2])) {
                        (Some(start), Some(len)) => {
                            Ok(args[0].to_polars_expr_with(schema)?.str().slice(
                                polars::lazy::dsl::lit(start as i64),
                                polars::lazy::dsl::lit(len),
                            ))
                        }
                        _ => Err(
                            "substring() with a computed start or length runs row by row".into(),
                        ),
                    }
                }
                "concat" if args.iter().all(|a| is_text(a, schema)) => {
                    let parts = args
                        .iter()
                        .map(|a| {
                            a.to_polars_expr_with(schema)
                                .map(|e| e.fill_null(polars::lazy::dsl::lit("")))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(polars::lazy::dsl::concat_str(parts, "", false))
                }
                "split" if is_text(&args[0], schema) => match &args[1] {
                    Expr::Literal(Value::String(delim)) => Ok(args[0]
                        .to_polars_expr_with(schema)?
                        .str()
                        .split(polars::lazy::dsl::lit(delim.clone()))
                        .list()
                        .first()),
                    _ => Err("split() with a computed delimiter runs row by row".into()),
                },
                "date" if temporal_kind(&args[0], schema).is_some() => {
                    Ok(args[0].to_polars_expr_with(schema)?.dt().date())
                }
                "json_get" if is_text(&args[0], schema) => {
                    let (path, _) = json_path_of(&args[1])?;
                    Ok(args[0]
                        .to_polars_expr_with(schema)?
                        .str()
                        .json_path_match(polars::lazy::dsl::lit(path)))
                }
                "from_epoch" => {
                    let unit = epoch_unit_of(&args[1])?;
                    let x = args[0].to_polars_expr_with(schema)?;
                    // Whole numbers stay in integers: what the argument is, asked of
                    // a frame with the columns and no rows.
                    let integral = schema
                        .and_then(|s| output_type(&x, s))
                        .is_some_and(|t| t.is_integer());
                    Ok(epoch_to_datetime(x, unit, integral))
                }
                "time_bucket" if temporal_kind(&args[0], schema).is_some() => {
                    let every = bucket_of(&args[1])?;
                    let dt = args[0].to_polars_expr_with(schema)?;
                    Ok(dt.dt().truncate(polars::lazy::dsl::lit(every)))
                }
                "year" | "month" | "day" | "hour" | "minute" | "date_format"
                    if temporal_kind(&args[0], schema).is_some() =>
                {
                    let kind = temporal_kind(&args[0], schema).unwrap_or(Temporal::Date);
                    let d = args[0].to_polars_expr_with(schema)?;
                    let int = polars::prelude::DataType::Int64;
                    match name.as_str() {
                        "year" => Ok(d.dt().year().cast(int)),
                        "month" => Ok(d.dt().month().cast(int)),
                        "day" => Ok(d.dt().day().cast(int)),
                        // A date has no time of day; the row path answers NULL for it.
                        "hour" | "minute" if kind == Temporal::Date => {
                            Err(format!("{}() of a date is NULL row by row", name))
                        }
                        "hour" => Ok(d.dt().hour().cast(int)),
                        "minute" => Ok(d.dt().minute().cast(int)),
                        _ => match &args[1] {
                            Expr::Literal(Value::String(fmt)) => Ok(d.dt().strftime(fmt)),
                            _ => Err("date_format() needs its pattern in quotes".to_string()),
                        },
                    }
                }
                "year" | "month" | "day" | "hour" | "minute" | "today" | "now" | "date_format" => {
                    Err(format!("Function '{}' requires slow-path evaluation", name))
                }
                _ => Err(format!(
                    "Function '{}' not supported in fast evaluation mode",
                    name
                )),
            },
        }
    }

    /// Evaluate the expression for a specific row.
    pub fn eval(
        &self,
        row_idx: usize,
        col_lookup: &HashMap<&str, usize>,
        df: &crate::data::dataframe::DataFrame,
    ) -> Value {
        match self {
            Expr::Literal(v) => v.clone(),
            Expr::Not(inner) => match inner.eval(row_idx, col_lookup, df).as_bool() {
                Some(b) => Value::Boolean(!b),
                None => Value::Null,
            },
            Expr::IsNull(inner) => {
                Value::Boolean(inner.eval(row_idx, col_lookup, df) == Value::Null)
            }
            // A text column is text: read by its look, `007` became 7 and `nan` NaN.
            Expr::ColumnRef(name) => {
                use polars::prelude::{AnyValue, DataType};
                let Some(&col_idx) = col_lookup.get(name.as_str()) else {
                    return Value::Null;
                };
                if df.is_null_physical(row_idx, col_idx) {
                    return Value::Null;
                }
                let column = df.df.columns().get(col_idx);
                match column.map(|c| c.dtype()) {
                    Some(DataType::String) => Value::String(df.get_physical(row_idx, col_idx)),
                    // A length of time is a number of seconds; shown, it is `500ms`.
                    Some(DataType::Duration(_)) => match column.map(|c| c.get(row_idx)) {
                        Some(Ok(AnyValue::Duration(ticks, unit))) => {
                            Value::Number(ticks as f64 / ticks_per_second(unit))
                        }
                        _ => Value::Null,
                    },
                    _ => infer(&df.get_physical(row_idx, col_idx)),
                }
            }
            Expr::BinOp { op, left, right } => {
                let l = left.eval(row_idx, col_lookup, df);
                let r = right.eval(row_idx, col_lookup, df);

                // 1. String Concatenation overloaded to +
                if matches!(op, Op::Add) {
                    if let (Value::String(s1), Value::String(s2)) = (&l, &r) {
                        return Value::String(format!("{}{}", s1, s2));
                    }
                }

                // Text that reads as a date takes part in date arithmetic as one.
                let (l, r) = if matches!(op, Op::Add | Op::Sub) {
                    (as_temporal(l), as_temporal(r))
                } else {
                    (l, r)
                };

                // 2. Date Math
                match op {
                    Op::Add => {
                        if let (Value::Date(d), Value::Number(days)) = (&l, &r) {
                            return add_days(*d, *days);
                        }
                        if let (Value::Number(days), Value::Date(d)) = (&l, &r) {
                            return add_days(*d, *days);
                        }
                        if let (Value::Datetime(dt), Value::Number(secs)) = (&l, &r) {
                            return add_seconds(*dt, *secs);
                        }
                        if let (Value::Number(secs), Value::Datetime(dt)) = (&l, &r) {
                            return add_seconds(*dt, *secs);
                        }
                    }
                    Op::Sub => {
                        if let (Value::Date(d), Value::Number(days)) = (&l, &r) {
                            return add_days(*d, -*days);
                        }
                        if let (Value::Date(d1), Value::Date(d2)) = (&l, &r) {
                            return Value::Number(days_between(*d1, *d2));
                        }
                        if let (Value::Datetime(dt), Value::Number(secs)) = (&l, &r) {
                            return add_seconds(*dt, -*secs);
                        }
                        if let (Value::Datetime(dt1), Value::Datetime(dt2)) = (&l, &r) {
                            return Value::Number(temporal::seconds_between(*dt1, *dt2));
                        }
                        // A date beside a datetime is the moment it starts.
                        if let (Value::Datetime(dt1), Value::Datetime(dt2)) =
                            (at_midnight(&l), at_midnight(&r))
                        {
                            return Value::Number(temporal::seconds_between(dt1, dt2));
                        }
                    }
                    _ => {}
                }

                // 3. Comparisons
                match op {
                    // A missing value neither equals nor differs from anything.
                    Op::Eq | Op::NotEq if l == Value::Null || r == Value::Null => {
                        return Value::Null;
                    }
                    Op::Eq => {
                        return Value::Boolean(values_equal(&l, &r));
                    }
                    Op::NotEq => {
                        return Value::Boolean(!values_equal(&l, &r));
                    }
                    Op::Lt => return compare_ordered(&l, &r, std::cmp::Ordering::Less, false),
                    Op::Gt => return compare_ordered(&l, &r, std::cmp::Ordering::Greater, false),
                    Op::Leq => return compare_ordered(&l, &r, std::cmp::Ordering::Less, true),
                    Op::Geq => return compare_ordered(&l, &r, std::cmp::Ordering::Greater, true),
                    // Only a genuine boolean counts. A non-boolean operand makes
                    // the whole clause Null rather than quietly reading as false,
                    // so `not (x and y)` cannot turn a broken comparison into a
                    // confident answer.
                    // SQL's three-valued logic, as Polars has it: false decides an
                    // `and` and true an `or` whatever the other side is.
                    Op::And => {
                        return match (l.as_bool(), r.as_bool()) {
                            (Some(false), _) | (_, Some(false)) => Value::Boolean(false),
                            (Some(true), Some(true)) => Value::Boolean(true),
                            _ => Value::Null,
                        }
                    }
                    Op::Or => {
                        return match (l.as_bool(), r.as_bool()) {
                            (Some(true), _) | (_, Some(true)) => Value::Boolean(true),
                            (Some(false), Some(false)) => Value::Boolean(false),
                            _ => Value::Null,
                        }
                    }
                    _ => {}
                }

                // 4. Numeric Math
                if let (Some(n1), Some(n2)) = (l.as_f64(), r.as_f64()) {
                    match op {
                        Op::Add => Value::Number(n1 + n2),
                        Op::Sub => Value::Number(n1 - n2),
                        Op::Mul => Value::Number(n1 * n2),
                        Op::Div => {
                            if n2 == 0.0 {
                                Value::Null
                            } else {
                                Value::Number(n1 / n2)
                            }
                        }
                        _ => Value::Null,
                    }
                } else {
                    Value::Null
                }
            }
            Expr::InList { left, list } => {
                let l = left.eval(row_idx, col_lookup, df);
                // An unknown value is in no list, nor out of one.
                if matches!(l, Value::Null) {
                    return Value::Null;
                }
                // Nor is it known to be out of a list with an unknown value in it.
                let mut missed = Value::Boolean(false);
                for item in list {
                    match item.eval(row_idx, col_lookup, df) {
                        Value::Null => missed = Value::Null,
                        item if values_equal(&l, &item) => return Value::Boolean(true),
                        _ => {}
                    }
                }
                missed
            }
            Expr::FunctionCall { name, args } => {
                let mut evaluated_args: Vec<Value> = args
                    .iter()
                    .map(|a| a.eval(row_idx, col_lookup, df))
                    .collect();
                // A date read from a text column.
                if matches!(
                    name.as_str(),
                    "year" | "month" | "day" | "hour" | "minute" | "date_format"
                ) {
                    if let Some(first) = evaluated_args.first_mut() {
                        *first = as_temporal(std::mem::replace(first, Value::Null));
                    }
                }

                match name.as_str() {
                    "text" if evaluated_args.len() == 1 => match &evaluated_args[0] {
                        Value::Null => Value::Null,
                        other => Value::String(other.to_string()),
                    },
                    // A missing value matches nothing; as text it was `Null`.
                    "contains" if evaluated_args[0] == Value::Null => Value::Null,
                    "contains" if evaluated_args.len() == 2 => {
                        match cached_regex(&evaluated_args[1].to_string()) {
                            Some(re) => Value::Boolean(re.is_match(&evaluated_args[0].to_string())),
                            // A malformed pattern is Null, not false — a bad
                            // regex is not the same answer as "no match".
                            None => Value::Null,
                        }
                    }
                    "concat" => {
                        // A missing value adds nothing.
                        let result: String = evaluated_args.iter().filter_map(text_of).collect();
                        Value::String(result)
                    }
                    "split" => {
                        // Returns first part temporarily (to keep Value simple)
                        if evaluated_args.len() == 2 {
                            if let (Some(s), Value::String(delim)) =
                                (text_of(&evaluated_args[0]), &evaluated_args[1])
                            {
                                return Value::String(
                                    s.split(delim).next().unwrap_or("").to_string(),
                                );
                            }
                        }
                        Value::Null
                    }
                    "substring" => {
                        if evaluated_args.len() == 3 {
                            if let (Some(s), Value::Number(start), Value::Number(len)) = (
                                text_of(&evaluated_args[0]),
                                &evaluated_args[1],
                                &evaluated_args[2],
                            ) {
                                let st = *start as usize;
                                let ln = *len as usize;
                                let chars: String = s.chars().skip(st).take(ln).collect();
                                return Value::String(chars);
                            }
                        }
                        Value::Null
                    }
                    "len" => {
                        if evaluated_args.len() == 1 {
                            return match text_of(&evaluated_args[0]) {
                                Some(s) => Value::Number(s.chars().count() as f64),
                                None => Value::Null,
                            };
                        }
                        Value::Null
                    }
                    "if" => {
                        // Expecting 3 arguments
                        if args.len() == 3 {
                            let cond = args[0].eval(row_idx, col_lookup, df);
                            if let Some(b) = cond.as_bool() {
                                if b {
                                    return args[1].eval(row_idx, col_lookup, df);
                                } else {
                                    return args[2].eval(row_idx, col_lookup, df);
                                }
                            }
                        }
                        Value::Null
                    }
                    "year" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Date(d) => return Value::Number(d.year() as f64),
                                Value::Datetime(dt) => return Value::Number(dt.year() as f64),
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    "month" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Date(d) => return Value::Number(d.month() as f64),
                                Value::Datetime(dt) => return Value::Number(dt.month() as f64),
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    "day" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Date(d) => return Value::Number(d.day() as f64),
                                Value::Datetime(dt) => return Value::Number(dt.day() as f64),
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    "hour" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Datetime(dt) => return Value::Number(dt.hour() as f64),
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    "minute" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Datetime(dt) => return Value::Number(dt.minute() as f64),
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    "abs" | "round" | "floor" | "ceil" | "sqrt" | "exp" | "ln" | "log10"
                    | "log" => {
                        let Some(x) = evaluated_args[0].as_f64() else {
                            return Value::Null;
                        };
                        let out = match name.as_str() {
                            "abs" => x.abs(),
                            "round" => match round_places(args) {
                                Ok(places) => round_half_away(x, places),
                                Err(_) => return Value::Null,
                            },
                            "floor" => x.floor(),
                            "ceil" => x.ceil(),
                            "sqrt" => x.sqrt(),
                            "exp" => x.exp(),
                            "ln" => x.ln(),
                            "log10" => x.log10(),
                            _ => match evaluated_args[1].as_f64() {
                                Some(base) => x.ln() / base.ln(),
                                None => return Value::Null,
                            },
                        };
                        if out.is_finite() {
                            Value::Number(out)
                        } else {
                            Value::Null
                        }
                    }
                    "regexp_replace" | "regexp_extract" => {
                        let Some(text) = text_of(&evaluated_args[0]) else {
                            return Value::Null;
                        };
                        // Parsing already checked the literal compiles; this reuses the
                        // compiled pattern rather than building it again for every row.
                        let Expr::Literal(Value::String(pattern)) = &args[1] else {
                            return Value::Null;
                        };
                        let Some(re) = cached_regex(pattern) else {
                            return Value::Null;
                        };
                        if name == "regexp_replace" {
                            match replacement_of(name, &args[2]) {
                                Ok(rep) => {
                                    Value::String(re.replace_all(&text, rep.as_str()).into_owned())
                                }
                                Err(_) => Value::Null,
                            }
                        } else {
                            let Ok(group) = group_of(args, &re) else {
                                return Value::Null;
                            };
                            re.captures(&text)
                                .and_then(|c| c.get(group))
                                .map_or(Value::Null, |m| Value::String(m.as_str().to_string()))
                        }
                    }
                    "json_get" => {
                        let (Some(cell), Ok((_, steps))) =
                            (text_of(&evaluated_args[0]), json_path_of(&args[1]))
                        else {
                            return Value::Null;
                        };
                        crate::data::json_cols::get_text(&cell, &steps)
                            .map_or(Value::Null, Value::String)
                    }
                    "from_epoch" => {
                        let (Some(x), Ok(unit)) =
                            (evaluated_args[0].as_f64(), epoch_unit_of(&args[1]))
                        else {
                            return Value::Null;
                        };
                        // As Polars does it: round to the unit (to milliseconds for
                        // seconds), then scale in integers, so 13-digit milliseconds do
                        // not lose their last digits to a float.
                        use crate::data::column::EpochUnit;
                        let (count, scale) = match unit {
                            EpochUnit::Seconds => ((x * 1000.0).round(), 1_000_000i64),
                            other => (x.round(), other.nanos()),
                        };
                        if !count.is_finite() || count.abs() >= i64::MAX as f64 {
                            return Value::Null;
                        }
                        // In i128 nanoseconds: an i64 of them ends in 2262.
                        from_nanos(count as i128 * scale as i128)
                    }
                    "time_bucket" => {
                        let Some(step) = bucket_of(&args[1]).ok().and_then(|w| bucket_nanos(&w))
                        else {
                            return Value::Null;
                        };
                        const DAY: i64 = 86_400_000_000_000;
                        match &evaluated_args[0] {
                            Value::Datetime(dt) => {
                                let ns = temporal::nanos(*dt);
                                from_nanos(ns - ns.rem_euclid(step as i128))
                            }
                            // A date is a whole day: a width of whole days buckets it, a
                            // narrower one leaves it as it is — as Polars does.
                            Value::Date(d) if step % DAY == 0 => {
                                let past = i64::from(temporal::days(*d)).rem_euclid(step / DAY);
                                temporal::add_days(*d, -past).map_or(Value::Null, Value::Date)
                            }
                            Value::Date(d) => Value::Date(*d),
                            _ => Value::Null,
                        }
                    }
                    // UTC, as every datetime column is held and shown.
                    "today" => Value::Date(temporal::now().date()),
                    "now" => Value::Datetime(temporal::now()),
                    "date_format" => {
                        if evaluated_args.len() == 2 {
                            if let (Value::String(fmt), v) =
                                (&evaluated_args[1], &evaluated_args[0])
                            {
                                let text = match v {
                                    Value::Date(d) => temporal::format(fmt, *d, None),
                                    Value::Datetime(dt) => {
                                        temporal::format(fmt, dt.date(), Some(dt.time()))
                                    }
                                    _ => None,
                                };
                                return text.map_or(Value::Null, Value::String);
                            }
                        }
                        Value::Null
                    }
                    "date" => {
                        if evaluated_args.len() == 1 {
                            match &evaluated_args[0] {
                                Value::Datetime(dt) => return Value::Date(dt.date()),
                                Value::Date(d) => return Value::Date(*d),
                                Value::String(s) => {
                                    return temporal::parse_date_part(s)
                                        .map_or(Value::Null, Value::Date)
                                }
                                _ => return Value::Null,
                            }
                        }
                        Value::Null
                    }
                    _ => Value::Null,
                }
            }
            Expr::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = cond.eval(row_idx, col_lookup, df);
                if c.as_bool() == Some(true) {
                    then_branch.eval(row_idx, col_lookup, df)
                } else {
                    else_branch.eval(row_idx, col_lookup, df)
                }
            }
        }
    }
}

/// A value as the string functions see it.  A cell is typed by how it looks —
/// `2026-01-01` arrives as a date — so a function over text takes any value.
fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        v => Some(v.to_string()),
    }
}

/// What a cell's text reads as: a number, a boolean, a date or a datetime, NULL when
/// empty, text otherwise.
fn infer(text: &str) -> Value {
    if let Ok(n) = text.parse::<f64>() {
        Value::Number(n)
    } else if let Ok(b) = text.parse::<bool>() {
        Value::Boolean(b)
    } else if let Some(t) = parse_temporal(text) {
        t
    } else if text.is_empty() {
        Value::Null
    } else {
        Value::String(text.to_string())
    }
}

/// `date + days`, or NULL past the calendar's range or for a number that is not one.
fn add_days(d: Date, days: f64) -> Value {
    if days.is_nan() {
        return Value::Null;
    }
    temporal::add_days(d, days as i64).map_or(Value::Null, Value::Date)
}

/// `datetime + seconds`, or NULL past the calendar's range or for a number that is not one.
/// The seconds count to the microsecond: a float of them holds no finer part reliably, and
/// `0.1 + 0.2` would leave its noise in the column.
fn add_seconds(dt: DateTime, secs: f64) -> Value {
    let micros = (secs * 1e6).round();
    if !micros.is_finite() || micros.abs() >= i64::MAX as f64 {
        return Value::Null;
    }
    from_nanos(temporal::nanos(dt) + micros as i128 * 1_000)
}

/// Days from `b` to `a`.
fn days_between(a: Date, b: Date) -> f64 {
    f64::from(temporal::days(a) - temporal::days(b))
}

/// A date for Polars to compare a column with: the moment it starts. In microseconds, as
/// a datetime literal is: in nanoseconds a column's `9999-12-31` compared as NULL.
fn date_literal(d: Date) -> polars::lazy::dsl::Expr {
    use polars::prelude::{Scalar, TimeUnit};
    let midnight = temporal::micros(d.to_datetime(Time::midnight()));
    polars::lazy::dsl::lit(Scalar::new_datetime(midnight, TimeUnit::Microseconds, None))
}

/// Text that reads as a date or a datetime, as one; any other value unchanged.  A
/// text column stays text until an operation needs a date from it.
fn as_temporal(v: Value) -> Value {
    if let Value::String(s) = &v {
        if let Some(t) = parse_temporal(s) {
            return t;
        }
    }
    v
}

/// `==` for the interpreter.  Text meets a number as a number when it reads as one
/// (`"007" == 7`), and a date as a date; everything else compares as it is.
fn values_equal(l: &Value, r: &Value) -> bool {
    match (l, r) {
        (Value::String(s), Value::Number(n)) | (Value::Number(n), Value::String(s)) => {
            s.parse::<f64>().is_ok_and(|x| x == *n)
        }
        (Value::String(_), Value::Date(_) | Value::Datetime(_))
        | (Value::Date(_) | Value::Datetime(_), Value::String(_)) => {
            as_temporal(l.clone()) == as_temporal(r.clone())
        }
        (Value::Date(_), Value::Datetime(_)) | (Value::Datetime(_), Value::Date(_)) => {
            at_midnight(l) == at_midnight(r)
        }
        _ => l == r,
    }
}

/// The moment `ns` nanoseconds from the epoch, or NULL past what a datetime holds.
fn from_nanos(ns: i128) -> Value {
    temporal::from_nanos(ns).map_or(Value::Null, Value::Datetime)
}

/// A date as the moment it starts, so it compares with a datetime as Polars compares
/// them; anything else as it is.
fn at_midnight(v: &Value) -> Value {
    match v {
        Value::Date(d) => Value::Datetime(d.to_datetime(Time::midnight())),
        other => other.clone(),
    }
}

type Compiled = Option<std::sync::Arc<regex::Regex>>;
static REGEXES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Compiled>>> =
    std::sync::OnceLock::new();
/// Patterns kept: one read from a column is a pattern per distinct cell.
const REGEXES_KEPT: usize = 256;

/// A pattern compiled once, however many rows ask for it.  The row-by-row path used to
/// compile the same regex again on every row.  `None` for a pattern that does not
/// compile.  Shared, not cloned: a cloned `Regex` starts its match caches over.
fn cached_regex(pattern: &str) -> Option<std::sync::Arc<regex::Regex>> {
    use std::collections::HashMap;
    use std::sync::Arc;
    let mut cache = REGEXES
        .get_or_init(|| std::sync::Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = cache.get(pattern) {
        return hit.clone();
    }
    // ponytail: starts over when full rather than evicting the oldest.
    if cache.len() >= REGEXES_KEPT {
        cache.clear();
    }
    let compiled = regex::Regex::new(pattern).ok().map(Arc::new);
    cache.insert(pattern.to_string(), compiled.clone());
    compiled
}

/// A date (`YYYY-MM-DD`) or a datetime in one of the forms a cell takes.
pub(crate) fn parse_temporal(text: &str) -> Option<Value> {
    if let Some(d) = temporal::parse_date(text) {
        return Some(Value::Date(d));
    }
    // With an offset, the instant in UTC: the columns it is compared with are held so.
    temporal::parse_offset_datetime(text)
        .or_else(|| temporal::parse_datetime(text))
        .map(Value::Datetime)
}

/// How deep a formula may nest. Parsing, evaluating and dropping one all recurse, and
/// past the end of the stack the process dies instead of answering.
const MAX_DEPTH: usize = 1000;

/// What one parenthesis adds to [`depth_of`]: the parser goes through every level of
/// precedence for it, where an operator costs a single node.
const PAREN_DEPTH: usize = 5;

/// The depth of the tree `tokens` parse into, found without recursion, with
/// [`PAREN_DEPTH`] for each parenthesis on the way down.
///
/// A chain of one operator leans on itself, a level for each; its operands, like list
/// items and arguments, lie side by side, and only the deepest of them counts.
fn depth_of(tokens: &[Token]) -> usize {
    /// Precedence levels, loosest first: or, and, not, comparison, `+ -`, `* /`, unary minus.
    const UNARY: usize = 6;

    /// What is open between two parentheses, since the last comma.
    #[derive(Default)]
    struct Level {
        /// Operators in the current chain of each precedence, and its deepest operand.
        chains: [(usize, usize); UNARY + 1],
        /// The depth of the parenthesis just closed.
        atom: usize,
        /// The deepest list item or argument before the last comma.
        items: usize,
    }
    impl Level {
        /// Ends the chains of precedence `from` and tighter, and gives their depth.
        fn close(&mut self, from: usize) -> usize {
            self.chains[from..].iter_mut().rev().fold(
                std::mem::take(&mut self.atom),
                |depth, chain| {
                    let (operators, deepest) = std::mem::take(chain);
                    operators + deepest.max(depth)
                },
            )
        }
        fn finish(&mut self) -> usize {
            self.items.max(self.close(0))
        }
    }

    let mut outer: Vec<Level> = Vec::new();
    let mut level = Level::default();
    let mut after_operand = false;
    for token in tokens {
        let precedence = match token {
            Token::Number(_) | Token::StringLit(_) | Token::Ident(_) => {
                after_operand = true;
                continue;
            }
            Token::LParen => {
                outer.push(std::mem::take(&mut level));
                after_operand = false;
                continue;
            }
            Token::RParen => {
                let depth = level.finish() + PAREN_DEPTH;
                // One too many is the parser's to report.
                level = outer.pop().unwrap_or_default();
                level.atom = level.atom.max(depth);
                after_operand = true;
                continue;
            }
            Token::Comma => {
                level.items = level.finish();
                after_operand = false;
                continue;
            }
            Token::Or => 0,
            Token::And => 1,
            Token::Not => 2,
            Token::Plus => 4,
            Token::Minus if after_operand => 4,
            Token::Star | Token::Slash => 5,
            Token::Minus => UNARY,
            Token::Eq
            | Token::NotEq
            | Token::Lt
            | Token::Gt
            | Token::Leq
            | Token::Geq
            | Token::In => 3,
        };
        let operand = level.close(precedence + 1);
        let (operators, deepest) = &mut level.chains[precedence];
        *operators += 1;
        *deepest = operand.max(*deepest);
        after_operand = false;
    }
    // Parentheses left open still recurse before the parser finds the end missing.
    while let Some(mut parent) = outer.pop() {
        parent.atom = parent.atom.max(level.finish() + PAREN_DEPTH);
        level = parent;
    }
    level.finish()
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    /// expr → or
    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_or()
    }

    /// or → and ('or' and)*
    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_and()?;
        while let Some(Token::Or) = self.peek() {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::BinOp {
                op: Op::Or,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    /// and → not ('and' not)*
    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_not()?;
        while let Some(Token::And) = self.peek() {
            self.advance();
            let right = self.parse_not()?;
            left = Expr::BinOp {
                op: Op::And,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    /// not → 'not' not | comparison
    fn parse_not(&mut self) -> Result<Expr, String> {
        if let Some(Token::Not) = self.peek() {
            self.advance();
            return Ok(Expr::Not(Box::new(self.parse_not()?)));
        }
        self.parse_comparison()
    }

    /// comparison → term_add (('<' | '>' | '==' | '!=' | '<=' | '>=') term_add | 'in' '(' list ')')*
    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_term_add()?;
        loop {
            match self.peek() {
                Some(Token::Eq) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::Eq,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::NotEq) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::NotEq,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Lt) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::Lt,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Gt) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::Gt,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Leq) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::Leq,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Geq) => {
                    self.advance();
                    let right = self.parse_term_add()?;
                    left = Expr::BinOp {
                        op: Op::Geq,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::In) => {
                    self.advance();
                    if let Some(Token::LParen) = self.peek() {
                        self.advance();
                        let mut list = Vec::new();
                        if let Some(Token::RParen) = self.peek() {
                            self.advance();
                        } else {
                            loop {
                                list.push(self.parse_expr()?);
                                match self.peek() {
                                    Some(Token::Comma) => {
                                        self.advance();
                                    }
                                    Some(Token::RParen) => {
                                        self.advance();
                                        break;
                                    }
                                    tok => {
                                        return Err(format!("Expected ',' or ')', got {:?}", tok))
                                    }
                                }
                            }
                        }
                        left = Expr::InList {
                            left: Box::new(left),
                            list,
                        };
                    } else {
                        return Err("Expected '(' after 'in'".to_string());
                    }
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// term_add → term_mul (('+' | '-') term_mul)*
    fn parse_term_add(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_term_mul()?;
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.advance();
                    let right = self.parse_term_mul()?;
                    left = Expr::BinOp {
                        op: Op::Add,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Minus) => {
                    self.advance();
                    let right = self.parse_term_mul()?;
                    left = Expr::BinOp {
                        op: Op::Sub,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// term_mul → factor (('*' | '/') factor)*
    fn parse_term_mul(&mut self) -> Result<Expr, String> {
        let mut left = self.parse_factor()?;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.advance();
                    let right = self.parse_factor()?;
                    left = Expr::BinOp {
                        op: Op::Mul,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                Some(Token::Slash) => {
                    self.advance();
                    let right = self.parse_factor()?;
                    left = Expr::BinOp {
                        op: Op::Div,
                        left: Box::new(left),
                        right: Box::new(right),
                    };
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// factor → NUMBER | STRING | COLUMN_NAME | FUNCTION_CALL | '(' expr ')'
    fn parse_factor(&mut self) -> Result<Expr, String> {
        // Unary minus: `-x` is `0 - x`, which is what the user wrote down anyway, and
        // saves the AST a variant no evaluator would treat differently.  A negative
        // number is a literal of its own: `round(x, -2)` needs to see one.
        if let Some(Token::Minus) = self.peek() {
            self.advance();
            let operand = self.parse_factor()?;
            if let Expr::Literal(Value::Number(n)) = operand {
                return Ok(Expr::Literal(Value::Number(-n)));
            }
            return Ok(Expr::BinOp {
                op: Op::Sub,
                left: Box::new(Expr::Literal(Value::Number(0.0))),
                right: Box::new(operand),
            });
        }
        match self.advance() {
            Some(Token::Number(n)) => Ok(Expr::Literal(Value::Number(n))),
            Some(Token::StringLit(s)) => Ok(Expr::Literal(Value::String(s))),
            Some(Token::Ident(name)) => {
                if let Some(Token::LParen) = self.peek() {
                    // It's a function call or if condition
                    self.advance(); // consume '('
                    let mut args = Vec::new();
                    if let Some(Token::RParen) = self.peek() {
                        self.advance(); // consume ')'
                    } else {
                        loop {
                            args.push(self.parse_expr()?);
                            match self.peek() {
                                Some(Token::Comma) => {
                                    self.advance(); // consume ','
                                }
                                Some(Token::RParen) => {
                                    self.advance();
                                    break;
                                }
                                tok => return Err(format!("Expected ',' or ')', got {:?}", tok)),
                            }
                        }
                    }
                    if name == "if" && args.len() == 3 {
                        let mut args_iter = args.into_iter();
                        Ok(Expr::If {
                            cond: Box::new(args_iter.next().unwrap()),
                            then_branch: Box::new(args_iter.next().unwrap()),
                            else_branch: Box::new(args_iter.next().unwrap()),
                        })
                    } else {
                        Ok(Expr::FunctionCall { name, args })
                    }
                } else {
                    Ok(Expr::ColumnRef(name))
                }
            }
            Some(Token::LParen) => {
                let expr = self.parse_expr()?;
                match self.advance() {
                    Some(Token::RParen) => Ok(expr),
                    _ => Err("Expected closing parenthesis ')'".to_string()),
                }
            }
            Some(tok) => Err(format!("Unexpected token: {:?}", tok)),
            None => Err("Unexpected end of expression".to_string()),
        }
    }
}

// ── Tokenizer ───────────────────────────────────────────────────────────────────

/// Refuse `YYYY-MM-DD` at the start of `chars`, by its form alone. As numbers it is a
/// subtraction, and a column of dates compared with one is NULL in every row; read as a date
/// it would change what `2024-10-31` has meant. `rowq_calc` asks here too, and it subtracts
/// with the typographic minus as well.
pub(crate) fn refuse_bare_date(chars: &[char]) -> Result<(), String> {
    let form = "dddd-dd-dd";
    let Some(date) = chars.get(..form.len()) else {
        return Ok(());
    };
    let fits = date.iter().zip(form.chars()).all(|(c, f)| match f {
        'd' => c.is_ascii_digit(),
        _ => matches!(c, '-' | '−'),
    });
    let ends = !chars
        .get(form.len())
        .is_some_and(|c| c.is_ascii_digit() || *c == '.');
    if !(fits && ends) {
        return Ok(());
    }
    let date = date.iter().collect::<String>().replace('−', "-");
    Err(format!(
        "A date is written in quotes: \"{date}\". To subtract numbers, put spaces around the \
         minus signs"
    ))
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        match chars[i] {
            ' ' | '\t' => {
                i += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Leq);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Geq);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '=' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Eq);
                    i += 2;
                } else {
                    return Err(
                        "Expected '==' for equality, but got '='. Assignments are not supported."
                            .to_string(),
                    );
                }
            }
            '!' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::NotEq);
                    i += 2;
                } else {
                    return Err("Expected '!=' for inequality, but got '!'".to_string());
                }
            }
            // A column whose name has a space in it — or a dash, or anything else the
            // bare identifier rule below would stop at — is written in backticks.
            // Double quotes cannot serve: they are a string literal, and a table with a
            // column called "К выплате" would have no way to say which was meant.
            '`' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '`' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err("Unterminated `column name`".to_string());
                }
                let name: String = chars[start..i].iter().collect();
                if name.is_empty() {
                    return Err("Empty column name in backticks".to_string());
                }
                tokens.push(Token::Ident(name));
                i += 1; // consume closing backtick
            }
            '"' | '\'' => {
                let quote = chars[i];
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != quote {
                    i += 1;
                }
                if i < chars.len() {
                    let s: String = chars[start..i].iter().collect();
                    tokens.push(Token::StringLit(s));
                    i += 1; // consume closing quote
                } else {
                    return Err("Unterminated string literal".to_string());
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                refuse_bare_date(&chars[start..])?;
                let num_str: String = chars[start..i].iter().collect();
                let num: f64 = num_str
                    .parse()
                    .map_err(|_| format!("Invalid number: '{}'", num_str))?;
                tokens.push(Token::Number(num));
            }
            c if c.is_alphanumeric() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                match name.to_lowercase().as_str() {
                    "in" => tokens.push(Token::In),
                    "and" => tokens.push(Token::And),
                    "or" => tokens.push(Token::Or),
                    "not" => tokens.push(Token::Not),
                    _ => tokens.push(Token::Ident(name)),
                }
            }
            c => {
                return Err(format!("Unexpected character: '{}'", c));
            }
        }
    }

    Ok(tokens)
}

/// Returns `Value::Boolean(l op r)` for ordered comparison types.
/// `target` is `Ordering::Less` for `<`/`<=` and `Ordering::Greater` for `>`/`>=`.
/// `allow_equal` adds equality to the comparison (i.e. `<=` vs `<`).
fn compare_ordered(l: &Value, r: &Value, target: std::cmp::Ordering, allow_equal: bool) -> Value {
    let matches = |ord: std::cmp::Ordering| {
        ord == target || (allow_equal && ord == std::cmp::Ordering::Equal)
    };
    if let (Some(n1), Some(n2)) = (l.as_f64(), r.as_f64()) {
        return Value::Boolean(matches(
            n1.partial_cmp(&n2).unwrap_or(std::cmp::Ordering::Equal),
        ));
    }
    // Text against a date compares as a date when it reads as one.
    let (l, r) = match (l, r) {
        (Value::String(_), Value::Date(_) | Value::Datetime(_))
        | (Value::Date(_) | Value::Datetime(_), Value::String(_)) => {
            (as_temporal(l.clone()), as_temporal(r.clone()))
        }
        (Value::Date(_), Value::Datetime(_)) | (Value::Datetime(_), Value::Date(_)) => {
            (at_midnight(l), at_midnight(r))
        }
        _ => (l.clone(), r.clone()),
    };
    match (&l, &r) {
        (Value::String(s1), Value::String(s2)) => Value::Boolean(matches(s1.cmp(s2))),
        (Value::Date(d1), Value::Date(d2)) => Value::Boolean(matches(d1.cmp(d2))),
        (Value::Datetime(dt1), Value::Datetime(dt2)) => Value::Boolean(matches(dt1.cmp(dt2))),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::{NamedFrom, Series};

    /// `contains(text, pattern_col)` compiles a pattern per distinct cell; a server
    /// running for days keeps a bounded number of them.
    #[test]
    fn compiled_patterns_are_bounded() {
        for i in 0..REGEXES_KEPT * 3 {
            cached_regex(&format!("cell-{}", i));
        }
        let kept = REGEXES.get().unwrap().lock().unwrap().len();
        assert!(kept <= REGEXES_KEPT, "{} patterns kept", kept);
    }

    fn mock_df(data: Vec<Vec<String>>, names: Vec<&str>) -> crate::data::dataframe::DataFrame {
        let mut series_vec = Vec::new();
        for (i, col_data) in data.into_iter().enumerate() {
            series_vec.push(Series::new(names[i].into(), &col_data).into());
        }
        let df = polars::prelude::DataFrame::new_infer_height(series_vec).unwrap();
        let mut tui_df = crate::data::dataframe::DataFrame::empty();
        tui_df.df = df;
        tui_df
    }

    fn mock_int_df(data: Vec<Vec<i64>>, names: Vec<&str>) -> crate::data::dataframe::DataFrame {
        let series_vec = data
            .into_iter()
            .enumerate()
            .map(|(i, col_data)| Series::new(names[i].into(), &col_data).into())
            .collect();
        let mut tui_df = crate::data::dataframe::DataFrame::empty();
        tui_df.df = polars::prelude::DataFrame::new_infer_height(series_vec).unwrap();
        tui_df
    }

    #[test]
    fn test_parse_simple_add() {
        let expr = Expr::parse("a+b").unwrap();
        let data = vec![vec![10, 20], vec![3, 7]];
        let lookup: HashMap<&str, usize> = [("a", 0), ("b", 1)].into_iter().collect();
        let df = mock_int_df(data, vec!["a", "b"]);
        assert_eq!(expr.eval(0, &lookup, &df), Value::Number(13.0));
        assert_eq!(expr.eval(1, &lookup, &df), Value::Number(27.0));
    }

    #[test]
    fn test_parse_multiply_literal() {
        let expr = Expr::parse("age*2").unwrap();
        let data = vec![vec!["25".to_string(), "30".to_string()]];
        let lookup: HashMap<&str, usize> = [("age", 0)].into_iter().collect();
        let df = mock_df(data, vec!["age"]);
        assert_eq!(expr.eval(0, &lookup, &df), Value::Number(50.0));
        assert_eq!(expr.eval(1, &lookup, &df), Value::Number(60.0));
    }

    #[test]
    fn test_parse_parentheses() {
        let expr = Expr::parse("(a+b)*c").unwrap();
        let data = vec![vec![2], vec![3], vec![4]];
        let lookup: HashMap<&str, usize> = [("a", 0), ("b", 1), ("c", 2)].into_iter().collect();
        let df = mock_int_df(data, vec!["a", "b", "c"]);
        assert_eq!(expr.eval(0, &lookup, &df), Value::Number(20.0));
    }

    #[test]
    fn test_division_by_zero() {
        let expr = Expr::parse("a/b").unwrap();
        let data = vec![vec!["10".to_string()], vec!["0".to_string()]];
        let lookup: HashMap<&str, usize> = [("a", 0), ("b", 1)].into_iter().collect();
        let df = mock_df(data, vec!["a", "b"]);
        assert_eq!(expr.eval(0, &lookup, &df), Value::Null);
    }

    #[test]
    fn test_logical_ops() {
        let expr = Expr::parse("a > b").unwrap();
        let expr_eq = Expr::parse("a == b").unwrap();
        let expr_neq = Expr::parse("a != b").unwrap();

        assert!(matches!(expr, Expr::BinOp { op: Op::Gt, .. }));
        assert!(matches!(expr_eq, Expr::BinOp { op: Op::Eq, .. }));
        assert!(matches!(expr_neq, Expr::BinOp { op: Op::NotEq, .. }));
    }

    #[test]
    fn test_string_functions() {
        let expr = Expr::parse("concat('hello', \" world\")").unwrap();
        let lookup: HashMap<&str, usize> = HashMap::new();
        let df = mock_df(vec![], vec![]);
        assert_eq!(
            expr.eval(0, &lookup, &df),
            Value::String("hello world".to_string())
        );
    }

    #[test]
    fn test_if_condition() {
        let expr = Expr::parse("if(1 > 0, 'yes', 'no')").unwrap();
        let lookup: HashMap<&str, usize> = HashMap::new();
        let df = mock_df(vec![], vec![]);
        assert_eq!(expr.eval(0, &lookup, &df), Value::String("yes".to_string()));

        let expr2 = Expr::parse("if(0 > 1, 'yes', 'no')").unwrap();
        assert_eq!(expr2.eval(0, &lookup, &df), Value::String("no".to_string()));
    }

    /// `2026-01-01` would be 2024, and a date compared with it NULL in every row.
    #[test]
    fn a_date_without_quotes_is_refused() {
        for (expr, date) in [
            ("d > 2026-01-01", "2026-01-01"),
            ("d>2024-10-31", "2024-10-31"),
            ("if(d == 2026-02-30, 1, 0)", "2026-02-30"),
            ("d in (\"2025-01-01\", 2026-01-01)", "2026-01-01"),
            ("t < 2026-01-01T10:00:00", "2026-01-01"),
        ] {
            let err = Expr::parse(expr).unwrap_err();
            assert!(err.contains(&format!("\"{date}\"")), "{expr}: {err}");
            assert!(err.contains("quotes"), "{expr}: {err}");
        }
    }

    /// Only the form of a date is refused: a subtraction is one with spaces, and with any
    /// other number of digits.
    #[test]
    fn a_subtraction_of_numbers_is_still_one() {
        let df = mock_int_df(vec![vec![5]], vec!["a"]);
        let lookup = HashMap::from([("a", 0)]);
        for (expr, want) in [
            ("2024 - 10 - 31", 1983.0),
            ("2024 -10 -31", 1983.0),
            ("2024-1-1", 2022.0),
            ("12024-10-31", 11983.0),
            ("2024-10-310", 1704.0),
            ("2024-10-31.5", 1982.5),
            ("0.2024-10-31", -40.7976),
            ("2024-10", 2014.0),
            ("a-10-10", -15.0),
        ] {
            let Value::Number(got) = Expr::parse(expr).unwrap().eval(0, &lookup, &df) else {
                panic!("{expr} is not a number");
            };
            assert!((got - want).abs() < 1e-9, "{expr}: {got}");
        }
        for quoted in ["d > \"2026-01-01\"", "d > '2026-01-01'", "`2026-01-01` > 1"] {
            assert!(Expr::parse(quoted).is_ok(), "{quoted}");
        }
    }

    #[test]
    fn test_invalid_expression() {
        assert!(Expr::parse("").is_err());
        assert!(Expr::parse("(a+b").is_err());
        assert!(Expr::parse("a++b").is_err());
        assert!(Expr::parse("a = b").is_err()); // Ensure assignment fails nicely
    }

    // ── Boolean combination ────────────────────────────────────────────────

    /// Read the boolean an expression evaluates to for one row of a frame,
    /// through the Polars path rather than the interpreter.
    fn polars_bool(expr: &str, df: &crate::data::dataframe::DataFrame, row: usize) -> Option<bool> {
        // `polars::prelude::*` brings its own `Expr`, so name ours explicitly.
        use polars::prelude::IntoLazy;
        let parsed = super::Expr::parse(expr).expect("expression must parse");
        let polars_expr = parsed
            .to_polars_expr_with(None)
            .expect("must lower to Polars");
        let out = df
            .df
            .clone()
            .lazy()
            .select([polars_expr.alias("m")])
            .collect()
            .expect("must evaluate");
        out.column("m").unwrap().bool().unwrap().get(row)
    }

    fn sample() -> crate::data::dataframe::DataFrame {
        crate::data::io::load_file(std::path::Path::new("test_data/sample.csv"), None).unwrap()
    }

    #[test]
    fn and_or_not_parse_and_lower_to_polars() {
        let df = sample();
        // Row 0 is Alice Johnson, 30, Engineering.
        assert_eq!(
            polars_bool("department == \"Engineering\" and age > 25", &df, 0),
            Some(true)
        );
        assert_eq!(
            polars_bool("department == \"HR\" or age > 25", &df, 0),
            Some(true)
        );
        assert_eq!(
            polars_bool("not (department == \"Engineering\")", &df, 0),
            Some(false)
        );
    }

    /// `or` must bind looser than `and`, so `a and b or c` reads as
    /// `(a and b) or c` — the conventional reading, and the one a user writing
    /// a filter expects.
    #[test]
    fn or_binds_looser_than_and() {
        let df = sample();
        // Row 0: Engineering, 30. The `and` clause is false (age is not > 40),
        // the trailing `or` clause is true. Under the wrong precedence —
        // a and (b or c) — this would be true as well, so pick a case that
        // separates them: false and false or true.
        assert_eq!(
            polars_bool(
                "department == \"HR\" and age > 40 or department == \"Engineering\"",
                &df,
                0
            ),
            Some(true)
        );
        // a and (b or c) would give true here; (a and b) or c gives false.
        assert_eq!(
            polars_bool("department == \"HR\" and age > 40 or age > 100", &df, 0),
            Some(false)
        );
    }

    #[test]
    fn contains_matches_a_regex_against_a_column() {
        let df = sample();
        assert_eq!(
            polars_bool("contains(name, \"^Alice\")", &df, 0),
            Some(true)
        );
        assert_eq!(polars_bool("contains(name, \"^Bob\")", &df, 0), Some(false));
    }

    /// The interpreter has to agree with the Polars path, since the TUI falls
    /// back to it for expressions Polars cannot lower.
    #[test]
    fn the_interpreter_agrees_on_boolean_combination() {
        let df = sample();
        let lookup: std::collections::HashMap<&str, usize> = df
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.as_str(), i))
            .collect();

        for (source, expected) in [
            ("department == \"Engineering\" and age > 25", true),
            ("department == \"HR\" or age > 25", true),
            ("not (department == \"Engineering\")", false),
            ("department == \"HR\" and age > 40 or age > 100", false),
            ("contains(name, \"^Alice\")", true),
        ] {
            let parsed = Expr::parse(source).expect(source);
            assert_eq!(
                parsed.eval(0, &lookup, &df).as_bool(),
                Some(expected),
                "interpreter disagrees on: {}",
                source
            );
        }
    }

    /// A non-boolean operand yields Null rather than reading as false — so a
    /// broken comparison cannot be negated into a confident answer.
    #[test]
    fn a_non_boolean_operand_makes_the_clause_null() {
        let df = sample();
        let lookup: std::collections::HashMap<&str, usize> = df
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.as_str(), i))
            .collect();

        let parsed = Expr::parse("age and department").unwrap();
        assert_eq!(parsed.eval(0, &lookup, &df), Value::Null);

        let negated = Expr::parse("not age").unwrap();
        assert_eq!(negated.eval(0, &lookup, &df), Value::Null);
    }

    #[test]
    fn a_column_name_with_a_space_is_written_in_backticks() {
        let expr = Expr::parse("`К выплате` * 1").unwrap();
        match &expr {
            Expr::BinOp { left, .. } => match left.as_ref() {
                Expr::ColumnRef(name) => assert_eq!(name, "К выплате"),
                other => panic!("{:?}", other),
            },
            other => panic!("{:?}", other),
        }
        assert!(Expr::parse("`unterminated * 1").is_err());
        assert!(Expr::parse("`` * 1").is_err());
    }

    #[test]
    fn a_leading_minus_negates() {
        // `-x` parses as `0 - x`; the shape is what the evaluator already handles.
        match Expr::parse("-quantity").unwrap() {
            Expr::BinOp {
                op: Op::Sub, left, ..
            } => match left.as_ref() {
                Expr::Literal(Value::Number(n)) => assert_eq!(*n, 0.0),
                other => panic!("{:?}", other),
            },
            other => panic!("{:?}", other),
        }
        assert!(Expr::parse("if(a > 1, b, -b)").is_ok());
        assert!(Expr::parse("3 - -2").is_ok());
    }

    #[test]
    fn text_in_arithmetic_is_refused_unless_it_is_a_number() {
        let is_col = |s: &str| s == "К выплате";
        // The conversion idiom stays.
        assert!(Expr::parse("\"3\" * 1")
            .unwrap()
            .check_text_arithmetic(&is_col)
            .is_ok());
        // Comparing against text is ordinary, whatever the columns are called.
        assert!(Expr::parse("kind == \"К выплате\"")
            .unwrap()
            .check_text_arithmetic(&is_col)
            .is_ok());
        // Reaching for a column and getting a string literal is not.
        let err = Expr::parse("\"К выплате\" * 1")
            .unwrap()
            .check_text_arithmetic(&is_col)
            .unwrap_err();
        assert!(err.contains("backticks"), "{}", err);
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }

    fn codes() -> (
        crate::data::dataframe::DataFrame,
        HashMap<&'static str, usize>,
    ) {
        let df = mock_df(
            vec![
                strings(&["007", "nan", "1e3", "A12"]),
                strings(&["2026-01-15", "2026-01-15 10:30:00", "x", "y"]),
            ],
            vec!["sku", "when"],
        );
        (df, [("sku", 0), ("when", 1)].into_iter().collect())
    }

    /// Reading a text cell by its look turned `007` into 7 and `nan` into NaN.
    #[test]
    fn a_text_column_stays_text() {
        let (df, lookup) = codes();
        let at = |e: &str, row| Expr::parse(e).unwrap().eval(row, &lookup, &df);

        assert_eq!(at("concat(sku, '|')", 0), Value::String("007|".into()));
        assert_eq!(at("concat(sku, '|')", 2), Value::String("1e3|".into()));
        assert_eq!(at("substring(sku, 0, 2)", 1), Value::String("na".into()));
        // Two texts add up to one text, as in Polars.
        assert_eq!(at("sku + sku", 0), Value::String("007007".into()));
        // Arithmetic still reads a number out of text.
        assert_eq!(at("sku * 2", 0), Value::Number(14.0));
        // Date functions and date arithmetic still read a date out of text.
        assert_eq!(at("year(when)", 0), Value::Number(2026.0));
        assert_eq!(at("hour(when)", 1), Value::Number(10.0));
        assert_eq!(
            at("date_format(when, '%Y-%m')", 0),
            Value::String("2026-01".into())
        );
        assert_eq!(
            at("when - 1", 0),
            Value::Date(jiff::civil::date(2026, 1, 14))
        );
    }

    #[test]
    fn text_meets_numbers_and_dates_on_their_terms() {
        let (df, lookup) = codes();
        let at = |e: &str, row| Expr::parse(e).unwrap().eval(row, &lookup, &df);

        assert_eq!(at("sku == 7", 0), Value::Boolean(true));
        assert_eq!(at("sku != 7", 0), Value::Boolean(false));
        assert_eq!(at("sku in (7, 8)", 0), Value::Boolean(true));
        assert_eq!(at("sku == 7", 3), Value::Boolean(false));
        assert_eq!(at("sku > 9", 2), Value::Boolean(true));
        // Text that is not a number has no order against one.
        assert_eq!(at("sku > 9", 3), Value::Null);
    }

    #[test]
    fn a_date_compares_with_text_that_reads_as_one() {
        let d = Series::new("d".into(), ["2026-01-15"])
            .cast(&polars::prelude::DataType::Date)
            .unwrap();
        let mut df = crate::data::dataframe::DataFrame::empty();
        df.df = polars::prelude::DataFrame::new_infer_height(vec![d.into()]).unwrap();
        let lookup: HashMap<&str, usize> = [("d", 0)].into_iter().collect();
        let at = |e: &str| Expr::parse(e).unwrap().eval(0, &lookup, &df);

        assert_eq!(at("d > '2026-01-01'"), Value::Boolean(true));
        assert_eq!(at("d == '2026-01-15'"), Value::Boolean(true));
        assert_eq!(at("d < 'not a date'"), Value::Null);
    }

    /// A text column of `true`/`false` (SQLite TEXT, JSON strings, a CSV column with
    /// other values mixed in) still works as a condition.
    #[test]
    fn text_true_and_false_still_work_as_conditions() {
        let df = mock_df(vec![strings(&["true", "false", "maybe"])], vec!["active"]);
        let lookup: HashMap<&str, usize> = [("active", 0)].into_iter().collect();
        let at = |e: &str, row| Expr::parse(e).unwrap().eval(row, &lookup, &df);

        assert_eq!(at("if(active, 1, 0)", 0), Value::Number(1.0));
        assert_eq!(at("if(active, 1, 0)", 1), Value::Number(0.0));
        assert_eq!(at("not active", 1), Value::Boolean(true));
        assert_eq!(at("active and 1 > 0", 0), Value::Boolean(true));
        assert_eq!(at("not active", 2), Value::Null);
    }

    /// A missing value matches no pattern: read as text it was `Null`, which `^N` found.
    #[test]
    fn contains_on_a_missing_value_is_null() {
        let name = Series::new("name".into(), [Some("Nina"), None]);
        let mut df = crate::data::dataframe::DataFrame::empty();
        df.df = polars::prelude::DataFrame::new_infer_height(vec![name.into()]).unwrap();
        let lookup: HashMap<&str, usize> = [("name", 0)].into_iter().collect();
        let at = |e: &str, row| Expr::parse(e).unwrap().eval(row, &lookup, &df);

        assert_eq!(at("contains(name, '^N')", 0), Value::Boolean(true));
        assert_eq!(at("contains(name, '^N')", 1), Value::Null);
    }

    /// Past the calendar's range there is no answer.  Unchecked arithmetic panics there,
    /// and the TUI has no boundary to catch it: the whole app went down.
    #[test]
    fn date_arithmetic_out_of_range_is_null() {
        let (df, lookup) = codes();
        let at = |e: &str, row| Expr::parse(e).unwrap().eval(row, &lookup, &df);

        assert_eq!(at("when + 1000000000", 0), Value::Null);
        assert_eq!(at("when - 1000000000", 0), Value::Null);
        assert_eq!(at("when + 100000000000000000000", 1), Value::Null);
    }

    /// A pattern that is not one has no answer.
    #[test]
    fn date_format_with_a_bad_pattern_is_refused() {
        assert!(Expr::parse("date_format(when, '%Q')").is_err());
    }

    /// A misspelt function used to evaluate to a column of NULLs with no error at all.
    #[test]
    fn an_unknown_function_is_named_with_the_available_ones() {
        let err = Expr::parse("regex_replace(a, \"x\", \"y\")").unwrap_err();
        assert!(err.contains("Unknown function 'regex_replace'"), "{}", err);
        assert!(err.contains("contains"), "{}", err);
    }

    /// `contains()` with no arguments panicked in the row-by-row evaluator.
    #[test]
    fn a_function_with_the_wrong_number_of_arguments_is_refused() {
        for e in [
            "contains()",
            "contains(a)",
            "substring(a)",
            "len(a, b)",
            "today(1)",
        ] {
            let err = Expr::parse(e).unwrap_err();
            assert!(err.contains("takes"), "{}: {}", e, err);
        }
        for e in ["concat(a)", "concat(a, b, c, d)", "today()", "if(a, 1, 2)"] {
            assert!(Expr::parse(e).is_ok(), "{}", e);
        }
    }

    /// A function name inside a nested expression is checked too.
    #[test]
    fn an_unknown_function_deep_inside_is_found() {
        assert!(Expr::parse("1 + if(a > 1, lenn(b), 0)").is_err());
        assert!(Expr::parse("x in (1, 2) and not frob(y)").is_err());
    }

    /// Polars multiplies by the reciprocal of a single divisor, a constant or the only row,
    /// which is off in the last digit for one value in three: `9 / 7 == b` was false.
    #[test]
    fn division_is_exact_on_both_paths() {
        let many: Vec<f64> = (-3_000..6_000).map(f64::from).collect();
        let fractions: Vec<f64> = (1..3_000).map(|i| f64::from(i) * 0.37).collect();
        for values in [many, fractions, vec![9.0], vec![5.0], vec![0.1]] {
            for expr in [
                "v / 3",
                "v / 7",
                "v / 0.1",
                "v / (0 - 49)",
                "1 / (v + 0.5)",
                "v / (v + 0.5)",
                "(v + 0.5) / 7 + v / 3",
                "log(abs(v) + 1.5, 7)",
            ] {
                let (fast, slow) = on_both_paths(expr, &values);
                assert_eq!(fast, slow, "{expr} over {} rows", values.len());
            }
        }
        // One row, divided by its own column.
        for v in [9.0, 0.1, 13.0] {
            let (df, lookup) = frame_of(vec![
                Series::new("a".into(), [v]),
                Series::new("b".into(), [7.0]),
            ]);
            let slow = Expr::parse("a / b").unwrap().eval(0, &lookup, &df);
            assert_eq!(vectorised("a / b", &df), [slow], "{v} / 7");
        }
    }

    /// A division inside a group, where a pivot formula runs, is one value for each group,
    /// and exact there too.
    #[test]
    fn division_is_exact_within_a_group() {
        use polars::prelude::{col, IntoLazy};
        let n = 3_000;
        let (df, _) = frame_of(vec![
            Series::new("g".into(), (0..n).map(|i| i / 2).collect::<Vec<i64>>()),
            Series::new("v".into(), (0..n).map(|i| i as f64).collect::<Vec<f64>>()),
        ]);
        let sum = |g: i64| (4 * g + 1) as f64;
        type Want<'a> = &'a dyn Fn(i64) -> f64;
        let wants: [(&str, Want); 4] = [
            ("sum(v) / 7", &|g| sum(g) / 7.0),
            ("sum(v) / count(v)", &|g| sum(g) / 2.0),
            ("sum(v) / max(v)", &|g| sum(g) / (2 * g + 1) as f64),
            ("sum(v / 7)", &|g| {
                (2 * g) as f64 / 7.0 + (2 * g + 1) as f64 / 7.0
            }),
        ];
        for (expr, want) in wants {
            let lowered = Expr::parse(expr)
                .unwrap()
                .to_polars_expr_with(Some(df.df.schema().as_ref()))
                .unwrap();
            let out = df
                .df
                .clone()
                .lazy()
                .group_by_stable([col("g")])
                .agg([lowered.alias("m")])
                .collect()
                .unwrap();
            let got: Vec<Option<f64>> = out.column("m").unwrap().f64().unwrap().iter().collect();
            let want: Vec<Option<f64>> = (0..n / 2).map(|g| Some(want(g))).collect();
            assert_eq!(got, want, "{expr}");
        }
    }

    /// A division by zero is NULL whichever path runs it, never an infinity or NaN: with
    /// one, `a / b > 5` took the row or left it by which way the formula ran.
    #[test]
    fn division_by_zero_is_null_on_both_paths() {
        let floats = frame_of(vec![
            Series::new(
                "a".into(),
                [Some(9.0), Some(0.0), Some(-9.0), Some(12.0), None],
            ),
            Series::new("b".into(), [0.0, 0.0, -0.0, 2.0, 0.0]),
        ]);
        let ints = frame_of(vec![
            Series::new("a".into(), [Some(9i64), Some(0), Some(-9), Some(12), None]),
            Series::new("b".into(), [0i64, 0, 0, 2, 0]),
        ]);
        let (yes, no) = (Value::Boolean(true), Value::Boolean(false));
        for (df, lookup) in [&floats, &ints] {
            // What the fourth row, the only one with a divisor, gives; the rest are NULL.
            for (expr, fourth) in [
                ("a / b", Value::Number(6.0)),
                ("a / 0", Value::Null),
                ("a / (0 - 0.0)", Value::Null),
                ("0 / b", Value::Number(0.0)),
                ("0 / 0", Value::Null),
                ("a / (b - b)", Value::Null),
                ("a / b + 1", Value::Number(7.0)),
                ("a / b > 5", yes.clone()),
                ("not (a / b > 5)", no.clone()),
                ("a / 0 > 5", Value::Null),
                ("a / 0 < 5", Value::Null),
            ] {
                let want = [Value::Null, Value::Null, Value::Null, fourth, Value::Null];
                let parsed = Expr::parse(expr).unwrap();
                let slow: Vec<Value> = (0..5).map(|row| parsed.eval(row, lookup, df)).collect();
                assert_eq!(slow, want, "{expr} row by row");
                assert_eq!(vectorised(expr, df), want, "{expr} vectorised");
            }
        }
        // A frame of one row, whose divisor column is a single value as a constant is.
        for a in [9.0, 0.0] {
            let (df, lookup) = frame_of(vec![
                Series::new("a".into(), [a]),
                Series::new("b".into(), [0.0]),
            ]);
            let slow = Expr::parse("a / b").unwrap().eval(0, &lookup, &df);
            assert_eq!(slow, Value::Null, "{a} / 0 row by row");
            assert_eq!(
                vectorised("a / b", &df),
                [Value::Null],
                "{a} / 0 vectorised"
            );
        }
    }

    /// The same in a group, where a pivot formula runs: only the group whose divisor is
    /// zero is NULL.
    #[test]
    fn division_by_zero_within_a_group_is_null() {
        use polars::prelude::{col, IntoLazy};
        let (df, _) = frame_of(vec![
            Series::new("g".into(), [1i64, 1, 2, 2]),
            Series::new("v".into(), [3.0, 5.0, 3.0, 5.0]),
            Series::new("w".into(), [1.0, -1.0, 1.0, 1.0]),
        ]);
        for (expr, want) in [
            ("sum(v) / sum(w)", [None, Some(4.0)]),
            ("sum(v) / 0", [None, None]),
            ("sum(v / (w + 1))", [Some(1.5), Some(4.0)]),
        ] {
            let lowered = Expr::parse(expr)
                .unwrap()
                .to_polars_expr_with(Some(df.df.schema().as_ref()))
                .unwrap();
            let out = df
                .df
                .clone()
                .lazy()
                .group_by_stable([col("g")])
                .agg([lowered.alias("m")])
                .collect()
                .unwrap();
            let got: Vec<Option<f64>> = out.column("m").unwrap().f64().unwrap().iter().collect();
            assert_eq!(got, want, "{expr}");
        }
    }

    /// A missing value neither equals nor differs from anything, another missing one
    /// included, and a list holding one is as `==` joined with `or`.
    #[test]
    fn equality_with_a_missing_value_is_null_on_both_paths() {
        let (yes, no, null) = (Value::Boolean(true), Value::Boolean(false), Value::Null);
        // A match; a match beside a NULL; none beside a NULL; none; a missing `x`; all missing.
        let numbers = frame_of(vec![
            Series::new(
                "x".into(),
                [Some(1.5), Some(1.5), Some(1.5), Some(1.5), None, None],
            ),
            Series::new(
                "a".into(),
                [Some(1.5), None, None, Some(2.0), Some(1.5), None],
            ),
            Series::new(
                "b".into(),
                [Some(3.0), Some(1.5), Some(3.0), Some(3.0), Some(3.0), None],
            ),
        ]);
        let text = |v: [Option<&str>; 6]| v.map(|t| t.map(str::to_string)).to_vec();
        let (p, q, z) = (Some("p"), Some("q"), Some("z"));
        let texts = frame_of(vec![
            Series::new("x".into(), text([p, p, p, p, None, None])),
            Series::new("a".into(), text([p, None, None, q, p, None])),
            Series::new("b".into(), text([z, p, z, z, z, None])),
        ]);
        let any = [&yes, &yes, &null, &no, &null, &null];
        let none = [&no, &no, &null, &yes, &null, &null];
        for (df, lookup) in [&numbers, &texts] {
            for (expr, want) in [
                ("x == a", [&yes, &null, &null, &no, &null, &null]),
                ("x != a", [&no, &null, &null, &yes, &null, &null]),
                ("not (x == a)", [&no, &null, &null, &yes, &null, &null]),
                ("x == a or x == b", any),
                ("x in (a, b)", any),
                ("not (x in (a, b))", none),
            ] {
                let parsed = Expr::parse(expr).unwrap();
                let slow: Vec<Value> = (0..6).map(|row| parsed.eval(row, lookup, df)).collect();
                assert_eq!(slow.iter().collect::<Vec<_>>(), want, "{expr}, row by row");
                assert_eq!(vectorised(expr, df), slow, "{expr}, vectorised");
            }
        }
    }

    /// A date holds no time of day, so it moves by whole days: a fraction is dropped,
    /// towards zero, forward and back.
    #[test]
    fn a_date_moves_by_whole_days_on_both_paths() {
        let (df, lookup) = moments();
        for (by, days) in [("1.5", 1), ("0.5", 0), ("(0 - 0.5)", 0), ("(0 - 1.5)", -1)] {
            for (op, sign) in [("+", 1), ("-", -1)] {
                let want = Value::Date(
                    temporal::add_days(Date::constant(1970, 1, 1), 20_468 + days * sign).unwrap(),
                );
                for d in ["d", "\"2026-01-15\""] {
                    let plain = Expr::parse(&format!("{d} {op} {by}")).unwrap();
                    assert_eq!(plain.eval(0, &lookup, &df), want, "{d} {op} {by}");
                }
                // A length of time in the formula sends it down the vectorised path.
                let expr = format!("d {op} ((tu - uu) * 0 + {by})");
                assert_eq!(vectorised(&expr, &df)[0], want, "{expr}");
            }
        }
    }

    /// One number column `v`, and a way to evaluate an expression over it on both paths:
    /// Polars (the one 35M rows go through) and the row-by-row interpreter.
    fn numbers(
        values: &[f64],
    ) -> (
        crate::data::dataframe::DataFrame,
        HashMap<&'static str, usize>,
    ) {
        let df =
            polars::prelude::DataFrame::new_infer_height(vec![
                Series::new("v".into(), values).into()
            ])
            .unwrap();
        let mut tui_df = crate::data::dataframe::DataFrame::empty();
        tui_df.df = df;
        (tui_df, [("v", 0)].into_iter().collect())
    }

    fn on_both_paths(expr: &str, values: &[f64]) -> (Vec<Option<f64>>, Vec<Option<f64>>) {
        use polars::prelude::IntoLazy;
        let (df, lookup) = numbers(values);
        let parsed = super::Expr::parse(expr).expect("expression must parse");
        let fast = df
            .df
            .clone()
            .lazy()
            .select([parsed
                // With the frame's schema, as every real caller lowers: the forms
                // that depend on a column's type are the ones to hold to the row path.
                .to_polars_expr_with(Some(df.df.schema().as_ref()))
                .expect("must lower to Polars")
                .cast(polars::prelude::DataType::Float64)
                .alias("m")])
            .collect()
            .expect("must evaluate");
        let fast: Vec<Option<f64>> = fast.column("m").unwrap().f64().unwrap().iter().collect();
        let slow: Vec<Option<f64>> = (0..values.len())
            .map(|row| match parsed.eval(row, &lookup, &df) {
                Value::Number(n) => Some(n),
                Value::Null => None,
                other => panic!("{} gave {:?}", expr, other),
            })
            .collect();
        (fast, slow)
    }

    /// A frame of the given columns, and its name lookup, for the parity checks.
    fn frame_of(
        columns: Vec<Series>,
    ) -> (
        crate::data::dataframe::DataFrame,
        HashMap<&'static str, usize>,
    ) {
        let names: Vec<&'static str> = columns
            .iter()
            .map(|c| &*Box::leak(c.name().to_string().into_boxed_str()))
            .collect();
        let pdf = polars::prelude::DataFrame::new_infer_height(
            columns.into_iter().map(|c| c.into()).collect(),
        )
        .unwrap();
        let df = crate::data::io::wrap_polars_df(pdf).unwrap();
        (
            df,
            names.into_iter().enumerate().map(|(i, n)| (n, i)).collect(),
        )
    }

    /// NULL in `and`, `or` and `in` follows SQL's three-valued logic on both paths: a
    /// filter keeps the same rows whichever engine answers it.
    #[test]
    fn null_logic_agrees_on_both_paths() {
        let (df, lookup) = frame_of(vec![
            Series::new("x".into(), [None, Some(5.0)]),
            Series::new("y".into(), [0.0, 1.0]),
        ]);
        for expr in [
            "x > 1 or y == 0",
            "x > 1 and y == 1",
            "not (x > 1 and y == 1)",
            "x > 1 and y == 5",
            "not (x in (5, 7))",
            "x in (5, 7)",
        ] {
            let (fast, slow) = shown_on_both_paths(expr, &df, &lookup);
            assert_eq!(fast, slow, "{}", expr);
        }
    }

    /// An IN list of whole numbers compares an integer column as integers, as `==` does.
    #[test]
    fn an_in_list_of_whole_numbers_compares_as_integers() {
        let (df, lookup) = frame_of(vec![Series::new(
            "id".into(),
            [9_007_199_254_740_992i64, 9_007_199_254_740_993],
        )]);
        let (in_list, _) = shown_on_both_paths("id in (9007199254740992)", &df, &lookup);
        let (eq, _) = shown_on_both_paths("id == 9007199254740992", &df, &lookup);
        assert_eq!(in_list, eq);
        assert_eq!(in_list, ["true", "false"]);
    }

    /// A datetime compared with a date — `ts < today()` — is an answer on the row path.
    #[test]
    fn a_datetime_compares_with_a_date_row_by_row() {
        let ts = Series::new("ts".into(), [1_700_000_000_000i64, 1_800_000_000_000])
            .cast(&polars::prelude::DataType::Datetime(
                polars::prelude::TimeUnit::Milliseconds,
                None,
            ))
            .unwrap();
        let (df, lookup) = frame_of(vec![ts]);
        let cutoff = Expr::parse("ts < date(\"2025-01-01\")").unwrap();
        let rows: Vec<Value> = (0..2).map(|r| cutoff.eval(r, &lookup, &df)).collect();
        assert_eq!(rows, [Value::Boolean(true), Value::Boolean(false)]);
        let same = Expr::parse("ts == date(\"2023-11-14\")").unwrap();
        assert_eq!(same.eval(0, &lookup, &df), Value::Boolean(false));
    }

    /// `from_epoch` past 2262 and `time_bucket` over a date give the same answer row by
    /// row as vectorised.
    #[test]
    fn epochs_and_buckets_agree_outside_the_nanosecond_range() {
        let (df, lookup) = frame_of(vec![Series::new(
            "e".into(),
            [9_999_999_999i64, 1_700_000_000],
        )]);
        for expr in [
            "from_epoch(e, \"s\")",
            "time_bucket(from_epoch(e, \"s\"), \"1h\")",
        ] {
            let (fast, slow) = shown_on_both_paths(expr, &df, &lookup);
            assert_eq!(fast, slow, "{}", expr);
        }
        let d = Series::new("d".into(), [19_000i32])
            .cast(&polars::prelude::DataType::Date)
            .unwrap();
        let (df, lookup) = frame_of(vec![d]);
        let (fast, slow) = shown_on_both_paths("time_bucket(d, \"1h\")", &df, &lookup);
        assert_eq!(fast, slow);
    }

    /// A number or a datetime read as text reads alike on both paths: a regex over a
    /// number runs row by row, over a datetime vectorised on the text the table shows,
    /// and `text()` of a whole float is `2`, as row by row.
    #[test]
    fn text_of_numbers_and_datetimes_agrees_on_both_paths() {
        let t = Series::new("t".into(), [1_700_000_000_000i64, 1_700_000_000_500])
            .cast(&polars::prelude::DataType::Datetime(
                polars::prelude::TimeUnit::Milliseconds,
                None,
            ))
            .unwrap();
        let (df, lookup) = frame_of(vec![Series::new("price".into(), [2.0, 2.5]), t]);
        for expr in [
            "text(price)",
            "contains(price, \"[.]0\")",
            "regexp_extract(t, \"[.]([0-9]+)\", 1)",
            "regexp_replace(t, \"[0-9]\", \"x\")",
        ] {
            let (fast, slow) = shown_on_both_paths(expr, &df, &lookup);
            assert_eq!(fast, slow, "{}", expr);
        }
        for expr in [
            "regexp_extract(price, \"[.]([0-9]+)\", 1)",
            "regexp_replace(price, \"0\", \"x\")",
            "json_get(price, \"$.a\")",
        ] {
            let lowered = Expr::parse(expr)
                .unwrap()
                .to_polars_expr_with(Some(df.df.schema().as_ref()));
            assert!(lowered.is_err(), "{} lowered over a number", expr);
        }
    }

    /// An epoch past what a datetime can hold is NULL on both paths, not a panic.
    #[test]
    fn an_epoch_past_any_datetime_is_null() {
        let (df, lookup) = frame_of(vec![Series::new("e".into(), [9_000_000_000_000_000i64, 1])]);
        for expr in [
            "from_epoch(e, \"s\")",
            "from_epoch(e, \"ms\")",
            "from_epoch(e * 1000, \"us\")",
            "from_epoch(e / 3, \"s\")",
        ] {
            let (fast, slow) = shown_on_both_paths(expr, &df, &lookup);
            assert_eq!(fast, slow, "{}", expr);
            assert_eq!(fast[0], "", "{}", expr);
        }
    }

    /// The vectorised path keeps every second Polars can show; row by row the calendar
    /// ends with year 9999.
    #[test]
    fn from_epoch_ends_where_each_path_does() {
        let last = POLARS_LAST_SECOND;
        let year_9999 = 253_402_300_799;
        let (df, lookup) = frame_of(vec![Series::new(
            "e".into(),
            [year_9999, year_9999 + 1, last, last + 1],
        )]);
        let (fast, slow) = shown_on_both_paths("year(from_epoch(e, \"s\"))", &df, &lookup);
        assert_eq!(fast, ["9999", "10000", "262142", ""]);
        assert_eq!(slow, ["9999", "", "", ""]);
    }

    /// Compared in nanoseconds, a date past 2262 or before 1677 was NULL in a column, and a
    /// panic as a literal.
    #[test]
    fn a_date_past_2262_or_before_1677_compares_on_both_paths() {
        let d = Series::new("d".into(), ["2026-01-15", "2400-01-01", "1500-01-01"])
            .cast(&polars::prelude::DataType::Date)
            .unwrap();
        let (df, lookup) = frame_of(vec![d]);
        use polars::prelude::IntoLazy;
        for (literal, want) in [
            ("2300-01-01", [true, false, true]),
            ("1600-01-01", [false, false, true]),
            ("9999-12-31", [true, true, true]),
            ("2026-01-16", [true, false, true]),
        ] {
            let less = Expr::BinOp {
                op: Op::Lt,
                left: Box::new(Expr::ColumnRef("d".into())),
                right: Box::new(Expr::Literal(parse_temporal(literal).unwrap())),
            };
            let lowered = less
                .to_polars_expr_with(Some(df.df.schema().as_ref()))
                .unwrap();
            let out = df.df.clone().lazy().select([lowered.alias("m")]);
            let out = out.collect().unwrap();
            let fast: Vec<_> = out.column("m").unwrap().bool().unwrap().iter().collect();
            assert_eq!(fast, want.map(Some), "{literal} on polars");
            for (row, want) in want.into_iter().enumerate() {
                let slow = less.eval(row, &lookup, &df);
                assert_eq!(slow, Value::Boolean(want), "{literal} row by row");
            }
        }
    }

    /// Polars formats with chrono, the row-by-row path with rowq's own patterns: every
    /// directive, with every padding, has to come out the same.
    #[test]
    fn date_format_agrees_on_both_paths_for_every_directive() {
        use polars::prelude::{DataType, TimeUnit};
        let t = Series::new(
            "t".into(),
            [
                "2026-01-04 00:05:09",
                "2024-12-30 12:00:00.5",
                "2021-01-01 23:59:59.000120",
                "1969-07-20 20:17:40.123456",
                "0044-03-15 09:08:07",
                "9999-12-31 11:59:59",
            ]
            .map(|t| temporal::micros(temporal::parse_datetime(t).unwrap())),
        )
        .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
        .unwrap();
        let mut d = t.cast(&DataType::Date).unwrap();
        d.rename("d".into());
        let (df, lookup) = frame_of(vec![t, d]);

        let of_a_date = [
            "Y", "C", "y", "G", "g", "q", "m", "d", "e", "U", "W", "V", "w", "u", "j",
        ];
        let of_a_time = ["H", "k", "I", "l", "M", "S", "f", "s"];
        let words_of_a_date = ["a", "A", "b", "B", "h", "D", "x", "F", "v", "t", "n", "%"];
        let words_of_a_time = [
            "p", "P", "R", "T", "X", "r", "c", ".f", ".3f", ".6f", ".9f", "3f", "6f", "9f",
        ];
        let padded = |ds: &[&str]| -> Vec<String> {
            ds.iter()
                .flat_map(|d| ["", "-", "_", "0"].map(|pad| format!("%{pad}{d}")))
                .collect()
        };
        let plain = |ds: &[&str]| -> Vec<String> { ds.iter().map(|d| format!("%{d}")).collect() };

        let dates = [padded(&of_a_date), plain(&words_of_a_date)].concat();
        let times = [padded(&of_a_time), plain(&words_of_a_time)].concat();
        for (column, patterns) in [("t", [dates.clone(), times].concat()), ("d", dates)] {
            for pattern in patterns {
                let expr = format!("date_format({column}, \"[{pattern}] é\")");
                let (fast, slow) = shown_on_both_paths(&expr, &df, &lookup);
                assert_eq!(fast, slow, "{expr}");
                assert!(slow.iter().all(|s| s.ends_with("] é")), "{expr}: {slow:?}");
            }
        }
    }

    /// `concat()` over a date or a datetime runs row by row, and writes it as the table does.
    #[test]
    fn concat_writes_dates_as_the_table_shows_them() {
        use polars::prelude::{DataType, TimeUnit};
        let t = Series::new(
            "t".into(),
            ["2026-01-15 10:30:00", "-0044-03-15 09:08:07.5"]
                .map(|t| temporal::micros(temporal::parse_datetime(t).unwrap())),
        )
        .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
        .unwrap();
        let mut d = t.cast(&DataType::Date).unwrap();
        d.rename("d".into());
        let (df, lookup) = frame_of(vec![t, d]);
        for (expr, want) in [
            (
                "concat(t, \"|\")",
                ["2026-01-15 10:30:00|", "-0044-03-15 09:08:07.500|"],
            ),
            ("concat(d, \"|\")", ["2026-01-15|", "-0044-03-15|"]),
        ] {
            let parsed = Expr::parse(expr).unwrap();
            let got = [0, 1].map(|row| parsed.eval(row, &lookup, &df).to_string());
            assert_eq!(got, want, "{expr}");
        }
    }

    /// What `expr` gives in each row of a table where `t`, `u` are text, so it runs row by
    /// row, and `n` is a number.
    fn over_text_moments(expr: &str, rows: &[(&str, &str, f64)]) -> Vec<Value> {
        let (df, lookup) = frame_of(vec![
            Series::new("t".into(), rows.iter().map(|r| r.0).collect::<Vec<_>>()),
            Series::new("u".into(), rows.iter().map(|r| r.1).collect::<Vec<_>>()),
            Series::new("n".into(), rows.iter().map(|r| r.2).collect::<Vec<_>>()),
        ]);
        let parsed = Expr::parse(expr).unwrap();
        (0..rows.len())
            .map(|row| parsed.eval(row, &lookup, &df))
            .collect()
    }

    /// Seconds added to a datetime count to the microsecond: the rest is float noise.
    #[test]
    fn a_fraction_of_a_second_moves_a_datetime() {
        let row = [("2026-01-15 10:30:00.123456", "", 0.0)];
        for (expr, want) in [
            ("t + 0.5", "2026-01-15 10:30:00.623456"),
            ("0.5 + t", "2026-01-15 10:30:00.623456"),
            ("t - 0.5", "2026-01-15 10:29:59.623456"),
            ("t + (0 - 0.5)", "2026-01-15 10:29:59.623456"),
            ("t + 0.1", "2026-01-15 10:30:00.223456"),
            ("t + (0.1 + 0.2)", "2026-01-15 10:30:00.423456"),
            // As a float this is 100000000.09999999404.
            ("t + 100000000.1", "2029-03-17 20:16:40.223456"),
            ("t + 0.0000004", "2026-01-15 10:30:00.123456"),
            ("t + 0.0000006", "2026-01-15 10:30:00.123457"),
            ("t - 0.0000006", "2026-01-15 10:30:00.123455"),
        ] {
            assert_eq!(over_text_moments(expr, &row)[0].to_string(), want, "{expr}");
        }
        let nanos = [("2026-01-15 10:30:00.123456789", "", 0.0)];
        assert_eq!(
            over_text_moments("t + 0.1", &nanos)[0].to_string(),
            "2026-01-15 10:30:00.223456789"
        );
    }

    #[test]
    fn a_difference_of_datetimes_keeps_its_fraction() {
        let a = "2026-01-15 10:30:00.123456";
        let b = "2026-01-15 10:29:59.623456";
        let rows = [
            (a, b, 0.0),
            (b, a, 0.0),
            (a, a, 0.0),
            ("2026-01-15 10:30:00.1", "2026-01-15 10:30:00", 0.0),
            ("2026-01-15 10:30:00.1", "2025-01-15 10:30:00", 0.0),
            ("2026-01-15 10:30:00", "2026-01-15 10:30:00.000000001", 0.0),
        ];
        assert_eq!(
            over_text_moments("t - u", &rows),
            [0.5, -0.5, 0.0, 0.1, 31_536_000.1, -1e-9].map(Value::Number)
        );
    }

    /// A number of seconds that is not one, or leads past the calendar, gives no moment.
    #[test]
    fn seconds_past_the_calendar_or_not_a_number_give_null() {
        let t = "2026-01-15 10:30:00.123456";
        let rows = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e12,
            -1e12,
            1e13,
            1e300,
            f64::MAX,
            f64::MIN,
        ]
        .map(|n| (t, "", n));
        for expr in ["t + n", "n + t", "t - n"] {
            assert_eq!(
                over_text_moments(expr, &rows),
                vec![Value::Null; rows.len()],
                "{expr}"
            );
        }
    }

    /// Days added to a date that are not a number give no date.
    #[test]
    fn days_that_are_not_a_number_give_null() {
        let rows = [f64::NAN, f64::INFINITY, f64::MIN].map(|n| ("2026-01-15", "", n));
        for expr in ["t + n", "n + t", "t - n"] {
            assert_eq!(
                over_text_moments(expr, &rows),
                vec![Value::Null; rows.len()],
                "{expr}"
            );
        }
    }

    /// Columns of moments in every unit, `d`, `e` dates, and `k` a length of time. The rows:
    /// half a second apart, the reverse, microseconds, nothing, far from 1970, missing.
    fn moments() -> (
        crate::data::dataframe::DataFrame,
        HashMap<&'static str, usize>,
    ) {
        use polars::prelude::{DataType, TimeUnit};
        let t = [
            Some("2026-01-15 10:30:00.123456"),
            Some("2026-01-15 10:29:59.623456"),
            Some("2026-01-15 10:30:00.000003"),
            Some("2026-01-15 10:30:00"),
            Some("2200-01-15 10:30:00.1"),
            None,
        ];
        let u = [
            Some("2026-01-15 10:29:59.623456"),
            Some("2026-01-15 10:30:00.123456"),
            Some("2026-01-15 10:30:00"),
            Some("2026-01-15 10:30:00"),
            Some("1700-01-15 10:30:00"),
            Some("2026-01-15 10:30:00"),
        ];
        let column = |name: &str, texts: [Option<&str>; 6], unit: TimeUnit, extra: i128| {
            let per = match unit {
                TimeUnit::Milliseconds => 1_000_000,
                TimeUnit::Microseconds => 1_000,
                TimeUnit::Nanoseconds => 1,
            };
            let ticks = texts.map(|t| {
                t.map(|t| {
                    let ns = temporal::nanos(temporal::parse_datetime(t).unwrap()) + extra;
                    ns.div_euclid(per) as i64
                })
            });
            Series::new(name.into(), ticks)
                .cast(&DataType::Datetime(unit, None))
                .unwrap()
        };
        let date = |name: &str, days: [Option<i32>; 6]| {
            Series::new(name.into(), days)
                .cast(&DataType::Date)
                .unwrap()
        };
        let later = [20_468, 20_461, 0, 1, -9_999].map(Some);
        let earlier = [20_461, 20_468, 0, 0, 90_000, 0].map(Some);
        let [a, b, c, d, e] = later;
        frame_of(vec![
            column("tm", t, TimeUnit::Milliseconds, 0),
            column("um", u, TimeUnit::Milliseconds, 0),
            column("tu", t, TimeUnit::Microseconds, 0),
            column("uu", u, TimeUnit::Microseconds, 0),
            column("tn", t, TimeUnit::Nanoseconds, 7),
            column("un", u, TimeUnit::Nanoseconds, 0),
            date("d", [a, b, c, d, e, None]),
            date("e", earlier),
            Series::new(
                "k".into(),
                [
                    Some(500_000i64),
                    Some(-500_000),
                    Some(3),
                    Some(0),
                    None,
                    Some(1),
                ],
            )
            .cast(&DataType::Duration(TimeUnit::Microseconds))
            .unwrap(),
        ])
    }

    /// What Polars gives for `expr`, a value for each row.
    fn vectorised(expr: &str, df: &crate::data::dataframe::DataFrame) -> Vec<Value> {
        use polars::prelude::{AnyValue, IntoLazy, TimeUnit};
        let lowered = Expr::parse(expr)
            .unwrap()
            .to_polars_expr_with(Some(df.df.schema().as_ref()))
            .unwrap_or_else(|e| panic!("{expr} must lower: {e}"));
        let out = df
            .df
            .clone()
            .lazy()
            .with_column(lowered.alias("made"))
            .collect()
            .unwrap_or_else(|e| panic!("{expr} must run: {e}"));
        let made = out.column("made").unwrap();
        (0..made.len())
            .map(|i| match made.get(i).unwrap() {
                AnyValue::Null => Value::Null,
                AnyValue::Boolean(b) => Value::Boolean(b),
                AnyValue::Date(n) => add_days(Date::constant(1970, 1, 1), f64::from(n)),
                AnyValue::Datetime(n, unit, _) | AnyValue::DatetimeOwned(n, unit, _) => {
                    from_nanos(match unit {
                        TimeUnit::Milliseconds => n as i128 * 1_000_000,
                        TimeUnit::Microseconds => n as i128 * 1_000,
                        TimeUnit::Nanoseconds => n as i128,
                    })
                }
                other if other.is_primitive_numeric() => {
                    Value::Number(other.extract::<f64>().unwrap())
                }
                other => Value::String(format!("{other:?}")),
            })
            .collect()
    }

    /// A difference inside a formula is in seconds, or days between dates, not in ticks.
    #[test]
    fn a_difference_inside_a_formula_is_in_seconds_or_days() {
        let (df, _) = moments();
        let mut wrong = Vec::new();
        for (expr, want) in [
            ("(tu - uu) / 2", Value::Number(0.25)),
            ("tu - uu > 100", Value::Boolean(false)),
            ("if(tu - uu > 100, 1, 0)", Value::Number(0.0)),
            ("tu - uu == 0.5", Value::Boolean(true)),
            ("if(tu > uu, tu - uu, 7)", Value::Number(0.5)),
            ("round(tu - uu, 1)", Value::Number(0.5)),
            ("abs(uu - tu)", Value::Number(0.5)),
            ("d - e", Value::Number(7.0)),
            ("(d - e) / 2", Value::Number(3.5)),
            ("d - e > 7", Value::Boolean(false)),
            ("date(tu) - e", Value::Number(7.0)),
        ] {
            let got = vectorised(expr, &df)[0].clone();
            if got != want {
                wrong.push(format!("{expr}: {got:?}, not {want:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Whatever the units of the columns, a formula over their difference gives the same
    /// vectorised as row by row, to the last digit.
    #[test]
    fn a_difference_inside_a_formula_agrees_on_both_paths() {
        let (df, lookup) = moments();
        let mut differences = vec!["d - e".to_string(), "e - d".to_string()];
        for t in ["tm", "tu", "tn", "d"] {
            for u in ["um", "uu", "un"] {
                differences.push(format!("{t} - {u}"));
                differences.push(format!("{u} - {t}"));
            }
        }
        let forms = "@; (@) + 1; 1 + (@); (@) - 1; 1 - (@); (@) * 2; 0.5 * (@); (@) / 2; \
             (@) / 4 + 1; -(@); @ > 100; @ < 0; @ >= 0.5; @ <= 0.5; @ == 0.5; @ != 0.5; \
             @ == 0; 0.5 < @; @ == 0.000003; @ == 7; abs(@); floor(@); (@) + (tu - um); \
             (@) - (d - e); (@) * (tn - uu); (@) in (0.5, 7); (@) in (0, 7); tu + (@); \
             tu - (@); (@) + tm; tn + (@); tu + (@) * 2; tm - (@) / 4; d + (@); d - (@); \
             (@) + d; tu + if(@ > 0, tm - um, tn - un)";
        for difference in &differences {
            for form in forms.split("; ") {
                let expr = form.replace('@', difference);
                let parsed = Expr::parse(&expr).unwrap();
                let mut slow: Vec<Value> = (0..df.df.height())
                    .map(|row| parsed.eval(row, &lookup, &df))
                    .collect();
                // A column of nanoseconds ends in 2262.
                if form == "tn + (@)" {
                    for v in &mut slow {
                        if matches!(v, Value::Datetime(t) if i64::try_from(temporal::nanos(*t)).is_err())
                        {
                            *v = Value::Null;
                        }
                    }
                }
                assert_eq!(vectorised(&expr, &df), slow, "{expr}");
            }
        }
    }

    /// Dividing by a constant is multiplying by its reciprocal in Polars, off in the last
    /// digit for one value in three: `a - b == 0.000003` was false then. One row and many:
    /// a column of one is a constant to Polars.
    #[test]
    fn a_difference_is_exact_to_the_last_digit() {
        use polars::prelude::{DataType, TimeUnit};
        let ticks: Vec<i64> = (-2_000..2_000)
            .chain((0..2_000).map(|i| 31_536_000_100_000 + i * 7_919))
            .collect();
        for rows in [ticks, vec![3], vec![7]] {
            for unit in [TimeUnit::Microseconds, TimeUnit::Nanoseconds] {
                let moment = |name: &str, v: Vec<i64>| {
                    Series::new(name.into(), v)
                        .cast(&DataType::Datetime(unit, None))
                        .unwrap()
                };
                let zeros = vec![0; rows.len()];
                let (df, lookup) = frame_of(vec![moment("a", rows.clone()), moment("b", zeros)]);
                let parsed = Expr::parse("a - b").unwrap();
                let slow: Vec<Value> = (0..rows.len())
                    .map(|row| parsed.eval(row, &lookup, &df))
                    .collect();
                assert_eq!(vectorised("a - b", &df), slow, "{unit:?}");
            }
        }
    }

    /// `min`, `max` and `mean` of moments are moments, so a difference with one is a length
    /// of time. They exist on the vectorised path alone.
    #[test]
    fn a_difference_with_an_aggregate_is_in_seconds_or_days() {
        use polars::prelude::{DataType, TimeUnit};
        let ms = DataType::Datetime(TimeUnit::Milliseconds, None);
        let (df, _) = frame_of(vec![
            Series::new("t".into(), [1_000i64, 3_000])
                .cast(&ms)
                .unwrap(),
            Series::new("u".into(), [0i64, 2_500]).cast(&ms).unwrap(),
            Series::new("d".into(), [10i32, 13])
                .cast(&DataType::Date)
                .unwrap(),
        ]);
        for (expr, want) in [
            ("max(t) - min(u)", [3.0, 3.0]),
            ("t - min(t)", [0.0, 2.0]),
            ("(max(t) - t) / 2", [1.0, 0.0]),
            ("t - mean(t)", [-1.0, 1.0]),
            ("sum(t - u)", [1.5, 1.5]),
            ("mean(t - u)", [0.75, 0.75]),
            ("max(t - u)", [1.0, 1.0]),
            ("d - min(d)", [0.0, 3.0]),
            ("max(d) - d", [3.0, 0.0]),
            ("max(d) - min(d)", [3.0, 3.0]),
            // The mean of dates is a moment within a day.
            ("mean(d) - min(d)", [129_600.0, 129_600.0]),
        ] {
            assert_eq!(vectorised(expr, &df), want.map(Value::Number), "{expr}");
        }
        for (expr, want) in [
            (
                "t + sum(t - u)",
                ["1970-01-01 00:00:02.500", "1970-01-01 00:00:04.500"],
            ),
            ("max(t)", ["1970-01-01 00:00:03", "1970-01-01 00:00:03"]),
            ("max(t) - 1", ["1970-01-01 00:00:02", "1970-01-01 00:00:02"]),
            (
                "t + mean(2.5)",
                ["1970-01-01 00:00:03.500", "1970-01-01 00:00:05.500"],
            ),
            ("1 + min(d)", ["1970-01-12", "1970-01-12"]),
            ("max(d)", ["1970-01-14", "1970-01-14"]),
        ] {
            let got: Vec<String> = vectorised(expr, &df).iter().map(Value::to_string).collect();
            assert_eq!(got, want, "{expr}");
        }
        let last_second = [Value::Boolean(false), Value::Boolean(true)];
        assert_eq!(vectorised("t > max(t) - 1", &df), last_second);
        let (text, _) = shown_on_both_paths("text(max(t))", &df, &HashMap::new());
        assert_eq!(text[0], "1970-01-01 00:00:03");
    }

    /// However a moment is made — by a condition, an aggregate, a shift, or one within
    /// another — a difference with it is what the difference of the finished columns is.
    #[test]
    fn a_difference_of_nested_moments_is_that_of_their_columns() {
        let (mut df, _) = moments();
        let plain = ["tu", "un", "d", "from_epoch(1768473000, \"s\")"];
        let around = [
            "if(tm > um, @, uu)",
            "if(tm > um, e, @)",
            "@ + (tu - uu)",
            "@ - (d - e) / 2",
            "(tu - uu) + @",
            "@ + max(k)",
            "max(@)",
            "min(@)",
            "mean(@)",
            "date(@)",
            "time_bucket(@, \"1h\")",
        ];
        let once: Vec<String> = plain
            .iter()
            .flat_map(|x| around.map(|form| form.replace('@', x)))
            .collect();
        let twice = once
            .iter()
            .flat_map(|x| around.map(|form| form.replace('@', &format!("({x})"))));
        let nested: Vec<String> = once.iter().cloned().chain(twice).collect();
        let others = ["tm", "d", "max(if(tm > um, tu, uu))"];
        for (i, other) in others.iter().enumerate() {
            let parsed = Expr::parse(other).unwrap();
            df.add_computed_column(&format!("other{i}"), &parsed, 0)
                .unwrap();
        }
        for x in &nested {
            let mut df = df.clone();
            df.add_computed_column("made", &Expr::parse(x).unwrap(), 0)
                .unwrap();
            for (i, other) in others.iter().enumerate() {
                for (whole, columns) in [
                    (format!("({x}) - {other}"), format!("made - other{i}")),
                    (
                        format!("({other} - ({x})) / 2"),
                        format!("(other{i} - made) / 2"),
                    ),
                ] {
                    let got = vectorised(&whole, &df);
                    assert_eq!(got, vectorised(&columns, &df), "{whole}");
                    assert!(
                        got.iter().any(|v| matches!(v, Value::Number(_))),
                        "{whole}: {got:?}"
                    );
                }
            }
        }
    }

    /// A column of lengths of time, as Parquet and Arrow hold them, counts in seconds too,
    /// alone and beside a difference.
    #[test]
    fn a_duration_column_counts_in_seconds() {
        let (df, lookup) = moments();
        for (expr, want) in [
            ("k", Value::Number(0.5)),
            ("k / 2", Value::Number(0.25)),
            ("k > 1", Value::Boolean(false)),
            ("k == tu - uu", Value::Boolean(true)),
            ("k > tu - uu", Value::Boolean(false)),
            ("k - (tu - uu)", Value::Number(0.0)),
            ("tu - uu - k", Value::Number(0.0)),
            ("k + (tu - uu)", Value::Number(1.0)),
            ("if(tu > uu, k, tu - uu)", Value::Number(0.5)),
            ("max(k)", Value::Number(0.5)),
        ] {
            assert_eq!(vectorised(expr, &df)[0], want, "{expr}");
            if !expr.contains("max") {
                let parsed = Expr::parse(expr).unwrap();
                let slow: Vec<Value> = (0..6).map(|i| parsed.eval(i, &lookup, &df)).collect();
                assert_eq!(vectorised(expr, &df), slow, "{expr}, row by row");
            }
        }
        for (expr, want) in [
            ("uu + k", "2026-01-15 10:30:00.123456"),
            ("k + uu", "2026-01-15 10:30:00.123456"),
            ("tu - k", "2026-01-15 10:29:59.623456"),
        ] {
            assert_eq!(vectorised(expr, &df)[0].to_string(), want, "{expr}");
        }
    }

    /// A moment moved past what a datetime holds, or by no number, is NULL, not a panic
    /// and not a wrapped date.
    #[test]
    fn a_moment_moved_out_of_range_is_null() {
        let (df, _) = moments();
        for by in ["1000000000000000", "0 - 1000000000000000", "ln(0 - 1)"] {
            for t in ["tm", "tu", "tn", "d"] {
                let expr = format!("{t} + ((tu - uu) * 0 + ({by}))");
                assert_eq!(vectorised(&expr, &df), vec![Value::Null; 6], "{expr}");
            }
        }
    }

    /// The two engines write a fraction differently, so the text of a difference is the row
    /// path's to make; a pivot, which has none, refuses it.
    #[test]
    fn the_text_of_a_difference_is_left_to_the_row_path() {
        let (df, lookup) = moments();
        let schema = df.df.schema().clone();
        for expr in [
            "text(tu - uu)",
            "contains(tu - uu, \"5\")",
            "text(k)",
            "text(k * 2)",
        ] {
            let err = Expr::parse(expr)
                .unwrap()
                .to_polars_expr_with(Some(schema.as_ref()))
                .unwrap_err();
            assert!(err.contains("row by row"), "{expr}: {err}");
        }
        let text = Expr::parse("text((tu - uu) * 2)").unwrap();
        assert_eq!(text.eval(0, &lookup, &df), Value::String("1".into()));
        // A formula that only tests a difference is no text of it.
        assert!(Expr::parse("text(if(tu - uu > 1, \"a\", \"b\"))")
            .unwrap()
            .to_polars_expr_with(Some(schema.as_ref()))
            .is_ok());
    }

    /// What lowering costs grows with the length of a formula, not by a power of it: what
    /// type its parts have is asked of Polars only where a moment can be, and not where it
    /// is plain to see.
    #[test]
    fn a_long_chain_of_differences_lowers_quickly() {
        let chains = [
            ("tu", " + (tm - um)"),
            ("tu - uu", " - (tm - um)"),
            ("tu - uu", " - 1"),
            ("tu", " + 1"),
        ];
        let lower = |(start, link): (&str, &str), links: usize| {
            let (df, _) = moments();
            Expr::parse(&format!("{start}{}", link.repeat(links)))
                .unwrap()
                .to_polars_expr_with(Some(df.df.schema().as_ref()))
                .unwrap()
        };
        // Short chains first: work that doubles with each link would never finish a long one.
        for chain in chains {
            let cost = |links| {
                work::take();
                let size = lower(chain, links).into_iter().count();
                let (visits, asked) = work::take();
                (visits, size + asked)
            };
            let ((visits, handed), (visits_twice, handed_twice)) = (cost(8), cost(16));
            assert!(
                handed_twice < handed * 3,
                "{chain:?}: Polars reads {handed} parts for 8 links, {handed_twice} for 16"
            );
            // Each link may look down the whole chain, which makes it four times.
            assert!(
                visits_twice < visits * 5,
                "{chain:?}: {visits} steps for 8 links, {visits_twice} for 16"
            );
        }
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                for chain in chains {
                    let _ = lower(chain, 900);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// A moment written with an offset is that instant in UTC, as every datetime
    /// column is held.
    #[test]
    fn an_offset_literal_is_read_as_utc() {
        let want = jiff::civil::datetime(2024, 1, 1, 7, 0, 0, 0);
        for text in ["2024-01-01T10:00:00+03:00", "2024-01-01 10:00:00+03:00"] {
            assert_eq!(
                parse_temporal(text),
                Some(Value::Datetime(want)),
                "{}",
                text
            );
        }
    }

    /// Places that are not a whole number from -28 to 28 are refused when the
    /// expression is read, not answered with a column of NULLs.
    #[test]
    fn round_refuses_places_it_cannot_honour() {
        for bad in ["round(v, 1.5)", "round(v, 40)", "round(v, v)"] {
            assert!(Expr::parse(bad).is_err(), "{} parsed", bad);
        }
        assert!(Expr::parse("round(v, -2)").is_ok());
    }

    #[test]
    fn math_functions_agree_on_both_paths() {
        let cases: &[(&str, &[f64], &[f64])] = &[
            ("abs(v)", &[-2.5, 3.0], &[2.5, 3.0]),
            ("round(v, 2)", &[2.345, -2.345], &[2.35, -2.35]),
            // Half away from zero, as rowq_calc rounds.
            ("round(v)", &[2.5, -2.5, 1.4], &[3.0, -3.0, 1.0]),
            ("round(v, -2)", &[1234.5678, -150.0], &[1200.0, -200.0]),
            ("floor(v)", &[-1.5, 1.5], &[-2.0, 1.0]),
            ("ceil(v)", &[1.2, -1.2], &[2.0, -1.0]),
            ("sqrt(v)", &[9.0], &[3.0]),
            ("exp(v)", &[0.0], &[1.0]),
            ("ln(v)", &[1.0], &[0.0]),
            ("log10(v)", &[100.0], &[2.0]),
            ("log(v, 2)", &[8.0], &[3.0]),
            ("round(abs(v - 10) / 4, 2)", &[3.0], &[1.75]),
        ];
        for (expr, input, want) in cases {
            let (fast, slow) = on_both_paths(expr, input);
            for (i, w) in want.iter().enumerate() {
                for (path, got) in [("polars", fast[i]), ("rows", slow[i])] {
                    let got = got
                        .unwrap_or_else(|| panic!("{} on {} gave NULL ({})", expr, input[i], path));
                    assert!(
                        (got - w).abs() < 1e-9,
                        "{} on {}: {} gave {}, want {}",
                        expr,
                        input[i],
                        path,
                        got,
                        w
                    );
                }
            }
        }
    }

    #[test]
    fn math_outside_its_domain_is_null() {
        for expr in ["sqrt(v)", "ln(v)", "log10(v)", "log(v, 2)"] {
            let (fast, slow) = on_both_paths(expr, &[-1.0, 0.0]);
            assert_eq!(fast[0], None, "{} polars", expr);
            assert_eq!(slow[0], None, "{} rows", expr);
        }
        for expr in ["ln(v)", "log10(v)"] {
            let (fast, slow) = on_both_paths(expr, &[0.0]);
            assert_eq!((fast[0], slow[0]), (None, None), "{}", expr);
        }
    }

    /// A text column `s`, evaluated on both paths and read back as text.
    fn texts_on_both_paths(
        expr: &str,
        values: &[Option<&str>],
    ) -> (Vec<Option<String>>, Vec<Option<String>>) {
        use polars::prelude::IntoLazy;
        let df =
            polars::prelude::DataFrame::new_infer_height(vec![
                Series::new("s".into(), values).into()
            ])
            .unwrap();
        let mut tui_df = crate::data::dataframe::DataFrame::empty();
        tui_df.df = df;
        let lookup: HashMap<&str, usize> = [("s", 0)].into_iter().collect();
        let parsed = super::Expr::parse(expr).expect("expression must parse");
        let fast = tui_df
            .df
            .clone()
            .lazy()
            .select([parsed
                .to_polars_expr_with(Some(tui_df.df.schema().as_ref()))
                .expect("must lower to Polars")
                .alias("m")])
            .collect()
            .expect("must evaluate");
        let fast: Vec<Option<String>> = fast
            .column("m")
            .unwrap()
            .str()
            .unwrap()
            .iter()
            .map(|v| v.map(str::to_string))
            .collect();
        let slow: Vec<Option<String>> = (0..values.len())
            .map(|row| match parsed.eval(row, &lookup, &tui_df) {
                Value::String(t) => Some(t),
                Value::Null => None,
                other => panic!("{} gave {:?}", expr, other),
            })
            .collect();
        (fast, slow)
    }

    fn agree(expr: &str, values: &[Option<&str>], want: &[Option<&str>]) {
        let (fast, slow) = texts_on_both_paths(expr, values);
        let want: Vec<Option<String>> = want.iter().map(|w| w.map(str::to_string)).collect();
        assert_eq!(fast, want, "{} on polars", expr);
        assert_eq!(slow, want, "{} row by row", expr);
    }

    #[test]
    fn regexp_replace_replaces_every_match() {
        agree(
            "regexp_replace(s, \"[0-9]+\", \"N\")",
            &[Some("a1b22"), Some("none"), None],
            &[Some("aNbN"), Some("none"), None],
        );
        agree(
            "regexp_replace(s, \"(?i)x\", \"-\")",
            &[Some("xXx")],
            &[Some("---")],
        );
    }

    #[test]
    fn regexp_replace_backrefs() {
        agree(
            "regexp_replace(s, \"(a)(b)\", \"$2$1\")",
            &[Some("ab")],
            &[Some("ba")],
        );
        agree(
            "regexp_replace(s, \"(a)(b)\", \"\\2\\1\")",
            &[Some("ab")],
            &[Some("ba")],
        );
        agree(
            "regexp_replace(s, \"(?P<w>[a-z]+)\", \"<${w}>\")",
            &[Some("hi 1")],
            &[Some("<hi> 1")],
        );
    }

    #[test]
    fn regexp_extract_takes_a_group_and_null_when_absent() {
        agree(
            "regexp_extract(s, \"x=([0-9]+)\", 1)",
            &[Some("a x=42 b"), Some("nothing"), None],
            &[Some("42"), None, None],
        );
        agree(
            "regexp_extract(s, \"x=[0-9]+\")",
            &[Some("a x=42 b")],
            &[Some("x=42")],
        );
        agree(
            "regexp_extract(s, \"(?i)https?://([A-Za-z0-9.-]+)\", 1)",
            &[Some("see HTTPS://Geo.Example/x?y=1")],
            &[Some("Geo.Example")],
        );
    }

    /// A pattern that cannot work is refused when the expression is read: lowering to
    /// Polars failing would otherwise fall back to the row-by-row path, which answers
    /// NULL for every row.
    #[test]
    fn a_non_literal_or_broken_pattern_is_an_error() {
        for e in [
            "regexp_replace(s, s, \"x\")",
            "regexp_replace(s, \"x\", s)",
            "regexp_replace(s, \"(\", \"x\")",
            "regexp_extract(s, \"[\", 0)",
            "regexp_extract(s, s, 0)",
            "regexp_extract(s, \"(a)\", 2)",
            "regexp_extract(s, \"(a)\", -1)",
            "regexp_extract(s, \"(a)\", 0.5)",
        ] {
            assert!(super::Expr::parse(e).is_err(), "{} should be refused", e);
        }
    }

    /// Evaluate on both paths and read every result back as the text a cell shows.
    fn shown_on_both_paths(
        expr: &str,
        df: &crate::data::dataframe::DataFrame,
        lookup: &HashMap<&str, usize>,
    ) -> (Vec<String>, Vec<String>) {
        use polars::prelude::IntoLazy;
        let parsed = super::Expr::parse(expr).expect("expression must parse");
        let lowered = parsed
            .to_polars_expr_with(Some(df.df.schema().as_ref()))
            .unwrap_or_else(|e| panic!("{} must lower to Polars: {}", expr, e));
        let fast = df
            .df
            .clone()
            .lazy()
            .select([lowered.alias("m")])
            .collect()
            .expect("must evaluate");
        let col = fast.column("m").unwrap().as_materialized_series().clone();
        let fast: Vec<String> = (0..col.len())
            .map(|i| match col.get(i).unwrap() {
                d @ polars::prelude::AnyValue::Datetime(..) => {
                    crate::data::dataframe::DataFrame::anyvalue_to_string_fmt(&d)
                }
                polars::prelude::AnyValue::Null => String::new(),
                polars::prelude::AnyValue::String(t) => t.to_string(),
                polars::prelude::AnyValue::StringOwned(t) => t.to_string(),
                other => other.to_string(),
            })
            .collect();
        let slow: Vec<String> = (0..df.df.height())
            .map(|row| match parsed.eval(row, lookup, df) {
                Value::Null => String::new(),
                Value::Number(n) if n.fract() == 0.0 => format!("{}", n as i64),
                other => other.to_string(),
            })
            .collect();
        (fast, slow)
    }

    fn epochs(
        ms: &[i64],
    ) -> (
        crate::data::dataframe::DataFrame,
        HashMap<&'static str, usize>,
    ) {
        let df =
            polars::prelude::DataFrame::new_infer_height(vec![Series::new("t".into(), ms).into()])
                .unwrap();
        let mut tui_df = crate::data::dataframe::DataFrame::empty();
        tui_df.df = df;
        (tui_df, [("t", 0)].into_iter().collect())
    }

    #[test]
    fn from_epoch_and_time_bucket() {
        let (df, lookup) = epochs(&[1787569800000, 1787571412345]);
        let cases: &[(&str, [&str; 2])] = &[
            (
                "from_epoch(t, \"ms\")",
                ["2026-08-24 11:10:00", "2026-08-24 11:36:52.345"],
            ),
            (
                "from_epoch(t / 1000, \"s\")",
                ["2026-08-24 11:10:00", "2026-08-24 11:36:52.345"],
            ),
            (
                "time_bucket(from_epoch(t, \"ms\"), \"1h\")",
                ["2026-08-24 11:00:00", "2026-08-24 11:00:00"],
            ),
            (
                "time_bucket(from_epoch(t, \"ms\"), \"10m\")",
                ["2026-08-24 11:10:00", "2026-08-24 11:30:00"],
            ),
            (
                "time_bucket(from_epoch(t, \"ms\"), \"1d\")",
                ["2026-08-24 00:00:00", "2026-08-24 00:00:00"],
            ),
            ("hour(from_epoch(t, \"ms\"))", ["11", "11"]),
            ("minute(from_epoch(t, \"ms\"))", ["10", "36"]),
            ("year(from_epoch(t, \"ms\"))", ["2026", "2026"]),
            (
                "date_format(from_epoch(t, \"ms\"), \"%H:%M\")",
                ["11:10", "11:36"],
            ),
        ];
        for (expr, want) in cases {
            let (fast, slow) = shown_on_both_paths(expr, &df, &lookup);
            assert_eq!(fast, want.to_vec(), "{} on polars", expr);
            assert_eq!(slow, want.to_vec(), "{} row by row", expr);
        }
    }

    #[test]
    fn time_functions_refuse_what_they_cannot_read() {
        for e in [
            "from_epoch(t, \"minutes\")",
            "from_epoch(t, u)",
            "time_bucket(t, \"1mo\")",
            "time_bucket(t, \"often\")",
            "time_bucket(t, u)",
        ] {
            assert!(super::Expr::parse(e).is_err(), "{} should be refused", e);
        }
    }

    /// The text functions run vectorised on text — a log template over 35 million
    /// rows took twelve minutes row by row.
    #[test]
    fn text_functions_lower_to_polars_and_agree() {
        let schema =
            polars::prelude::Schema::from_iter([("s".into(), polars::prelude::DataType::String)]);
        for e in [
            "substring(s, 0, 3)",
            "substring(regexp_replace(s, \"[0-9]+\", \"N\"), 2, 5)",
            "concat(s, \"-\", s)",
            "split(s, \" \")",
        ] {
            assert!(
                super::Expr::parse(e)
                    .unwrap()
                    .to_polars_expr_with(Some(&schema))
                    .is_ok(),
                "{} should lower",
                e
            );
        }
        agree(
            "substring(s, 1, 3)",
            &[Some("abcdef"), Some("ab"), Some(""), None],
            &[Some("bcd"), Some("b"), Some(""), None],
        );
        agree("substring(s, 0, 160)", &[Some("é1ü")], &[Some("é1ü")]);
        agree(
            "concat(s, \"-\", s)",
            &[Some("a"), None],
            &[Some("a-a"), Some("-")],
        );
        agree(
            "split(s, \" \")",
            &[Some("Rest error: x"), Some("one"), Some(""), None],
            &[Some("Rest"), Some("one"), Some(""), None],
        );
    }

    #[test]
    fn date_of_a_datetime_lowers_to_polars() {
        let (df, lookup) = epochs(&[1787569800000, 1787656200000]);
        let (fast, slow) = shown_on_both_paths("date(from_epoch(t, \"ms\"))", &df, &lookup);
        assert_eq!(fast, ["2026-08-24", "2026-08-25"]);
        assert_eq!(slow, ["2026-08-24", "2026-08-25"]);
    }

    /// The formulas at the limit go through on the stack of the main thread; the ones
    /// past it are refused instead of taking the process down.
    #[test]
    fn a_formula_too_deep_is_refused() {
        let at_limit = |n: usize| {
            let open = n / PAREN_DEPTH;
            [
                vec!["a"; n + 1].join(" + "),
                format!("{}a{}", "(".repeat(open), ")".repeat(open)),
                format!("{}a{}", "abs(".repeat(open), ")".repeat(open)),
                format!("{}a{}", "if(a, 1, ".repeat(open), ")".repeat(open)),
                format!("{}a", "not ".repeat(n)),
                format!("{}a", "-".repeat(n)),
            ]
        };
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(move || {
                let df = mock_df(vec![vec!["1".into()]], vec!["a"]);
                for formula in at_limit(MAX_DEPTH) {
                    let expr = Expr::parse(&formula).unwrap();
                    expr.eval(0, &std::collections::HashMap::from([("a", 0)]), &df);
                }
                // Side by side is not deep.
                let list = vec!["-1"; 10_000].join(", ");
                assert!(Expr::parse(&format!("a in ({list})")).is_ok());
                assert!(Expr::parse(&vec!["(a > 1)"; 900].join(" or ")).is_ok());
                assert!(Expr::parse(&vec!["a * 2 > -1"; 900].join(" or ")).is_ok());
                assert!(Expr::parse(&vec!["a * -2 / 3"; 900].join(" - ")).is_ok());

                for formula in at_limit(MAX_DEPTH + PAREN_DEPTH)
                    .into_iter()
                    .chain(at_limit(1_000_000))
                    .chain(["(".repeat(1_000_000)])
                {
                    let err = Expr::parse(&formula).unwrap_err();
                    assert!(err.contains("too deeply nested"), "{err}");
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
