# CellRune

[![CI](https://github.com/emulette/cellrune/actions/workflows/ci.yml/badge.svg)](https://github.com/emulette/cellrune/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/cellrune)](https://crates.io/crates/cellrune)
[![docs.rs](https://img.shields.io/docsrs/cellrune)](https://docs.rs/cellrune)
[![PyPI](https://img.shields.io/pypi/v/cellrune)](https://pypi.org/project/cellrune/)
[![npm](https://img.shields.io/npm/v/@cellrune/node)](https://www.npmjs.com/package/@cellrune/node)
[![License](https://img.shields.io/crates/l/cellrune)](https://github.com/emulette/cellrune#license)

CellRune opens `.xlsx` and `.xlsm` workbooks and calculates their Excel formulas, without Excel.
It is a Rust library with Python and Node.js packages, plus a local MCP server that lets Claude and
other AI assistants open, edit and recalculate workbooks. Results are saved back into the original
file, and everything CellRune did not change is copied as it was.

[Documentation](https://docs.rs/cellrune) ·
[Examples](https://github.com/emulette/cellrune/tree/main/crates/cellrune/examples) ·
[MCP server](https://github.com/emulette/cellrune/tree/main/crates/cellrune-mcp) ·
[Changelog](https://github.com/emulette/cellrune/blob/main/CHANGELOG.md) ·
[Releases](https://github.com/emulette/cellrune/releases) ·
[llms.txt](https://raw.githubusercontent.com/emulette/cellrune/main/llms.txt)

## Install

```bash
python -m pip install "cellrune==0.2.2"   # Python
npm install "@cellrune/node@0.2.2"        # Node.js
cargo add cellrune@0.2.2                  # Rust
```

The 0.2.2 release line targets Python 3.10 through 3.14 and Node.js 22 or newer, with prebuilt
wheels and npm packages for Windows, macOS and Linux, so neither needs a Rust toolchain.
The CellRune Rust crate 0.2.2 requires Rust 1.88 or newer. The MCP server is a separate download;
see [MCP server](#mcp-server).

## Quick start

`loan.xlsx` has an amount in B1, a yearly rate in B2, a term in months in B3, and
`=PMT(B2/12,B3,-B1)` in B4 on a sheet named `Loan`.

### Python

```python
from cellrune import Workbook

with Workbook.open_path("loan.xlsx") as workbook:
    workbook.calculate()
    print(workbook.read_values("Loan", "B4", "B4")[0][0]["value"])  # 1266.71...
    workbook.set_number("Loan", "B2", 0.05)
    workbook.recalculate()                   # only what depends on B2
    print(workbook.read_values("Loan", "B4", "B4")[0][0]["value"])  # 1342.05...
    workbook.save("loan-5pct.xlsx", replace_existing=True)
```

A workbook written by openpyxl or XlsxWriter has formulas but no saved results. After
`calculate()` and `save()` it has them, and its charts and styles are unchanged.

### Node.js

```js
import { Workbook } from "@cellrune/node";

const workbook = await Workbook.openPath("loan.xlsx");
try {
  await workbook.calculate();
  workbook.setNumber("Loan", "B2", 0.05);
  await workbook.recalculate();
  console.log(workbook.readValues("Loan", "B4", "B4")[0][0].value); // 1342.05...
  await workbook.save("loan-5pct.xlsx", { replaceExisting: true });
} finally {
  workbook.close();
}
```

### Rust

```toml
[dependencies]
cellrune = "0.2.2"
```

```rust
use cellrune::{
    CalculationCellResult, CalculationOptions, CellValue, OpenOptions, RecalculationWriteOptions,
    calculate_workbook, open_xlsx_document_path, write_recalculated_xlsx_path,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = open_xlsx_document_path("loan.xlsx", OpenOptions::default())?;
    let calculation = calculate_workbook(document.workbook(), CalculationOptions::default());

    for (cell, result) in calculation.cells() {
        match result {
            CalculationCellResult::Value(CellValue::Number(n)) => {
                println!("{}: {}", cell.address(), n.get());
            }
            CalculationCellResult::Value(value) => println!("{}: {value:?}", cell.address()),
            CalculationCellResult::Unavailable(issue) => {
                println!("{}: {}", cell.address(), issue.code().as_str());
            }
        }
    }

    write_recalculated_xlsx_path(
        &document,
        &calculation,
        "loan-calculated.xlsx",
        RecalculationWriteOptions::default(),
    )?;
    Ok(())
}
```

More in the [examples](https://github.com/emulette/cellrune/tree/main/crates/cellrune/examples);
from a checkout, run one with `cargo run -p cellrune --example read_and_calculate -- loan.xlsx`.

`TODAY()`, `NOW()` and `RAND()` use the values you pass (`today_serial`, `now_serial` and
`random_seed` in Python and Node.js, `with_today_serial`, `with_now_serial` and `with_random_seed` on
`CalculationOptions` in Rust). Without them those cells come back unavailable, and `save` refuses an incomplete
calculation unless `invalidate_unavailable` is set.

## Features

- **497 Excel functions**, including `XLOOKUP`, `FILTER`, `LET`, `LAMBDA`, `GROUPBY`,
  `TEXTSPLIT` and `REGEXTEST`, with dynamic arrays, structured table references and 3-D
  references. `function_catalog()` (Python), `functionCatalog()` (Node.js) and
  `supported_function_catalog()` (Rust) list them.
- **One bad formula doesn't stop the rest.** A formula CellRune cannot calculate is reported on its
  own cell with an [error code](https://github.com/emulette/cellrune/blob/main/docs/ERROR_CODES.md),
  and the rest of the workbook still calculates.
- **Edits like Excel does.** Set cells and formulas; insert, delete and move rows, columns and
  sheets; change tables, names and data validations. References are rewritten to follow.
- **Recalculates only what changed**, or only the cells you ask for.
- **Saves into the original file.** Results, or only your edits, go back into the `.xlsx` or
  `.xlsm`; charts, pivot tables, macros and other parts CellRune did not touch are copied as they
  were.
- **CSV in and out** for a single sheet.
- **English (US) and Korean (ko-KR)** conventions for `TEXT`, `DOLLAR` and double-byte text
  functions such as `LENB`.
- **Safe on files you didn't write.** Macros never run, external links are never followed, and
  reading stops at size limits (by default 256 MiB of archive and 5 million cells).

[docs/SESSIONS.md](https://github.com/emulette/cellrune/blob/main/docs/SESSIONS.md) describes
reading, editing, calculating and saving from Python, Node.js and MCP,
[docs/FUNCTIONS.md](https://github.com/emulette/cellrune/blob/main/docs/FUNCTIONS.md) how
formulas and individual functions behave, and
[docs/NUMERICS.md](https://github.com/emulette/cellrune/blob/main/docs/NUMERICS.md) where results
differ from Excel.

## MCP server

`cellrune-mcp` gives Claude and other MCP clients workbook tools: open, read, edit, preview,
recalculate and save. Excel functions stay inside formulas rather than becoming tools. It is listed
in the official MCP Registry as `io.github.emulette/cellrune`.

- **Claude Desktop:** download `cellrune-mcp-<version>.mcpb` from the
  [latest release](https://github.com/emulette/cellrune/releases/latest) and open it. Claude asks
  which folder the server may use.
- **Claude Code:** download the archive for your platform from the same release, then run
  `claude mcp add cellrune -- /path/to/cellrune-mcp --root /path/to/workbooks`.
- **Other clients:**

  ```json
  {
    "mcpServers": {
      "cellrune": {
        "command": "/path/to/cellrune-mcp",
        "args": ["--root", "/path/to/workbooks"]
      }
    }
  }
  ```

Prebuilt for Linux x64, macOS on Apple silicon and Windows x64. `--root` is the folder the server
may open and save in; repeat it for more. It does not replace an existing file unless started with
`--allow-overwrite`. Options, tools and running it from source:
[crates/cellrune-mcp](https://github.com/emulette/cellrune/tree/main/crates/cellrune-mcp).

## Not supported

- `.xls`, `.xlsb` and `.ods` files
- Running macros, add-ins, queries or data connections
- Opening linked workbooks; formulas read the values the file stores for them
- 3-D references outside the functions that accept them, such as `SUM` and `AVERAGE`
- Data tables and iterative calculation
- Browser/WebAssembly builds and remote MCP

## Building from source

The regex functions use PCRE2 through `pcre2-sys`, which needs a C compiler; set
`PCRE2_SYS_STATIC=1` to always build its bundled source. The Python, Node.js and MCP builds bundle
PCRE2 10.46.

```bash
cargo test --workspace --all-features --locked
```

The formula tests run against Excel-saved and Apache POI workbooks; see
[conformance/README.md](https://github.com/emulette/cellrune/blob/main/conformance/README.md).

## License

Licensed under either of the [MIT License](https://github.com/emulette/cellrune/blob/main/LICENSE-MIT)
or the [Apache License, Version 2.0](https://github.com/emulette/cellrune/blob/main/LICENSE-APACHE),
at your option. Dependency licenses are listed in
[THIRD_PARTY_LICENSES.md](https://github.com/emulette/cellrune/blob/main/THIRD_PARTY_LICENSES.md).

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
