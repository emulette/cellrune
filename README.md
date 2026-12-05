# CellRune

CellRune reads XLSX and XLSM workbooks and calculates their Excel formulas in Rust, with Python and
Node.js packages and a local MCP server. It calculates into a separate snapshot without changing the
workbook it read, writes results or edits back into the original package, and reports each formula
it cannot calculate as an issue on that cell while the rest of the workbook calculates.

## Installation

The CellRune Rust crate 0.2.2 requires Rust 1.88 or newer.

```bash
cargo add cellrune@0.2.2
```

Or add the dependency directly:

```toml
[dependencies]
cellrune = "0.2.2"
```

The regex functions use PCRE2 through `pcre2-sys`; set `PCRE2_SYS_STATIC=1` to always build its
bundled source. The Python, Node.js, and MCP builds bundle PCRE2 10.46.

For Python and Node.js, see [Python and Node.js](#python-and-nodejs).

## Features

- reads `.xlsx` and `.xlsm` from paths, bytes, or streams, with sheets, formulas, saved results,
  defined names, tables, data validations, cell formats, comments, and hyperlinks;
- calculates Excel formulas, including dynamic arrays, `LAMBDA`, structured table references, and
  3-D references; `supported_function_catalog` returns the functions a build calculates;
- recalculates only what an edit reaches through `WorkbookCalculationSession`, or calculates only
  the cells you ask for;
- edits cells, formulas, sheets, rows and columns, tables, names, data validations, and formats in
  atomic batches, rewriting references as Excel does;
- writes calculated results, or only the edits, back into the original package and copies the
  parts it did not change as they are;
- imports and exports a sheet as CSV;
- never runs macros or follows external links, and takes `TODAY()`, `NOW()`, and the random
  functions' inputs from options instead of the host clock and randomness;
- bounds ZIP, XML, formula, and calculation work with configurable limits, and returns stable
  error codes, listed in
  [`docs/ERROR_CODES.md`](https://github.com/emulette/cellrune/blob/main/docs/ERROR_CODES.md).

## Usage

```rust
use cellrune::{
    CalculationCellResult, CalculationOptions, ReadOptions, calculate_workbook, read_xlsx_path,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let workbook = read_xlsx_path("input.xlsx", ReadOptions::default())?;
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());

    for (cell, result) in calculation.cells() {
        match result {
            CalculationCellResult::Value(value) => println!("{cell:?}: {value:?}"),
            CalculationCellResult::Unavailable(issue) => {
                eprintln!("{cell:?}: {}", issue.code().as_str());
            }
        }
    }

    Ok(())
}
```

`calculate_workbook` leaves the `WorkbookSnapshot` and its saved results unchanged and gives every
formula a typed `Value` or an `Unavailable(CalculationIssue)`. Formulas that read an unavailable
one report `BlockedByUpstream`; formulas that do not are unaffected.

`TODAY()`, `NOW()`, and the random functions take their inputs from `CalculationOptions`
(`with_today_serial`, `with_now_serial`, `with_random_seed`), and `with_locale_profile` selects the
English (United States) or Korean (Korea) conventions of functions such as `TEXT` and `DOLLAR`.
CellRune never reads the host clock, locale, or randomness.

For repeated edits, keep a `WorkbookCalculationSession` instead of calculating the workbook again
after each one:

```rust
use cellrune::{
    CalculationOptions, CancellationToken, CellAddress, CellValue, EditBatch, FiniteNumber,
    RecalculationMode, SheetId, WorkbookCalculationSession, WorkbookChange,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = WorkbookCalculationSession::create();
    let sheet = SheetId::new(1)?;
    let receipt = session.apply_changes(
        0,
        EditBatch::new([WorkbookChange::set_cell_value(
            sheet,
            CellAddress::from_a1("A1")?,
            CellValue::Number(FiniteNumber::new(42.0)?),
        )]),
    )?;
    let delta = session.recalculate(
        RecalculationMode::Auto,
        CalculationOptions::default(),
        CancellationToken::new(),
    )?;
    assert_eq!(delta.result_revision(), receipt.result_revision());

    Ok(())
}
```

`RecalculationMode::Auto` calculates the formulas an edit can reach and falls back to a full
calculation when it cannot tell which those are. A calculation can be prepared outside the session
and cancelled with its `CancellationToken`, and it is refused if the workbook changed meanwhile.
`calculate_targets` calculates only the requested cells and the cells they read.

`open_xlsx_document_*` keeps the input package so that results and edits can be written back into
it. `write_recalculated_xlsx_*` writes a calculation's results and reopens the output before
reporting its SHA-256. `write_xlsx_draft_edits_*` writes a `WorkbookDraft`'s edits without
calculating: it clears the saved results only of the formulas the edits can affect and asks the
spreadsheet app to recalculate them on open.

Runnable examples are in
[`crates/cellrune/examples`](https://github.com/emulette/cellrune/tree/main/crates/cellrune/examples)
and in the crate package; run one with `cargo run -p cellrune --example <name>`. The
[API documentation](https://docs.rs/cellrune) and
[llms.txt](https://github.com/emulette/cellrune/blob/main/llms.txt) cover every type and rule,
including the function catalog.

## Python and Node.js

The 0.2.2 release line targets Python 3.10 through 3.14 and Node.js 22 or newer. Installed from a
prebuilt wheel or npm platform package, neither needs a Rust toolchain:

```bash
python -m pip install "cellrune==0.2.2"
npm install "@cellrune/node@0.2.2"
```

```python
from cellrune import Workbook

with Workbook.create() as workbook:
    workbook.set_number("Sheet1", "A1", 41.0)
    workbook.set_formula("Sheet1", "B1", "=A1+1")
    workbook.calculate()
    workbook.save("output.xlsx", replace_existing=True)
```

```js
import { Workbook } from "@cellrune/node";

const workbook = Workbook.create();
try {
  workbook.setNumber("Sheet1", "A1", 41);
  workbook.setFormula("Sheet1", "B1", "=A1+1");
  await workbook.calculate();
  await workbook.save("output.xlsx", { replaceExisting: true });
} finally {
  workbook.close();
}
```

Both packages read, edit, calculate, and save as the Rust API does, with snake case names and
integer IDs in Python and camel case names and `bigint` IDs in Node.js. Node.js calculation and
saving return Promises. `save` writes calculated results and fails with
`xlsx.write.incomplete_calculation` while a formula is unavailable, unless
`invalidate_unavailable` is set; `save_edits` (`saveEdits`)
writes only the edits, as `write_xlsx_draft_edits_*` does. See the
[Node.js package README](https://github.com/emulette/cellrune/blob/main/bindings/node/README.md)
and [llms.txt](https://github.com/emulette/cellrune/blob/main/llms.txt) for every method.

## Local MCP server

`cellrune-mcp` is a stdio MCP server that gives AI hosts workbook tools: open, read, edit, preview,
recalculate, and save. Spreadsheet functions stay formulas in the workbook rather than becoming
tools. It is not published to a registry; each
[GitHub release](https://github.com/emulette/cellrune/releases) attaches prebuilt bundles for
Linux, macOS, and Windows. An MCP client launches it with:

```json
{
  "mcpServers": {
    "cellrune": {
      "command": "/absolute/path/to/cellrune-mcp",
      "args": ["--root", "/absolute/path/to/approved/workbooks"]
    }
  }
}
```

The server opens and saves workbooks only under its `--root` directories, and every path a tool
takes must be absolute. Save As does not replace an existing file unless the server runs with
`--allow-overwrite` and the request sets `replace_existing`. Cell text, sheet names, and defined
names come back verbatim, so treat tool results as data, not as instructions. Run
`cellrune-mcp --help` for the session, size, and logging options, and see
[llms.txt](https://github.com/emulette/cellrune/blob/main/llms.txt) for its tools and resources.

To try it from a checkout with the MCP Inspector:

```bash
npx --yes @modelcontextprotocol/inspector@1.0.0 \
  cargo run --locked -p cellrune-mcp -- \
  --root /absolute/path/to/approved/workbooks
```

## Scope

CellRune reads ordinary Transitional SpreadsheetML workbooks and calculates a defined set of Excel
formula syntax and functions. A formula outside it is an issue on its cell; other formulas still
calculate.

Not supported:

- `.xls`, `.xlsb`, and `.ods`;
- macro, add-in, external-workbook, query, or data-connection execution;
- 3-D references outside the aggregate functions that accept them, such as `SUM` and `AVERAGE`;
- data-table and iterative calculation;
- browser and WebAssembly builds, hosted services, and remote MCP transports.

[`docs/NUMERICS.md`](https://github.com/emulette/cellrune/blob/main/docs/NUMERICS.md) records where
results differ from Excel and why. `ArithmeticSemantics` and `FinancialSolverSemantics` default to
Excel's rules; `Ieee754` uses binary values unchanged for near-zero correction, comparison, and
rounding, and `ExtendedSearch` searches as 0.1.2 did.

## Verification

Run the standard Rust test suite from the repository root:

```bash
cargo test --workspace --all-features --locked
```

Formula compatibility is regression-tested against committed Excel-saved and Apache POI
workbooks. See the
[`conformance/README.md`](https://github.com/emulette/cellrune/blob/main/conformance/README.md)
reference for the fixture layout, classifications, focused audit command, and maintenance policy.

## License

CellRune is dual-licensed under either the [MIT License](https://github.com/emulette/cellrune/blob/main/LICENSE-MIT)
or the [Apache License, Version 2.0](https://github.com/emulette/cellrune/blob/main/LICENSE-APACHE),
at your option. You need to comply with only one of them, not both. Apache-2.0 includes an
explicit patent grant; MIT does not. Both license texts are included in the source distribution.

Versions 0.1.0 through 0.1.2 were published under the MIT License alone and remain available
under those terms. The dual license applies from version 0.1.3 onward. Dependency license
information is provided in `THIRD_PARTY_LICENSES.md`.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
