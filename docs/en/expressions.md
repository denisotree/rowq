# Expressions

> 🇷🇺 [Эта страница на русском](../ru/expressions.md) · [← Documentation index](README.md)

rowq has a small expression language used in two places:

- **Computed columns** — press `=` and type an expression to add a new column.
- **Expression row-select** — press `|`, then `!=` followed by an expression, to
  select every row where the expression is true (e.g. `|!=amount > 1000`).

![Adding a computed column](https://raw.githubusercontent.com/denisotree/rowq/master/.github/assets/compute.gif)

## Referencing columns

Write a column name directly. Bare names work when they have no spaces or
special characters:

```text
revenue / units
age * 2
```

Anything else goes in backticks — a space, a dash, a bracket:

```text
`amount due` * 1.2
`price (net)` + `tax owed`
```

Double quotes will not do instead: `"amount due"` is a text literal, and
arithmetic on it can only produce NULL, so it is refused rather than answered
with a column of nothing.

In the input prompt, press `Tab` to autocomplete column names.

## Literals

| Kind | Examples |
|------|----------|
| Number | `42`, `3.14`, `-5` |
| Negation | A leading minus is an expression: `-quantity`, `if(x, a, -b)` |
| String | `"Engineering"`, `"N/A"` |
| Date | `"2024-01-31"` (`YYYY-MM-DD`), in quotes: without them it is refused. A subtraction of such numbers has spaces: `2024 - 10 - 31` |

## Operators

| Category | Operators |
|----------|-----------|
| Arithmetic | `+` `-` `*` `/` |
| Comparison | `==` `!=` `<` `>` `<=` `>=` |
| Membership | `value in (a, b, c)` |

`+` also concatenates when applied to strings. Comparisons produce a boolean,
which is what the `|!=` row-select uses.

A text column stays text: `concat(sku, "-", size)` keeps `007` as written. Where an
operation needs a number or a date, text that reads as one is used as one — `sku * 2`,
`code == 7`, `year(updated_at)` and `updated_at - 7` work on text columns too.

A division by zero is NULL, `0 / 0` included, so `a / b > 5` does not select a row whose
`b` is 0. In `rowq_calc` it is an error.

```text
salary > 90000
department == "Engineering"
status != "closed"
region in ("North", "South")
contains(name, "^A")
```

Combine conditions with `and`, `or` and `not`. `or` binds loosest, then `and`,
then `not`, so `a and b or c` reads as `(a and b) or c` — parenthesise when you
mean otherwise:

```text
department == "Engineering" and age > 40
department == "HR" or department == "Marketing"
not (status == "closed")
(region == "North" or region == "South") and amount > 1000
```

> An operand that is not a genuine boolean makes the whole clause null rather
> than quietly counting as false, so a broken comparison cannot be negated into
> a confident answer.

A missing value (NULL, an empty CSV field) neither equals nor differs from anything:
`==`, `!=`, `<`, `>` and `in` with one give NULL, not false. A row select leaves such
rows out, so `status != "closed"` does not select the rows with no status, and neither
does `not (status == "closed")`. In the MCP server, `is_empty` selects them. A list in
`in` works as `==` joined with `or`: a match is true even beside a NULL, no match beside
one is NULL.

## Functions

### Strings

| Function | Result |
|----------|--------|
| `concat(a, b, …)` | Join values into one string |
| `split(s, delim)` | First field of `s` split on `delim` |
| `substring(s, start, len)` | Substring (0-based start) |
| `len(s)` | Length of the string |
| `contains(s, regex)` | True when `s` matches the regular expression |
| `regexp_replace(s, regex, replacement)` | Every match replaced; `$1`, `${name}` or `\1` insert a group, `$$` a literal `$` |
| `regexp_extract(s, regex)` / `regexp_extract(s, regex, group)` | The first match, or one group of it (0 is the whole match); NULL when nothing matches |
| `json_get(s, path)` | The value at `path` in the JSON text `s`: `$`, then `.key`, `["key"]` or `[index]`, as `"$.geo.city"`. NULL when nothing is there or `s` is not JSON |

The pattern (and the replacement) must be text in quotes, not a column — it is
checked, and compiled once, when the expression is read. Flags go inside the
pattern: `(?i)` for case-insensitive.

```text
regexp_replace(regexp_replace(message, "[0-9a-f]{8,}", "H"), "[0-9]+", "N")   # a log line's template
regexp_extract(message, "(?i)https?://([A-Za-z0-9.-]+)", 1)                   # the host in a URL
json_get(application_client, "$.country_code")                                # a field of a JSON column
```

`json_get` gives the column the type its values share — whole numbers, numbers,
`true`/`false` — or keeps it text; a zero-padded value such as `"00123"` stays
text. JSON's own `"42"` and `42` both read as the number 42. For several keys of
one JSON column, the `expand_json` operation (`zJ`) parses each cell once.

### Math

| Function | Result |
|----------|--------|
| `abs(x)` | Absolute value |
| `round(x)` / `round(x, places)` | Rounded half away from zero; `places` is a whole number, −28 to 28 |
| `floor(x)` / `ceil(x)` | Down / up to a whole number |
| `sqrt(x)` `exp(x)` | Square root, eˣ |
| `ln(x)` `log10(x)` `log(x, base)` | Logarithms |

The names and rounding are the same as in `rowq_calc`. A result outside the
function's domain — `sqrt(-1)`, `ln(0)` — is NULL, and so is a value that is not
a number. The result is always a decimal number.

```text
round(abs(value - 67184) / 18852, 2)     # a z-score to two places
ln(requests + 1)
```

### Dates & time

| Function | Result |
|----------|--------|
| `year(d)` `month(d)` `day(d)` | Parts of a date |
| `hour(dt)` `minute(dt)` | Parts of a datetime |
| `today()` | Current date, in UTC |
| `now()` | Current datetime, in UTC — the clock the columns are held in |
| `date(s)` | Parse a value into a date |
| `date_format(d, fmt)` | Format a date with a `strftime` pattern, as `%Y-%m-%d %H:%M` |
| `from_epoch(x, unit)` | Integer seconds, milliseconds, microseconds or nanoseconds since 1970 (`"s"`, `"ms"`, `"us"`, `"ns"`) as a UTC datetime |
| `time_bucket(dt, width)` | The start of the bucket `dt` falls in; `width` is a whole number of `s`, `m`, `h` or `d`, as `"10m"` or `"1h"` |

`year` … `minute` give whole numbers. On a date or datetime column they — and
`date_format`, `from_epoch`, `time_bucket` — run vectorised; on text they parse
each value.

```text
hour(Time)                                  # 24 groups for an hourly profile
time_bucket(from_epoch(ts_ms, "ms"), "10m") # ten-minute buckets
```

**Epoch columns are recognised when a table file is read.** An integer column
named like a time — `time`, `ts`, `timestamp`, `datetime`, `date`, `epoch`, or a
name ending `_time`, `_ts`, `_timestamp`, `_at` — whose every value is an epoch
in one unit (s, ms, µs or ns, years 2001–2286) is shown as a UTC datetime. The
file still holds the integers: saving writes them back, and `t` → Integer
restores them. In the MCP server `rowq_inspect` notes such a column, and
`"detect_epoch": false` on the source keeps the integers. JSON, JSON Lines, YAML,
TOML and markdown are left as they are: their numbers are the values the JSON holds.

A datetime that carries a time zone (Parquet, Arrow) is shown, compared and
computed in UTC — write a filter's moment in UTC. Saving to Parquet or Arrow puts
the zone back; `rowq_inspect` names it.

### Conditionals

| Function | Result |
|----------|--------|
| `if(cond, a, b)` | `a` when `cond` is true, else `b` |

```text
if(salary > 100000, "senior", "standard")
concat(first_name, " ", last_name)
year(hire_date)
```

### Aggregates over the whole column

| Function | Result |
|----------|--------|
| `sum(col)` | Total of the column |
| `count(col)` | Number of values |
| `mean(col)` | Average |
| `min(col)` / `max(col)` | Smallest / largest |

These read the whole column, not the row, which is what makes a share of the
total one expression:

```text
amount / sum(amount)     # this row's share of the table
```

> In a row select an aggregate makes one verdict about the table rather than a
> test per row: `|!=mean(age) > 30` is true for every row or for none. To
> compare a row against the average, put the aggregate on one side of an
> ordinary comparison — `age > mean(age)`.

## Date arithmetic

| Expression | Meaning |
|------------|---------|
| `date + n` / `date - n` | Add / subtract `n` whole **days**; a fraction is dropped, so `+ 1.5` is one day and `+ 0.5` none |
| `date1 - date2` | Number of **days** between two dates |
| `datetime + n` / `datetime - n` | Add / subtract `n` **seconds**; a fraction counts to the microsecond |
| `datetime1 - datetime2` | Number of **seconds** between two datetimes, with the fraction |
| `date - datetime`, `datetime - date` | Number of **seconds**, the date counted from its midnight |

A difference is a number inside a larger formula too: `(end - start) / 60` is minutes,
`end - start > 3600` is longer than an hour. A Parquet or Arrow column of durations
counts in seconds the same way, though the table shows `500ms`; a filter of the MCP
server compares it as seconds too (`{"col": "k", "op": "gt", "value": 0.5}`). `min` and `max` of dates are dates, and of datetimes
datetimes, so `d - min(d)` is the days since the first one; `mean` of either is a
datetime.

```text
order_date + 30          # 30 days later
ship_date - order_date   # days to ship
```

## Type coercion

Values are coerced as needed — numeric strings become numbers in arithmetic,
booleans become `1` / `0`, and nulls pass through most operations. The resulting
column type is inferred (a division yields a float, `year(...)` an integer, and
so on); adjust it afterwards with `t`.

## Worked examples

```text
# Computed columns ( = )
revenue / units                         # price per unit
concat(city, ", ", country)             # combined label
if(score >= 60, "pass", "fail")         # bucket
year(created_at)                        # extract year

# Row select ( | then the expression )
|!=amount > 1000                        # high-value rows
|!=department == "Sales"                # one department
|!=region in ("North", "South")         # a set of regions
```

After an expression row-select, the matched rows are **selected** (not hidden).
Turn them into their own sheet with `"`, delete the rest with `d`, or copy them
with `yr`.
