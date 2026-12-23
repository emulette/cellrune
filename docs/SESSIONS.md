# Workbook sessions

An open workbook is a session: it holds the workbook, your edits, the current calculation and at
most one retained preview. The Python package, the Node.js package and the MCP server share one
session implementation, so everything here applies to all three unless it says otherwise. Rust users
work with the [`cellrune` crate](https://docs.rs/cellrune) directly.

- [Names and surfaces](#names-and-surfaces)
- [Opening and limits](#opening-and-limits)
- [Reading](#reading)
- [Editing](#editing)
- [Receipts and inverses](#receipts-and-inverses)
- [Calculating](#calculating)
- [Previews](#previews)
- [Saving](#saving)
- [Errors](#errors)

## Names and surfaces

This page uses the Python and MCP spelling, snake case. **Node.js uses camel case** for methods,
options, fields, limit names and change kinds: `set_value` is `setValue`, `table_id` is `tableId`.
Other string values keep their spelling in Node.js, such as `very_hidden`, `excel_1900`,
`date_time` and `preview_results`; only the result kinds of `inspectDefinedName` are camel case too.
MCP tools are the method name with a `workbook_` prefix, except where the tables below say
otherwise.

| | Python | Node.js | MCP |
| --- | --- | --- | --- |
| Calls | Synchronous; the interpreter lock is released while they work | `openPath`, `fromBytes`, `scanCapabilities`, `functionUsage`, `toCsv`, the calculating calls, `applyChanges`, `applyChangesV2`, `writeValues`, `importSheet`, `previewChanges`, `commitPreview` and the four saves return a Promise; the rest are synchronous | Tools; every call takes the `session_id` that create or open returned |
| Revisions, preview IDs, delta cursors | `int` | `bigint` | JSON integer |
| Session in use by another call | Waits; only `cancel_calculation` and `calculation_active` fail with `interop.session.unavailable` | Synchronous calls fail with `interop.session.unavailable`; Promise calls wait | Waits; `workbook_close` fails with `mcp.session.busy` |
| Closing | `close()` or a `with` block | `close()` | `workbook_close`, idle expiry or eviction |

A calculation runs without holding the session, so other calls can go ahead meanwhile. `close()` can
be called twice. It cancels an active calculation and discards the retained preview and unsaved
edits; later calls fail with `interop.session.closed`.

The MCP server's paths, session eviction and response limits are in its
[README](../crates/cellrune-mcp/README.md).

## Opening and limits

| | Python | Node.js | MCP |
| --- | --- | --- | --- |
| New workbook with one sheet, `Sheet1` | `Workbook.create()` | `Workbook.create()` | `workbook_create` |
| `.xlsx` or `.xlsm` file | `Workbook.open_path(path)` | `await Workbook.openPath(path)` | `workbook_open` |
| `.xlsx` or `.xlsm` bytes | `Workbook.from_bytes(data)` | `await Workbook.fromBytes(bytes)` | |
| CSV | `Workbook.from_csv(data)` | `Workbook.fromCsv(bytes)` | `workbook_open_csv` |

### CSV

CSV is RFC 4180 text in UTF-8 and opens as one sheet. Options are `sheet_name` (default `Sheet1`),
`delimiter` (`,`, `;`, `|`, a tab or a space; default `,`) and `max_cells`. An unquoted decimal
number, `TRUE`, `FALSE` or error value becomes that type; every other field, and every quoted
field, is text. Nothing becomes a formula.

`to_csv(sheet, delimiter=, max_cells=)` (`workbook_export_csv` in MCP) writes A1 through the last
used cell, formulas as their calculated values. A sheet with formulas needs a current calculation.

> Text is exported unchanged. A spreadsheet app reads a field starting with `=`, `+`, `-` or `@` as
> a formula, so neutralize untrusted text before someone opens the file in one.

### Limits

Limits are objects keyed by limit name. A name you omit keeps its default, and values must be
positive integers.

| Option | Accepted by | Names |
| --- | --- | --- |
| `read_limits` | `open_path`, `from_bytes` | Package: `max_archive_bytes`, `max_entries`, `max_entry_uncompressed_bytes`, `max_total_uncompressed_bytes`, `max_compression_ratio`, `max_xml_depth`, `max_xml_attributes`<br>Cells and text: `max_sheets`, `max_cells_per_sheet`, `max_total_cells`, `max_shared_strings`, `max_shared_string_bytes`, `max_total_shared_string_bytes`, `max_total_cell_text_bytes`<br>Names, formulas and tables: `max_defined_names`, `max_formula_bytes`, `max_total_formula_bytes`, `max_merged_ranges`, `max_tables`, `max_table_columns`, `max_table_name_bytes`, `max_table_filter_items`, `max_table_filter_text_bytes`<br>Phonetics: `max_phonetic_runs_per_item`, `max_total_phonetic_runs`, `max_annotated_cells`, `max_phonetic_text_bytes`, `max_total_phonetic_text_bytes` |
| `calculation_limits` | `calculate`, `recalculate`, `preview_changes` | `max_formula_tokens`, `max_formula_source_bytes`, `max_formula_ast_nodes`, `max_formula_nesting_depth`, `max_dependency_edges`, `max_reference_areas`, `max_array_cells`, `max_text_length`, `max_function_iterations`, `max_let_bindings`, `max_lambda_depth`, `max_lambda_invocations` |
| `write_limits` | all saves | Package: `max_output_archive_bytes`, `max_entries`, `max_entry_uncompressed_bytes`, `max_total_uncompressed_bytes`, `max_rewritten_xml_bytes`, `max_xml_depth`, `max_relationships`, `max_content_types`, `max_temporary_storage_bytes`, `max_verification_read_bytes`<br>Cells: `max_edited_sheets`, `max_edited_cells`, `max_materialized_formula_cells`, `max_materialized_spill_cells`, `max_shared_strings`, `max_shared_string_bytes`<br>Phonetics: `max_phonetic_runs_per_cell`, `max_total_phonetic_runs`, `max_annotated_cells`, `max_phonetic_text_bytes`, `max_total_phonetic_text_bytes` |

MCP clients can set only `write_limits`, up to a maximum the server's operator chooses.

## Reading

Reading never calculates.

| Method | Returns |
| --- | --- |
| `summary()` | Revision, fingerprint, document kind, date system and the sheets; see [Summary](#summary) |
| `read_range(sheet, start, end)` | A page of cells with formula, value and number format; see [Ranges](#ranges) |
| `read_values(sheet, start, end)` | The whole rectangle as rows of [values](#values), at most 1,048,576 cells. Not in MCP |
| `read_formats(sheet, start, end)` | A page of cell formats, with column widths and row heights; see [Formats](#formats) |
| `defined_names()` | A page of names: `name`, `scope_sheet`, `formula`, `hidden`, as `set_defined_name` takes them |
| `inspect_defined_name(name, current_sheet=)` | What a name refers to: `rectangular`, `three_dimensional`, `non_rectangular`, `empty_reference`, `dynamic_formula`, `constant`, `external_reference`, `invalid`, `unsupported` or `not_found` |
| `data_validations(sheet)`, `hyperlinks(sheet)`, `comments(sheet)`, `phonetics(sheet)` | Pages of a sheet's [annotations](#annotations) |
| `diagnostics()` | A page of what opening the workbook reported: `code`, `severity`, `message`, `location` |
| `check_formula(sheet, formula)` | Whether a formula parses, where it fails, and the functions and references it uses. Writes nothing |
| `function_usage()` | How often the workbook calls each function, whether it is supported, and sample cells |
| `scan_capabilities()` | A page of formulas with whether each is supported and why not |
| `precedents(sheet, address)` | A page of what a cell's formula reads |
| `dependents(sheet, address)` | A page of the formulas that read a cell directly |
| `affected_formulas(sheet, address)` | A page of every formula a change of the cell recalculates |

`precedents`, `dependents` and `affected_formulas` need a current calculation. Formulas whose
references depend on values, such as `INDIRECT`, are marked `dynamic`, and
`unlisted_dynamic_formulas` counts those that could read the cell after a value changes.

In `function_usage()`, `call_count` is an `int` in Python, a `bigint` in Node.js and a decimal string
in MCP; 18446744073709551615 means at least that many.

Two calls need no session: `function_catalog()` lists the supported functions (in pages in MCP), and
`format_display_text(value, format_code)` returns the text Excel shows for a value and a number
format. Neither MCP tool has the `workbook_` prefix.

### Paging

Pages take `offset` (zero-based) and `limit` (default 1,000, at most 10,000), and return the total
and `next_offset`, which is null on the last page. [Preview details](#previews) and
[deltas](#deltas) use cursors instead.

### Summary

`semantic_revision` is the number edits expect; see [Revisions](#revisions).
`full_calculation_on_load` is true when the file asks the spreadsheet app to recalculate on opening,
in which case its saved results may be placeholders. `diagnostic_count` leaves out the presentation
diagnostics that `diagnostics()` also returns.

Each sheet has its `id`, `name`, `visibility`, `cell_count`, `used_range`, `merged_ranges`,
`tables` (with the table and column IDs that table edits take) and `auto_filter`. These appear only
when the sheet has them:

| Field | Value |
| --- | --- |
| `auto_filter_filtered_columns` | Zero-based columns of the filter that have criteria |
| `hidden_rows`, `hidden_columns` | A1 spans such as `2:4` and `D:F` |
| `row_outlines`, `column_outlines` | Spans of `first`, `last`, `level`, `collapsed` |
| `frozen_pane` | `rows`, `columns` |
| `tab_color` | A [color](#formats) |

In MCP the lists that grow with a sheet are numbers: `merged_range_count`, `column_count` of a
table, `hidden_row_range_count`, `hidden_column_range_count`, `row_outline_count` and
`column_outline_count`. `workbook_sheet_details(sheet, section, offset, limit)` returns one of
them in pages: `merged_ranges`, `table_columns`, `hidden_rows`, `hidden_columns`, `row_outlines` or
`column_outlines`.

### Ranges

A `read_range` cell has:

| Field | Value |
| --- | --- |
| `address`, `formula` | The formula starts with `=`; null for a cell without one |
| `source_value`, `source_value_state` | The value in the workbook, and whether it is a `literal`, a formula's `saved` result, `missing` or `invalid` |
| `calculated` | The current calculated result, or null when there is none |
| `number_format` | `id`, `code` and `kind`: `general`, `number`, `date`, `time`, `date_time`, `duration` or `text` |

Options change the form of the page. `offset`, `limit` and `next_offset` count positions of the
range in every form.

| Option | Effect |
| --- | --- |
| `omit_empty` | Leaves out cells with no value, formula or result |
| `values_only` | Returns `values`, each an `address` and a `value`, instead of `cells` |
| `compact` | Returns `rows` of values, one per worksheet row, instead of `cells`. Only the first row can start after the first column. With `omit_empty`, only empty cells at the end of a row are left out |
| `max_bytes` | Returns the longest prefix whose JSON fits |
| `display_text` | Adds `display_text`, the text Excel shows for the value (`display_rows` with `compact`). It uses the workbook's date system and the calculation's locale, and is absent for an empty cell, an unavailable result or a format CellRune cannot display |

### Values

A value is an object with a `kind`: `blank`, `number`, `text`, `logical` or `error`, all but `blank`
with a `value`. Reads can also return `unsupported` and `unavailable`.

`read_values`, `values_only` and `compact` give a cell's result from the current calculation,
including cells an array spills into. Without a current calculation they give the literal or the
result saved in the file, or `blank`.

A formula CellRune could not calculate is `unavailable`, with a
[`code`](ERROR_CODES.md#calculation-issues-calculationissuecode), `message` and `detail`, and where
they apply:

| Field | Present for | Value |
| --- | --- | --- |
| `limit` | `calculation.resource_limit_exceeded` | Name of the calculation limit |
| `cause` | `calculation.blocked_by_upstream` | First direct precedent that could not be calculated |
| `cycle_cells` | `calculation.circular_reference` | First 64 formulas of the cycle |

### Formats

A `read_formats` cell has a `format` of four parts, and empty cells are included. The page also has
the range's `column_widths` and its own rows' `row_heights`.

| Part | Fields |
| --- | --- |
| `font` | `name`, `size`, `bold`, `italic`, `underline`, `strike`, `color` |
| `fill` | `kind` `pattern` with `pattern`, `foreground`, `background`; or `kind` `gradient` |
| `border` | `left`, `right`, `top`, `bottom`, `diagonal`, each a `style` and `color`; `diagonal_up`, `diagonal_down` |
| `alignment` | `horizontal`, `vertical`, `wrap_text`, `shrink_to_fit`, `indent`, `text_rotation` |

A color has a `kind` of `argb` (with `argb`), `theme` or `indexed` (with `index`) or `automatic`,
and a `tint` from -1 to 1.

### Annotations

| Method | Entry |
| --- | --- |
| `data_validations` | `ranges`, `validation_type`, `operator`, `formula1`, `formula2`, `allow_blank`, `in_cell_dropdown`, `show_input_message`, `show_error_message`, `error_style`, `error_title`, `error_message`, `prompt_title`, `prompt_message` |
| `hyperlinks` | `range`, `target`, `location`, `display`, `tooltip` |
| `comments` | `address`, `author`, `text`; a threaded comment also has `replies` of `author`, `text` |
| `phonetics` | `address`, `runs` of `start_utf16`, `end_utf16`, `text`; `properties` (`font_id`, `phonetic_type`, `alignment`) or null; `visible` |

`validation_type`, `operator`, `error_style`, `phonetic_type` and phonetic `alignment` hold the
file format's own tokens, such as `textLength`, `notBetween` and `fullwidthKatakana`. Validation
formulas have no leading `=`. Phonetic run offsets count UTF-16 code units, end excluded.

## Editing

`apply_changes(expected_revision, changes)` applies a list of changes in order, all or none.
`apply_changes_v2` takes the same list and accepts every change on this page; the first two tables
below are all that `apply_changes` accepts.

```python
revision = workbook.summary()["semantic_revision"]
receipt = workbook.apply_changes_v2(revision, [
    {"kind": "insert_rows", "sheet": "Loan", "row": 1, "count": 1},
    {"kind": "set_value", "sheet": "Loan", "address": "A1",
     "value": {"kind": "text", "value": "Loan terms"}},
])
workbook.apply_changes_v2(receipt["result_revision"], receipt["inverse"]["changes"])  # undo
```

Sheet names ignore case, and rows and columns are one-based numbers. Later changes see what earlier
ones did, so a batch can add a sheet and write to it, and can no longer reach a sheet it deleted. An
unknown field fails the batch. A batch holds at most 100,000 changes.

| Shortcut | Does |
| --- | --- |
| `write_values(sheet, start, rows)` | Writes equal-length rows of values from `start` as one batch; `blank` clears. Not in MCP |
| `set_number`, `set_text`, `set_logical`, `set_error`, `set_blank`, `set_formula`, `clear_cell` | Edit one cell. Not in MCP |
| `add_sheet`, `rename_sheet`, `delete_sheet` | Edit one sheet. Not in MCP |
| `import_sheet(expected_revision, source, sheet, position)` | Copies a sheet from another open workbook, or this one; see [Importing a sheet](#importing-a-sheet) |

All but `import_sheet` apply at the current revision.

### Revisions

An edit names the `semantic_revision` it was made against, and fails with
`session.revision_mismatch` if the workbook has moved on. A batch raises the revision by one if it
changes anything formulas or calculation can depend on. After that the calculation is no longer
current: recalculate before a complete save or a dependency read.

The **Rev.** column below says whether a change raises the revision. Setting what is already there
does not.

### Cells, sheets and names

| Kind | Fields | Rev. | Notes |
| --- | --- | --- | --- |
| `set_value` | `sheet`, `address`, `value` | yes | `blank` clears the cell. Text in a table's header cell renames the column |
| `set_formula` | `sheet`, `address`, `formula`, `dynamic_range`?, `dynamic_array`? | yes | `formula` starts with `=` and parses, or the call fails with `validation.formula_syntax_invalid`. `dynamic_range` is the range a dynamic array spills into; `dynamic_array: true` marks one whose range is unknown |
| `clear_cell` | `sheet`, `address` | yes | |
| `set_number_format` | `sheet`, `address`, `id`, `code`?, `format_kind` | yes | The cell must exist. `format_kind` is a `number_format` `kind` |
| `add_sheet` | `name` | yes | Added last |
| `rename_sheet` | `sheet`, `new_name` | yes | References follow |
| `delete_sheet` | `sheet` | yes | References become `#REF!`. The last visible sheet cannot be deleted |
| `move_sheet` | `sheet`, `position` | yes | Zero-based tab position, counting chart sheets |
| `copy_sheet` | `sheet`, `position` | yes | Named `Name (2)` or the next free number |
| `set_sheet_visibility` | `sheet`, `visibility` | yes | `visible`, `hidden` or `very_hidden` |
| `set_sheet_auto_filter` | `sheet`, `range` | yes | Null removes the filter |
| `set_defined_name` | `name`, `scope_sheet`?, `formula`, `hidden` | yes | Adds or replaces. Without `scope_sheet` the name belongs to the workbook |
| `remove_defined_name` | `name`, `scope_sheet`? | yes | |
| `rename_defined_name` | `name`, `scope_sheet`?, `new_name` | yes | Formulas follow |
| `set_date_system` | `date_system` | yes | `excel_1900` or `excel_1904` |
| `set_calculation_hints` | `mode`?, `calculation_id`?, `full_calculation_on_load`?, `force_full_calculation`?, `iterative_calculation`? | yes | Replaces all of them; an omitted field is unset. `mode` is `automatic`, `automatic_except_data_tables` or `manual` |

A `?` marks an optional field.

### Rows, columns and ranges

References follow these edits as they do in Excel.

| Kind | Fields | Rev. | Notes |
| --- | --- | --- | --- |
| `insert_rows` | `sheet`, `row`, `count` | yes | Inserted before `row` |
| `insert_columns` | `sheet`, `column`, `count` | yes | Inserted before `column` |
| `delete_rows`, `delete_columns` | `sheet`, `first`, `last` | yes | |
| `move_rows`, `move_columns` | `sheet`, `first`, `last`, `destination` | yes | `destination` is where the first moved line lands |
| `move_range` | `sheet`, `source`, `destination` | yes | `destination` is the top-left cell |
| `copy_range` | `sheet`, `source`, `destination_sheet`?, `destination` | yes | `destination` is a range that repeats the source a whole number of times |

### Tables and filters (v2)

`table_id` and `column_id` come from [`summary()`](#summary).

| Kind | Fields | Rev. | Notes |
| --- | --- | --- | --- |
| `create_table` | `sheet`, `range`, `name`? | yes | The first row is the header |
| `rename_table` | `table_id`, `new_display_name` | yes | Formulas follow |
| `rename_table_column` | `table_id`, `column_id`, `new_name` | yes | Formulas follow |
| `set_table_range` | `table_id`, `range` | yes | The whole new range, header and totals rows included; the header row stays, new columns take their names from the header cells, and references and data validations covering all data rows change with them |
| `convert_table_to_range` | `table_id` | yes | Structured references become cell references |

### Layout and formats (v2)

| Kind | Fields | Rev. | Notes |
| --- | --- | --- | --- |
| `clear_range` | `sheet`, `range`, `content` | if a value, formula or number format changes | `contents`, `formats` or `all` |
| `merge_cells` | `sheet`, `range` | yes | Keeps the top-left value. Refused over a merged range, table, array or spill |
| `unmerge_cells` | `sheet`, `range` | yes | |
| `set_rows_hidden` | `sheet`, `first`, `last`, `hidden` | yes | `SUBTOTAL` and `AGGREGATE` can skip hidden rows |
| `set_columns_hidden` | `sheet`, `first`, `last`, `hidden` | no | |
| `set_row_outline`, `set_column_outline` | `sheet`, `first`, `last`, `level`, `collapsed`? | no | `level` 0 to 7 |
| `set_column_width` | `sheet`, `first`, `last`, `width` | no | 0 to 255; null restores the default |
| `set_row_height` | `sheet`, `row`, `height` | no | 0 to 409; null restores the default |
| `set_frozen_pane` | `sheet`, `rows`, `columns` | no | Zero for both unfreezes |
| `set_tab_color` | `sheet`, `color` | no | Null removes it |
| `set_cell_format` | `sheet`, `address`, `font`?, `fill`?, `border`?, `alignment`? | no | See below |

`set_cell_format` takes the parts [`read_formats`](#formats) returns. `font`, `border` and
`alignment` change only the properties you give: `{"font": {"bold": true}}` keeps the font's name,
size and color, and a null `name`, `size` or `color` removes that property. A border line you give
replaces that line. `fill` is a `pattern` with optional `foreground` and `background`, and replaces
the whole fill.

### Annotations and data validation (v2)

None of these raise the revision.

| Kind | Fields | Notes |
| --- | --- | --- |
| `set_hyperlink` | `sheet`, `range`, `target`?, `location`?, `display`?, `tooltip`? | `target` is an external address, `location` a place in the workbook |
| `clear_hyperlinks` | `sheet`, `range` | Removes every link that overlaps the range |
| `set_comment` | `sheet`, `address`, `text`, `author`? | Refused on a threaded comment |
| `clear_comment` | `sheet`, `address` | Refused on a threaded comment |
| `set_phonetics` | `sheet`, `address`, `runs`, `visible`?, `properties`? | The cell must hold literal text. `font_id` must be 0 |
| `clear_phonetics` | `sheet`, `address` | Needed before replacing annotated text |
| `set_data_validation` | `sheet`, `rule` | `rule` is a `data_validations` entry. Its cells leave every other rule |
| `clear_data_validations` | `sheet`, `ranges` | Takes the ranges out of every rule |
| `remove_data_validation` | `sheet`, `index` | Zero-based, counted after the earlier changes of the batch |
| `set_data_validations` | `sheet`, `rules` | Replaces the sheet's rules |

### Importing a sheet

`import_sheet` keeps the sheet's name, or uses `Name (2)` if it is taken, and brings the sheet's
tables and the names that read it. It fails with `validation.sheet_import_unsupported` when the
sheet refers to another sheet or has content it cannot carry, such as data validations, hyperlinks,
comments, conditional formats or drawings, or when the workbooks' date systems differ. Print
settings are not copied. In MCP the source is a `source_session_id`.

## Receipts and inverses

Every batch, `write_values` and `import_sheet` return a receipt:

| Field | Value |
| --- | --- |
| `base_revision`, `result_revision` | Revision before and after; use the second for the next edit |
| `applied_change_count` | Changes in the batch |
| `changed_cells` | Cells whose stored content or format changed |
| `calculation_changed_cells` | Those whose change can affect results |
| `created_sheet_ids` | Sheets added, copied or imported |
| `changed_table_ids` | Tables changed or created. `apply_changes_v2` only |
| `topology_changed`, `calculation_metadata_changed` | Whether formulas or references changed, and whether calculation settings did |
| `inverse` | How to undo the batch; see below |

CellRune keeps no undo stack; build one from `inverse`. Its `changes` undo the batch when applied as
one `apply_changes_v2` batch, and no changes means there was nothing to undo. Its `unrestored` lists
what they cannot bring back, each a `kind` with the `sheet` or `table_id` it belongs to, such as
`preserved_content` for drawings on deleted rows.

In MCP, edits return the receipt with `changed_cell_count`, `calculation_changed_cell_count` and an
`inverse` of `change_count` and `unrestored_count` instead of the lists, and an `edit_id`.
`workbook_edit_details(edit_id, section, offset, limit)` returns the lists in pages: `changed_cells`,
`calculation_changed_cells`, `inverse_changes` and `unrestored`. A session keeps those of its last
edit and of its last preview; an older `edit_id` fails with `mcp.edit.not_retained`. To be able to
undo several edits, read each one's `inverse_changes` before the next edit.

A receipt has an `inverse` when the batch contains at least one of these, and then it covers the
whole batch:

- `insert_*`, `delete_rows`, `delete_columns`, `move_*` and `copy_*` changes, and an imported sheet
- `delete_sheet`, `set_sheet_auto_filter`, `rename_defined_name`
- `create_table`, `set_table_range`, `convert_table_to_range`
- `clear_range`, `merge_cells`, `unmerge_cells`, the hidden, outline and tab color changes
- hyperlink, comment and data validation changes

A batch of other changes alone, such as `set_value` or `set_cell_format`, has none, so read the old
values first if you need to undo it. It is also absent when changes cannot undo the batch, as when
a later change filled the rows an earlier one freed.

## Calculating

| Method | Calculates | Returns |
| --- | --- | --- |
| `calculate()` | What changed, or everything the first time. Not in MCP | Counts: `formula_count`, `value_count`, `unavailable_count` and `materialized_cell_count` |
| `recalculate(mode=)` | The same with `auto`. `full` recalculates everything; `incremental` fails if a partial calculation is not safe | A [delta](#deltas) of the results that changed |
| `calculate_targets(targets)` | Only the requested cells and what they need | Their results; see [Selected cells](#selected-cells) |
| `evaluate_formula(sheet, address, formula)` | A formula as if entered in that cell, with the options of the last calculation | `result`, and `spill` for an array. Changes nothing |

One formula that cannot be calculated does not stop the others; its result is
[`unavailable`](#values).

| Option | Value |
| --- | --- |
| `today_serial`, `now_serial` | Excel serial numbers for `TODAY()` and `NOW()` |
| `random_seed` | 0 to 4294967295, for `RAND`, `RANDBETWEEN` and `RANDARRAY`; the same seed gives the same numbers |
| `locale_profile` | `locale` and optional `display_language`, each `en-US` or `ko-KR` |
| `arithmetic_semantics` | `excel_near_zero` (default) rounds as Excel does; `ieee_754` uses binary values unchanged |
| `financial_solver_semantics` | `excel_iteration_budget` (default) stops where Excel does; `extended_search` searches longer |

### Cancelling and timeouts

`calculate`, `recalculate`, `calculate_targets`, `evaluate_formula` and `preview_changes` can be
stopped. Nothing they had calculated is kept.

| | Python | Node.js | MCP |
| --- | --- | --- | --- |
| Timeout | `timeout=`, seconds | `timeoutMs` | `timeout_ms` |
| Cancel one call | | `signal`, an `AbortSignal` | Cancel the request |
| Cancel the active calculation | `cancel_calculation()` from another thread | `cancelCalculation()` | |

The call fails with `session.cancelled`, or `calculation.target.cancelled` for `calculate_targets`
and `evaluate_formula`. A cancelled MCP request fails with `mcp.operation.cancelled`. Starting
another calculation, preview or targeted calculation also cancels the active one.
`calculation_active()` tells whether one is running.

### Deltas

A delta has a `cursor`, its `base_revision` and `result_revision`, `mode` and `reason`, counts of
the work done, `changed_cells` with their results, and `removed_materialized_cells`.

`changes_since(cursor, limit=)` returns the deltas after a cursor, at most 100 at a time, and
`next_cursor` when there are more. A session keeps the last 256. A cursor of 0 starts at the
oldest one kept; any other cursor from before it fails with `session.delta_cursor_expired`, and you
reread what you need. Deltas name a deleted sheet's cells by
the name it had.

MCP's `workbook_recalculate` returns a delta with the numbers of cells, `changed_cell_count` and
`removed_materialized_cell_count`, instead of the cells. `workbook_changes_since(cursor, offset,
limit)` returns those of the first delta after the cursor in pages, that delta without its cells as
`delta`, and `next_cursor` with `next_offset` for the next page, which goes on into the later
deltas.

### Selected cells

A target is a `sheet` and `start`, with an optional `end`. The result is separate from the session's
calculation: it does not make the workbook ready to save, produce a delta or discard a preview.

| `limits` | Default |
| --- | --- |
| `max_targets` | 1,024 |
| `max_result_cells` | 10,000 |
| `max_evaluated_cells` | 100,000 |

MCP clients can lower these but not raise them.

`uncalculable_precedents="saved_result"` lets a requested cell use the result saved in the file for
a precedent CellRune cannot calculate; `saved_precedents` then names each one used. It applies only
while that result is current: the file does not ask to be recalculated on opening, and no edit
reaches the precedent.

A cell that an array spills into is found when the array's range is declared or already calculated.
Otherwise include the array's own cell in the targets.

## Previews

A preview applies a v2 batch to a copy, calculates it and reports the effect. The workbook changes
only if you commit.

1. `preview_changes(expected_revision, changes, mode=)`, with the options of `recalculate`, returns
   a `preview_id` and a `report` with the edit receipt and counts of affected formulas, changed
   results and calculation issues.
2. `preview_changes_page(preview_id, section=, cursor=, limit=)` returns the details, 100 per page by
   default and at most 1,000. Pass the returned cursor back unchanged, for the same preview and
   section.
3. `commit_preview(preview_id)` applies the edit and its calculation together and returns the edit
   receipt and the delta. `discard_preview(preview_id)` drops the preview.

In MCP, the report and the commit hold the receipt and the delta without their lists, as edits and
`workbook_recalculate` return them. A committed preview keeps its `edit_id`.

| Section | Details |
| --- | --- |
| `affected` | Formulas the edit affects |
| `evaluated` | Formulas the preview calculated |
| `preview_results` | Results that differ from the workbook before the edit |
| `preview_issues` | Calculation issues introduced, resolved or changed |
| `install_results` | Results that differ from the session's last calculation, which are the delta a commit returns |

A session retains one preview. A new one replaces it only when it succeeds. Commit or discard a
preview before you edit or calculate again: an edit that raises the revision, or an installed
calculation, discards it, and after any other edit, such as a format or a data validation rule, the
commit fails with `session.stale_result`. That failure also ends the preview, while a commit that is
cancelled or runs out of a resource can be tried again.

## Saving

| | Complete save | Edits-only save |
| --- | --- | --- |
| To a file | `save(path)`; `workbook_save_as` in MCP | `save_edits(path)`; `workbook_save_edits_as` in MCP |
| To bytes, not in MCP | `to_bytes()` | `edits_to_bytes()` |
| Writes | Your edits and all calculated results | Your edits only |
| Needs | A current calculation | A workbook opened from an `.xlsx` or `.xlsm` file or bytes |
| Formulas | Every formula must have a result | Formulas the edits can affect lose their saved result, and the file asks the spreadsheet app to recalculate |

| Option | Applies to | Effect |
| --- | --- | --- |
| `replace_existing` | Saves to a file | Lets the save replace a file |
| `invalidate_unavailable` | Complete save | Writes formulas without a result with no saved value, instead of failing |
| `saved_result_mark` | Edits-only save | Marks the file so that `uncalculable_precedents="saved_result"` can use its unaffected results after it is opened again |
| `write_limits` | All | See [Limits](#limits) |

A complete save with unavailable formulas fails with `xlsx.write.incomplete_calculation` and lists
the first 64 in `details.cells`.

Saves to a file return a report; saves to bytes return only the bytes.

| Report | Fields |
| --- | --- |
| Complete | `complete`, `policy`, `materialized_count`, `invalidated_cells`, `changed_parts`, `removed_parts`, `diagnostic_count`, `diagnostics` (the first 100), `diagnostics_truncated`, `output_sha256` |
| Edits-only | `affected_formulas`, `requests_host_recalculation`, `changed_parts`, `removed_parts`, `input_sha256`, `output_sha256` |

In Node.js a save reads the workbook when its worker runs, not when you call it. Edits that return a
Promise also run on a worker, and calls made at the same time can run in any order. Wait for each
Promise before the next edit or save.

## Errors

Python and Node.js raise `CellRuneError`; MCP returns a structured tool error. Branch on `code`,
never on the message. [ERROR_CODES.md](ERROR_CODES.md) lists every code.

| Field | Value |
| --- | --- |
| `code` | Stable identifier |
| `kind` | `input`, `validation`, `read`, `write` or `state`. MCP: `input`, `path`, `session`, `policy`, `interop` or `internal` |
| `details.source_code`, `details.source_id`, `details.detail` | The underlying code, what it concerns, and specifics |
| `details.cells` | Formulas the failure concerns |
| `details.limit` | For an exceeded limit, the figures known: `name`, `observed`, `requested_cell_count`, `evaluated_count` |
