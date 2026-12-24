# Function behavior

How formulas are evaluated, and how individual functions behave where Excel's own documentation is
not enough: accepted arguments, unusual errors, limits, and what CellRune reports as unavailable.
Functions that follow Microsoft's documentation without surprises are not listed.
`supported_function_catalog()` returns every supported name with its argument counts.

Numeric agreement with Excel, rounding, solver budgets, and locale conventions are in
[NUMERICS.md](NUMERICS.md).

In this document, **unavailable** means that the cell has no value and reports
`calculation.unsupported_expression`. CellRune does this where Excel's result has not been
documented or measured, instead of guessing.

A formula written through CellRune uses the plain name of a function; the file stores Excel's
`_xlfn.` name where Excel does, as for `AGGREGATE`, `ENCODEURL`, `FILTERXML`, and `RANDARRAY`.

Contents: [how formulas are evaluated](#how-formulas-are-evaluated),
[text read as a number](#text-read-as-a-number), [statistics](#statistics),
[distributions](#distributions), [aggregation](#aggregation), [financial](#financial),
[text](#text), [number formats in TEXT](#number-formats-in-text), [lookup](#lookup),
[date](#date), [engineering](#engineering), [math](#math), [information](#information),
[random](#random), [web](#web).

## How formulas are evaluated

These rules hold for full, incremental and targeted calculation alike.

### Arrays

A dynamic-array formula, a legacy array formula, and an argument that takes an array, such as
those of `SUM` and `SUMPRODUCT`, evaluate in an array context. There:

- A function that takes a value is called once per element of an array, broadcasting a row
  against a column as the operators do: `ROUND(A1:A3,{0,1})` is 3 by 2. A blank element reaches
  the function as a blank cell, not as an omitted argument. `IFERROR`, `IFNA`, `CHOOSE`, `IFS`,
  and `SWITCH` select element by element.
- `ROW` and `COLUMN` of a range return each of its row or column numbers.
- `INDEX` whose indexes hold arrays selects one value per element, the first cell where an
  element selects a whole row or column. Where a reference is needed, such a call is
  unavailable.
- `MATCH` and `XLOOKUP` look up each element of an array of lookup values. An `XLOOKUP` element
  whose result is a whole row or column is unavailable.

Any other formula intersects a range implicitly and takes the first element of an array
constant.

A function returning an array or a reference of its own, such as `SEQUENCE` or `OFFSET`, is
unavailable when an argument it takes as one value holds an
array value; a range there is intersected implicitly. The functions of Excel's Analysis
ToolPak, such as `EOMONTH`, `WORKDAY`, and `QUOTIENT`, return `#VALUE!` for a range of several
cells in a value argument and take a computed array element by element
(`EOMONTH(A1:A3+0,0)`). They also [refuse logical values](#text-and-logical-values).

`INDEX`, `MATCH`, `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `ROWS`, and `COLUMNS` read array constants
and computed arrays as well as references. A `MATCH` lookup array of several rows and columns
is `#N/A`. `INDEX` with an index of 0 selects every row or column. With one index over several
rows and columns, it is `#REF!` for a reference and selects a whole row of an array. `TYPE` is
64 for an array value of any size and, in an array context, for a range of several cells.
`TEXTJOIN` uses the values of its delimiter argument in turn. `TEXTBEFORE` and `TEXTAFTER`
match any of several delimiters, but delimiters given as a whole-row or whole-column reference
are unavailable.

An operator over whole columns, such as `A:A*B:B`, covers the rows down to the last populated
one of the columns its operands name; the cells it reads and produces count together toward
the array-cell limit.

### References

- `IF` and `CHOOSE` return the reference they select when their condition or index is one value,
  so `SUM(IF(TRUE,A1))` passes over text in `A1`.
- `ROW`, `COLUMN`, `ROWS`, and `COLUMNS` of a reference read only where it is, so a reference
  holding the formula's own cell is not circular. An array computed from cells reads them.
- `INDIRECT` with `FALSE` reads R1C1 text, whose relative rows and columns count from the
  formula cell and wrap around the sheet's edge. Other text reads only as a name or a table
  reference, else it is `#REF!`.
- A 3-D reference covers the sheets between its ends in tab order, hidden ones included,
  whichever end is written first. An end that names a chartsheet makes it `#REF!`. These functions
  read a list of values from one: `SUM`, `AVERAGE`, `COUNT`, `MAX`, `MIN`, `STDEV.S`, `STDEV.P`,
  `VAR.S`, `VAR.P`, and their variants ending in `A`; `PRODUCT`, `SUMSQ`, `MEDIAN`, `LARGE`,
  `SMALL`, `RANK.EQ`, `RANK.AVG`, `TRIMMEAN`, `GEOMEAN`, `HARMEAN`, `AVEDEV`, `DEVSQ`, `SKEW`,
  `SKEW.P`, `KURT`, and the `PERCENTILE`, `QUARTILE`, and `PERCENTRANK` functions; `AND`, `OR`,
  `XOR`, `CONCAT`, `TEXTJOIN`, and `NPV`. `SHEETS` counts its sheets. It is `#VALUE!` in `INDEX` and
  `VLOOKUP`, and in a call whose other argument is an array (`LARGE(Sheet1:Sheet3!A1,{1,2})`);
  `#REF!` in `OFFSET`, for an operator, as an argument that takes one value, or alone; and
  unavailable with `calculation.unsupported_sheet_range` in other functions.
- A structured reference to an empty data or totals band is an empty reference, and one to the
  formula's own row outside the table's data rows is `#VALUE!`.
- `A1#` reads the current spill of the formula in `A1`.
- `[0]!Name` reads this workbook's name, never a sheet's.
- A reference into another workbook, `[1]Data!A1`, `'[1]Jan:Mar'!A1`, or `[1]!Name`, reads the cells
  the file stores for that link, as Excel does while the other workbook is closed; the other
  workbook is never opened. A cell that is not stored is blank where the file's own formulas refer
  to it and the last refresh succeeded, since Excel leaves blank cells out. Any other cell or name
  that is not stored, or a table there, makes the formula unavailable. As in Excel, such a
  reference is `#VALUE!` in `OFFSET`, `COUNTBLANK`, the database functions, and `COUNTIF`, `SUMIF`,
  and the other functions with criteria; `#REF!` in `INDIRECT` text and at both ends of a range
  operator; and `#N/A` in `CELL`, `FORMULATEXT`, `ISFORMULA`, `SHEET`, and `SHEETS`.

### Text and logical values

[Text read as a number](#text-read-as-a-number) lists the text that a formula needing a number
accepts; other text is `#VALUE!`. A criterion holding text that is not a number compares it as text,
so `">=1/2"` counts no date.

The criterion `"="` matches blank cells, `"<>"` every other cell, empty text included, and `""` both
blank cells and empty text. A criterion that is a blank cell is 0; in the criteria of a database
function it is no condition.

An equality criterion reads text cells the same way (`COUNTIF(A:A,1000)` counts the text
`1,000`), while an ordering compares number cells only, and an exact `MATCH` or `XLOOKUP` for a
number matches number cells only. `AND`, `OR`, and `XOR` skip text in referenced cells and
direct text arguments other than `TRUE` and `FALSE`.

A logical value counts as 1 or 0 where a function takes one number, but is `#VALUE!` to the
ToolPak functions, except as the weekend of `NETWORKDAYS.INTL` and `WORKDAY.INTL` and the
`calc_method` of `ACCRINT`.

### Functions as values

`LAMBDA` values can be called at once, bound by `LET`, or held in workbook and sheet names, and
see the names in scope where they are written. A formula that ends with a function as its value
is `#CALC!`, and a function used as an operand is `#VALUE!`.

A `LAMBDA` parameter in brackets is optional: a call may leave it out from the end, and `ISOMITTED`
tells whether it did, so `LAMBDA(x,[y],IF(ISOMITTED(y),9,y))(1)` is 9.

A name that `LET` declares may be shaped like a cell, except for `R` or `C` and a row or column
number (`R1`, `C5`, `RC1`): `LET(A1,1,A1+1)` is 2. Within its scope `$A$1` and `Sheet1!A1` are still
the cell. In stored text the name is `_xlpm.A1`, and a plain `A1` is the cell.

## Text read as a number

Where a function needs a number, text reads as Excel reads a typed entry. Spaces around it are
ignored, except that text beginning with a space is a date or a time only to `VALUE`, `DATEVALUE`,
and `TIMEVALUE`. It may be:

- a decimal with thousands separators and an exponent (`1,234.5`, `.5`, `1e5`), or a whole number
  and a fraction (`1 1/2`);
- such a number with a sign, a currency symbol of the [locale](NUMERICS.md#locale-conventions), or a
  percent sign before or after it, or in parentheses, which make it negative (`(5%)`), but not with
  both a currency symbol and a percent sign or both a sign and parentheses;
- a date: `2024-01-15` or `2024/1/5`, and under English (United States) `1/15/2024` or `1/15/24`. A
  two-digit year below 30 is in the 2000s, otherwise in the 1900s. The month may also be its English
  name, or three or more first letters of it: `22-May-2011`, `22 May 11`, `May 22, 2011`, or
  `May 2011`, the first of the month;
- a time: `14:30:15.5`, `2:30 PM`, `2 PM`, or `25:00`; or a date followed by a time.

Digits past the fifteenth read as zeros. Other text is not a number, including forms Excel reads
from the current date (`1/2`, `22 May`), a time before a date, minutes or seconds past 59, and
whitespace other than spaces.

## Statistics

### SKEW, SKEW.P, KURT

They collect numbers as `STDEV.S` does: numbers, logical values, and text numbers typed as
arguments count; text, logical values, and blanks inside references and arrays are skipped; errors
propagate. `SKEW` and `KURT` standardize by the sample standard deviation and apply Microsoft's
bias corrections. `SKEW.P` divides the summed cubes of the population z-scores by the count. Fewer
than three numbers (four for `KURT`) or a zero standard deviation is `#DIV/0!`.

### FREQUENCY

`FREQUENCY(data_array, bins_array)` spills one column: a row for each numeric bin, in the order
the bins are given, then the count above the highest bin.

- Text and blanks are ignored in both arguments and add no row. Without any numeric bin the result
  is the count of numbers.
- A logical value in a data array constant is ignored. An error in the data is the whole result.
- Of equal bins, the first one given has the count and the others 0.
- Unavailable: logical values in other data or in the bins, errors in the bins, and errors of more
  than one kind in the data.

### MODE.MULT

Spills one column of every number that occurs most often, at least twice, in the order each first
occurs, so its first row is the `MODE.SNGL` result. `#N/A` when no number repeats.

### RANK.AVG, RANK.EQ, RANK

`RANK.AVG` averages the positions of equal values; `RANK.EQ` and `RANK` return the first such
position.

### QUARTILE.INC, QUARTILE

The quart is truncated before its range is checked: `1.9` selects quartile 1, `4.9` quartile 4,
and `-0.9` quartile 0.

### FORECAST.LINEAR, FORECAST

Known-y and known-x values of different counts are `#N/A`. No usable pair, or known-x values that
are all equal, is `#DIV/0!`.

### LINEST, LOGEST, TREND, GROWTH

- A model with an intercept is fitted to the distances from the means, so predictors such as dates
  keep their digits.
- A predictor that depends on the others is left out with the coefficient and standard error 0, as
  in Excel. It depends on them when the sum of squares they leave unexplained is at most 2^-41 of its
  own. The largest predictors stay; a constant one is left out when the model has an intercept.
- Excel counts a constant predictor in the degrees of freedom of the statistics, although its
  coefficient is 0; CellRune does not. A `GROWTH` whose constant factor is too small for a number,
  such as one that doubles daily over dates, is `#NUM!` in Excel and a number in CellRune.

## Distributions

How the kernels reach their accuracy is in
[NUMERICS.md](NUMERICS.md#probability-distributions), with the values of densities at the ends of
their domain.

### CHISQ.INV, CHISQ.INV.RT, CHIINV

Probabilities from 0 through 1 and degrees of freedom that truncate to 1 through 10^10 are
accepted; others are `#NUM!`. A left tail of 0 or a right tail of 1 is 0. The infinite quantile
(left tail 1, right tail 0) is `#NUM!`. A search that does not converge is `#N/A`.

### CHISQ.TEST, CHITEST

`CHISQ.TEST(actual_range, expected_range)` is the right-tail probability of Σ (A − E)² / E.

- The ranges need the same number of values, not the same shape. The degrees of freedom come from
  the shape of `actual_range`, text cells included: (r − 1)(c − 1), or one less than the count for
  a single row or column.
- Different counts or a single value are `#N/A`; an expected 0 is `#DIV/0!`; a negative expected
  value is `#NUM!`. A pair with text drops out of the sum.
- Unavailable: blanks, logical values, and errors in the ranges, text beside an expected value that
  is not positive, and expected values that would give both errors.

### GAMMA.INV, BETA.INV

A search that does not converge is `#N/A` in `GAMMA.INV`, the error Microsoft documents, and `#NUM!`
in `BETA.INV`. A quantile below the smallest double is 0 in `GAMMA.INV` and `#NUM!` in `BETA.INV`.

### BINOM.INV, CRITBINOM, BINOM.DIST.RANGE

Results that need a count above 2^53 are `#NUM!`.

### NORM.INV, NORM.S.INV, NORMINV, NORMSINV

The probability must be above 0 and below 1, and the standard deviation positive; otherwise
`#NUM!`.

### LOGNORM.DIST, LOGNORM.INV, LOGNORMDIST, LOGINV

`x` and the standard deviation must be positive. `LOGNORMDIST(x, mean, standard_dev)` has no
cumulative argument and always returns the CDF. `HYPGEOMDIST` likewise has none and returns the
mass.

## Aggregation

### SUBTOTAL

Every function number skips the rows a filter hides; 101 to 111 also skip rows hidden by hand.
Cells whose formula calls `SUBTOTAL` or `AGGREGATE` are skipped.

A filter hides a row when the row is hidden and inside the range of the sheet's or a table's
auto-filter that declares a condition; Excel 16.111 counts every hidden row there as filtered. An
auto-filter without a condition filters nothing. Removing a filter keeps its rows hidden, so they
then count as hidden by hand.

### AGGREGATE

`AGGREGATE(function_num, options, ref1, ...)` or `AGGREGATE(function_num, options, array, k)`:

| Number | Function | Number | Function | Number | Function |
| --- | --- | --- | --- | --- | --- |
| 1 | `AVERAGE` | 8 | `STDEV.P` | 15 | `SMALL` |
| 2 | `COUNT` | 9 | `SUM` | 16 | `PERCENTILE.INC` |
| 3 | `COUNTA` | 10 | `VAR.S` | 17 | `QUARTILE.INC` |
| 4 | `MAX` | 11 | `VAR.P` | 18 | `PERCENTILE.EXC` |
| 5 | `MIN` | 12 | `MEDIAN` | 19 | `QUARTILE.EXC` |
| 6 | `PRODUCT` | 13 | `MODE.SNGL` | | |
| 7 | `STDEV.S` | 14 | `LARGE` | | |

| Option | Skips nested `SUBTOTAL` and `AGGREGATE` | Skips hidden rows | Skips errors |
| --- | --- | --- | --- |
| 0 or omitted | yes | | |
| 1 | yes | yes | |
| 2 | yes | | yes |
| 3 | yes | yes | yes |
| 4 | | | |
| 5 | | yes | |
| 6 | | | yes |
| 7 | | yes | yes |

- Unlike `SUBTOTAL` 1 to 11, options 0, 2, 4, and 6 keep the rows a filter hides: `AGGREGATE`
  treats them like rows hidden by hand (Excel 16.114).
- Functions 1 to 13 take only references; a constant array is `#VALUE!`. Functions 14 to 19 take
  one reference or calculated array and require `k`. A calculated array keeps its hidden rows and
  nested totals.
- 3-D references, and a function or option outside the tables, are `#VALUE!`.

## Financial

The search budgets of `IRR`, `XIRR`, `RATE`, `YIELD`, and `ODDFYIELD` are in
[NUMERICS.md](NUMERICS.md#iterative-financial-solvers).

### CUMIPMT, CUMPRINC

`CUMIPMT` and `CUMPRINC(rate, nper, pv, start_period, end_period, type)` return the total as a
negative amount.

- `#NUM!`: a rate, `nper`, or `pv` that is not positive, a start or end below 1, a start after the
  end, an end after `nper`, or a type other than 0 or 1.
- With payments at the beginning of the period (type 1) the first payment is all principal. Every
  later period's interest and principal are those of type 0 divided by 1 + rate, as in Excel.
- A fractional start counts as the next period where rounding up, half up, and half to even agree
  (1.5, 1.7, 3.5). Other fractional starts (1.3, 2.5) and fractional ends are unavailable.

### VDB

`VDB(cost, salvage, life, start_period, end_period, [factor], [no_switch])` totals the
declining-balance depreciation (factor 2 when absent) after `start_period` through `end_period`,
never below salvage. Unless `no_switch` is TRUE, it spreads the remaining amount evenly over the
remaining life from the first period in which that exceeds the declining balance.

- Salvage above cost depreciates nothing.
- `#NUM!`: a negative cost, salvage, or start, a life or factor that is not positive, an end before
  the start, or an end after the life.
- With a fractional start or end, the book value at the start is the cost less the whole periods
  before it and the started share of the next. Depreciation then runs in whole periods counted from
  the start, the last one prorated, as Excel computes it: `VDB(2400,300,10,0.875,1.5)` is 247.5. A
  fractional calculation that would stop at salvage or switch to the straight line, or that has
  `no_switch` TRUE, is unavailable.

### AMORLINC, AMORDEGRC

`AMORLINC` and `AMORDEGRC(cost, date_purchased, first_period, salvage, period, rate, [basis])`
prorate period 0 by the `YEARFRAC` fraction from the purchase to the end of the first period. The
basis (0 when absent, 1, 3, or 4) is truncated, and so is a period from 1 on.

- `AMORLINC` depreciates cost × rate per period, the remainder down to salvage in the following
  period, then 0. A period between 0 and 1 counts as period 1.
- `AMORDEGRC` multiplies the rate by 1.5 for a life (1/rate) from 3 through 4 years, by 2 from 5
  through 6, and by 2.5 above 6. It depreciates the book value at that rate and rounds each amount
  to a whole number. The period whose depreciation would pass salvage, when it is the one before
  the last of the life, depreciates half the book value, and later periods nothing: periods 5
  through 7 of Microsoft's example are 158, 0, and 0, as in Excel.
- `#NUM!`: salvage above cost, a rate of 0, a negative period, basis 2 or 5 and above, a purchase
  after the end of the first period, and an `AMORDEGRC` life below 3 or strictly between 4 and 5.
- A salvage equal to the cost depreciates 0 from period 1 on.

Unavailable:

- a cost that is not positive, a negative salvage, rate, or basis, and period 0 of a salvage equal
  to the cost;
- a purchase on the end of the first period, except `AMORLINC` periods that are the same for a
  first share of 0 or 1;
- an `AMORLINC` first period above the depreciable amount;
- an `AMORDEGRC` period between 0 and 1, where Excel's result is not a defined number, a schedule
  that reaches salvage in another period than the one before the last, and a rounding tie whose
  direction changes the result.

### DDB, SLN

`DDB(cost, salvage, life, period, [factor])` uses a factor of 2 when absent and stops at salvage. A
period below 1 is the first period. A life below 1 depreciates cost minus salvage. A fractional
period above 1 uses the continuous declining-balance formula, which does not reproduce every Excel
convention for fractional periods.

`SLN` with a life of 0 is `#DIV/0!`.

### XNPV

`XNPV(rate, values, dates)` discounts by the actual days elapsed divided by 365. It checks dates and
values as `XIRR` does but accepts cash flows of only one sign. A rate of -1 is `#NUM!`; a rate below
-1 is accepted only while the powers and the sum stay finite.

### Bonds and Treasury bills

These cover `ACCRINT`, `ACCRINTM`, `COUPDAYBS`, `COUPDAYS`, `COUPDAYSNC`, `COUPNCD`, `COUPNUM`,
`COUPPCD`, `DISC`, `DURATION`, `INTRATE`, `MDURATION`, `ODDFPRICE`, `ODDFYIELD`, `ODDLPRICE`,
`ODDLYIELD`, `PRICE`, `PRICEDISC`, `PRICEMAT`, `RECEIVED`, `TBILLEQ`, `TBILLPRICE`, `TBILLYIELD`,
`YIELD`, `YIELDDISC`, and `YIELDMAT`.

- The basis is US 30/360 (0), Actual/Actual (1), Actual/360 (2), Actual/365 (3), or European
  30/360 (4). Coupon dates count back from maturity by 12 / frequency months and keep month-end
  dates at month ends.
- `ACCRINT` with a `calc_method` of `FALSE` leaves out the whole coupon periods between the first
  coupon after the issue date and the one before the first interest date, and is negative when the
  settlement comes before the latter. Where the first interest date is the 28th to the 30th and
  coupon dates counted from it reach the end of February, the result may differ from Excel's by the
  interest of about a day.
- `ACCRINTM` with three arguments has no `par` and returns 0; an explicitly empty fourth argument
  (`ACCRINTM(issue,settlement,rate,)`) uses a `par` of 1000.
- `TBILLEQ`, `TBILLPRICE`, and `TBILLYIELD` need the settlement before the maturity: equal dates
  are `#NUM!` in Excel 16.111, although Microsoft's tables name only a later settlement. A discount
  that gives a price that is not positive is `#NUM!`. `TBILLEQ` uses the simple quotation through
  182 days and the bond-equivalent compound form from 183 days.

## Text

### LEN, MID, FIND, SEARCH, REPLACE, LEFT, RIGHT

They count UTF-16 code units, as Excel does: `LEN("😀")` is 2 and `FIND("글","한😀글")` is 4.
A position of `MID` or `REPLACE` inside a surrogate pair splits it, and the half that is left
becomes U+FFFD, one code unit, because a text value cannot hold half a pair:
`REPLACE("😀abc",1,1,"x")` is `x`, U+FFFD, `abc`. Excel keeps the half. `LEFT` and `RIGHT` keep a
pair whole (`LEFT("😀abc",2)` is `😀a`).

A `REPLACE` past the end of the text adds the new text there: `REPLACE("abc",5,1,"x")` is `abcx`. A
start or count above 32,767 is `#VALUE!`.

### UPPER, LOWER, PROPER

They change one character into one character, as Excel does: `UPPER("straße")` is `STRAßE`. They
leave the letters that Windows Excel leaves, such as `µ`, Georgian, polytonic Greek, and the letters
above U+FFFF. `UPPER` takes the accent of a Greek vowel away (`UPPER("ώ")` is `Ω`), which `PROPER`
keeps, and a final `Σ` becomes `ς`.

### UNICHAR

A surrogate (U+D800 through U+DFFF) or a noncharacter, such as U+FFFE, is `#N/A`. A number outside 1
through 1,114,111 is `#VALUE!`.

### TEXTBEFORE, TEXTAFTER

A negative `instance_num` counts matches that do not overlap from the end of the text:
`TEXTBEFORE("aaa","aa",-1)` is `a`.

### Byte-counting and width functions

`LENB`, `LEFTB`, `RIGHTB`, `MIDB`, `FINDB`, `SEARCHB`, `REPLACEB`, `ASC`, and `DBCS` follow the
[locale](NUMERICS.md#locale-conventions). `JIS`, the Japanese name of `DBCS`, is not supported.

| | English (United States) | Korean (code page 949) |
| --- | --- | --- |
| One character counts | its UTF-16 code units (`LENB("😀")` is 2, `FINDB("b","😀b")` is 3) | 1 for ASCII; 2 for Hangul syllables, Hangul compatibility jamo, full-width ASCII forms (U+FF01 to U+FF5E), and the ideographic space |
| `ASC` | unchanged | full-width ASCII forms become ASCII and the ideographic space a space; ASCII and Hangul syllables stay |
| `DBCS` | unchanged | printable ASCII becomes full-width and the space the ideographic space; double-byte characters stay |

Positions and counts are one-based bytes, and arguments convert and fail with `#VALUE!` as in
`LEN`, `LEFT`, `RIGHT`, `MID`, `FIND`, `SEARCH`, and `REPLACE`. `FINDB` and `SEARCHB` return byte
positions, and `SEARCHB` accepts the wildcards of `SEARCH`. Unavailable: other characters under the
Korean locale, and a byte position or count that would split a surrogate pair or a double-byte
character.

### CODE

Returns the first character's Windows-1252 code, with the mapping of `CHAR`. Empty text and a
character outside Windows-1252 are `#VALUE!`.

### NUMBERVALUE

`NUMBERVALUE(text, [decimal_separator], [group_separator])` uses `.` and `,` when a separator is
absent; the locale does not change them.

- Of an explicit separator only the first character counts. The separators must be nonempty and
  different.
- Spaces, tabs, and line breaks are ignored unless they are a separator. Empty text is 0.
- Each trailing percent sign divides by 100. Parentheses make the number negative.
- Text that is not a number is `#VALUE!`.

### FIXED, DOLLAR

`FIXED(number, [decimals], [no_commas])` and `DOLLAR(number, [decimals])` truncate `decimals`
(default 2; outside -308 through 127 is `#VALUE!`) and round as `ROUND` does, to the left of the
decimal point for negative `decimals`: `FIXED(-1234.567,-1,TRUE)` is `-1230`. A negative number that
rounds to zero has no sign.

`FIXED` groups thousands with `,` unless `no_commas` is TRUE. `DOLLAR` always groups them, writes
the symbol of the [locale](NUMERICS.md#locale-conventions), and puts a negative number in
parentheses.

A result longer than 255 characters is `#VALUE!` (`FIXED(1E+190,2)`). A positive `DOLLAR` result
keeps room for the parenthesis, so it is already `#VALUE!` at 255 characters (`DOLLAR(1E+190,0)`).

### BAHTTEXT

Reads the baht in Thai numerals followed by บาท, then ถ้วน for a whole amount or the satang and
สตางค์.

- Ten is สิบ, twenty ยี่สิบ, and each million ล้าน. A final one is เอ็ด after any higher digit, as
  in 101 and 1000001, and หนึ่ง elsewhere.
- Zero is ศูนย์บาทถ้วน. An amount below one baht has only its satang (0.5 is ห้าสิบสตางค์). A
  negative amount starts with ลบ.
- The amount, read to 15 significant digits, is rounded to the nearest satang (1.235 is 24
  satang).
- Text that is not a number is `#VALUE!`.
- Unavailable: a half satang whose direction depends on the rounding rule (1.225, 2.675), a
  negative amount that rounds to zero, and amounts of 2^53 satang or more.

## Number formats in TEXT

`TEXT(value, format_text)` reads Excel number-format codes. How it rounds is in
[NUMERICS.md](NUMERICS.md#fifteen-digit-comparison-and-rounding). An error in the value comes before
one in the format.

### What is formatted

Text that [reads as a number](#text-read-as-a-number) formats as that number. Other text and logical
values format as text (`TEXT("abc","0")` is `abc`, `TEXT(TRUE,"0")` is `TRUE`).

Text that Excel may read as a number in a form CellRune does not read is unavailable instead of
shown as written. This is text that holds a digit and otherwise only spaces, `,.:/-+%()`, currency
symbols, an exponent, `AM` or `PM`, and English month names: `"1/2"`, `"Jan 2"`, `"12:99"`,
`"€5"`, and also `"010-1234-5678"`, which Excel keeps.

### Sections

Up to four `;`-separated sections format positive numbers, negative numbers (shown without their
sign), zero, and text. One section formats every number and shows a minus sign, also before only
literal text (`TEXT(-5,"""x""")` is `-x`). An empty section shows nothing else.

- Conditions such as `[<=100]` on the first two sections select a section for a number that is not
  negative. A second section without a condition takes the rest when it is the last. Unavailable:
  conditional sections for a negative number, and a third section after a second one without a
  condition.
- Colors such as `[Red]` and `[Color1]` through `[Color56]` are accepted and not shown.
- Text and logical values take the fourth section, or with fewer sections a last section that holds
  `@`, which places the text at each `@` (`TEXT("abc","0;""x""@")` is `xabc`). A code without one
  shows the text unchanged, whatever conditions its number sections hold.
- For numbers, a last section with `@` does not count (`TEXT(-5,"0;@")` is `-5`). A code of that
  section alone shows a number as `General` does, without its literal characters
  (`TEXT(1234.5,"@")` is `1234.5`).
- `@` in an earlier section, and a text section with a condition, digits, `.`, `%`, `/`, or a date
  code are `#VALUE!` for any value (`TEXT(5,"@;0")`, `TEXT(5,"@0")`). `General` anywhere is
  `#VALUE!` for text (`TEXT(TRUE,"General")`).

A result longer than 255 UTF-16 code units, for text as well as numbers, is `#VALUE!`
(`TEXT(1E+255,"0")`). So are more than 127 decimal placeholders in any section, scientific ones
included (`TEXT(1,"0;0."&REPT("0",128))`).

### Literal characters and letters

Quoted text, `\x`, the symbol of `[$symbol-lcid]`, and characters other than codes and letters are
shown as written. `_x` shows one space, and `TEXT` drops a `*x` fill.

Codes are read as an English Excel reads them in every [locale](NUMERICS.md#locale-conventions). An
Excel with Korean regional settings writes `General` as `G/표준` and color names in Korean, and shows
the backslash of `\x`.

Unquoted letters depend on where they stand, as Excel 16.114 for Mac and Excel for the web show
them:

| Letters | Alone or beside dates | Beside digit placeholders |
| --- | --- | --- |
| One of `a c f i j k l o p q r t u v w x z`, either case | shown | shown |
| One `n`, `N`, `B`, or `E` | `#VALUE!` | `#VALUE!` |
| A run of `n` | `#VALUE!` | `#VALUE!` (`TEXT(1,"0 nn")`) |
| A run of another letter that is no code | shown | shown |
| Letters of non-Latin scripts | shown (`TEXT(45306,"m월 d일")` is `1월 15일`), unavailable before `/` | shown (`TEXT(5,"#,##0원")` is `5원`) |
| Accented Latin letters | unavailable | unavailable |
| Date and time codes | the date or time | `#VALUE!` in whichever section they stand (`TEXT(5,"0;0 d")`, `TEXT(0.5,"ss.##")`) |
| Era and Buddhist-year codes `g`, `b` | unavailable | `#VALUE!` (`TEXT(5,"0 g")`) |

The zero section `zero` therefore shows `z1900ro`, because `e` is the year; Mac Excel 2021 shows
`z3333o`.

### Digits

A placeholder without a digit shows a zero for `0`, nothing for `#`, and a space for `?`
(`TEXT(5,"0##")` is `05`). `%` multiplies by 100. Literals may stand between placeholders:
`000-00-0000` fills digits from the right.

Other rules of digit sections:

- The decimal point is always shown (`TEXT(1,"0.#")` is `1.`), a zero integer part without a `0`
  placeholder shows nothing (`TEXT(0,"#")` is empty), and a negative number shows its minus sign
  only when a nonzero digit shows (`TEXT(-0.001,"0.00")` is `0.00`).
- `E+` and `E-` write scientific notation; `##0.0E+0` keeps the exponent a multiple of three.
  Unavailable: a zero mantissa without a `0` placeholder, and a decimal point without a shown
  decimal digit.
- `A/P` beside digits and commas or literals within a scientific mantissa are unavailable.

A `,` depends on where it stands:

- Between two integer placeholders, it groups thousands, also across literals:
  `TEXT(1234567890,"0,## ##, ##")` is `1,234,56 7,8 90`.
- Right before the decimal point, or after a placeholder or the decimal point with no more of them
  behind it, each one divides by 1,000.
- Elsewhere after a placeholder or the decimal point, it has no effect (`TEXT(12,"0, 0")` is `1 2`).
- At the start or after a literal, a run of them shows one comma (`TEXT(5,"x,,0")` is `x,5`).

`General` fits a number into 11 characters besides its minus sign: it rounds decimals
(`TEXT(PI(),"General")` is `3.141592654`) and writes a longer number in scientific notation
(`1.23457E+11`). A number below 0.0001 shows decimals only when they need no rounding
(`0.00001234`, but `1.23456E-05`).

### Fractions

| | `# ?/?` (up to four denominator digits) | `# ?/8`, `# ??/16` (fixed denominator) |
| --- | --- | --- |
| Value shown | the closest fraction, reduced | the nearest numerator, a half up, not reduced (`TEXT(3/16,"# ?/8")` is ` 2/8`) |
| Rounds to zero, with a whole part | the whole number, then spaces as wide as the fraction (`TEXT(1.999,"# ?/?")` is `2    `); unavailable when the whole number is 0 | the whole number, 0 included, then spaces (`TEXT(0,"# ?/8")` is `0    `) |
| Rounds to zero, without a whole part | unavailable | the zero numerator (`TEXT(0,"?/8")` is `0/8`) |
| Negative, without a whole part | unavailable | shown (`TEXT(-0.125,"?/8")` is `-1/8`) |

A negative number keeps its sign before an empty whole part (`TEXT(-0.25,"# ?/?")` is `- 1/4`).
Unavailable: a fraction that rounds to zero beside `#` or `0` placeholders, a value of 2^53 or
more, and any other `/` beside digits (`#%/#`).

### Dates and times

| Codes | Shown |
| --- | --- |
| `y`, `yy` | two-digit year |
| `yyy` and longer, `e` and longer | four-digit year |
| `m` and longer | month, by its initial for `mmmmm`; `m` and `mm` after an hour or before a second are minutes |
| `d`, `dd` | day |
| `ddd`, `aaa` and longer | weekday, abbreviated by three letters |
| `h`, `hh`, `s`, `ss` | hour, second |
| `.0` to `.000` after a time code | fraction of a second |
| `[h]`, `[m]`, `[s]` | elapsed time |
| `AM/PM`, `A/P` in any case | half of the day as written, with 12-hour hours |

Dates follow the workbook's date system, with serial 60 as 1900-02-29. Times round by the exact
value of the double to the second or to the shown fraction
(`TEXT(TIME(16,36,3)+0.5/86400,"h:mm:ss")` is `16:36:03`).

- `[$-409]` and `[$-en-US]` select English names and markers, and `[$-412]` and `[$-ko-KR]` Korean
  ones (`TEXT(0.6,"[$-412]h AM/PM")` is `2 오후`). Without such a code the names are English, as in an
  Excel with Korean regional settings, apart from `aaa`: `TEXT(45306,"aaaa")` is `월요일` in the
  Korean locale.
- A negative number is `#VALUE!` in the 1900 date system, in a second section too, and shows its
  magnitude after a minus sign in the 1904 one. A date after 9999-12-31 is `#VALUE!`. A section with
  one elapsed code and otherwise only literals shows any number (`TEXT(-1,"[h]")` is `-24`).
- Two elapsed codes, or one beside `AM/PM` or `A/P`, are `#VALUE!`.
- Unavailable: names under another `[$-lcid]`, `aaa` in the English locale without a code, system
  formats such as `[$-F800]`, and `hhh`, `sss`, and longer.

## Lookup

### XLOOKUP

The lookup array must be one row or one column, and the return array must match it along that axis;
otherwise `#VALUE!`. Both may be references or arrays. The result is the matching row of the return
array for a vertical lookup, or its matching column for a horizontal one.

- All match modes (exact, next smaller, next larger, wildcard) and search modes (first to last,
  last to first, binary ascending, binary descending) are supported; wildcard with a binary
  search is `#VALUE!`. A binary search expects sorted values and does not check them.
- `if_not_found` is evaluated only when nothing matches.
- An array of lookup values returns one value for each. An element whose result is a whole row or
  column is unavailable.

### Search rules

`MATCH`, `VLOOKUP`, `HLOOKUP`, and `LOOKUP` find values of the lookup value's type only (number,
text, or logical), and a blank lookup value is 0.

- An exact match finds the first equal value, or the first text a pattern with `*` or `?` matches. A
  blank cell equals neither 0 nor empty text.
- An approximate match in ascending order finds the last value not greater than the lookup value, the
  last of several equal ones. `MATCH` with match type -1 finds the first equal value, else the last
  greater one before a smaller one. An approximate match reads unsorted values in Excel's order, so
  it finds what Excel finds there.

`XMATCH` and `XLOOKUP` order values of every type: numbers, text, logical values, errors, then blank
cells. The next larger value after the largest number may thus be text, an error, or a blank cell.
A blank lookup value finds a blank cell. The wildcard mode looks up a value that is not text exactly.

### LOOKUP

A lookup array at least as tall as it is wide is searched in its first column, any other in its first
row; without a result vector, the result comes from its last column or row. A result vector is one
row or one column, in either direction. A match past the end of a result reference, where Excel
reads the cells beyond it, is unavailable; past the end of an array it is `#N/A`.

## Date

### DATEVALUE, TIMEVALUE

They read the dates and times of [text read as a number](#text-read-as-a-number), including a date
followed by a time, and return the serial's whole day and its fraction. A plain number such as
`"5"` is `#VALUE!`. A date must exist in the workbook's date system; `1900-02-29` is serial 60 in
the 1900 system only.

### WORKDAY, NETWORKDAYS, WORKDAY.INTL, NETWORKDAYS.INTL

The weekend of the `.INTL` functions is a code from 1 through 7 or 11 through 17, or seven `0` and
`1` characters starting with Monday.

The holidays of `WORKDAY`, `NETWORKDAYS`, `WORKDAY.INTL`, and `NETWORKDAYS.INTL` are numbers or text
that [reads as a number](#text-read-as-a-number), dates such as `2026-01-02` included. Other text,
empty text, and logical values are `#VALUE!`; blank cells are ignored, and errors returned.
Fractional serials are truncated and repeated holidays count once.

## Engineering

### Complex numbers

The functions are `COMPLEX`, `IMABS`, `IMAGINARY`, `IMARGUMENT`, `IMCONJUGATE`, `IMREAL`, `IMDIV`,
`IMPOWER`, `IMPRODUCT`, `IMSUB`, `IMSUM`, `IMEXP`, `IMLN`, `IMLOG10`, `IMLOG2`, `IMSQRT`, `IMSIN`,
`IMCOS`, `IMTAN`, `IMCOT`, `IMSEC`, `IMCSC`, `IMSINH`, `IMCOSH`, `IMSECH`, and `IMCSCH`. Complex
results are text with 15 significant digits and the `i` or `j` suffix of the input.

For the trigonometric functions, from `IMSIN` on:

- A logical value is `#VALUE!`; other text that is not a complex number is `#NUM!`.
- `IMSIN`, `IMCOS`, `IMSINH`, and `IMCOSH` are `#NUM!` when the result overflows. `IMCOT`, `IMCSC`,
  and `IMCSCH` are `#NUM!` at zero.
- Where the other functions divide by an overflowing value, the result is its limit once the
  remaining parts underflow, as in Excel: `IMTAN("1+400i")` is `i` and `IMSECH("1000")` is `0`.
  Before they underflow (`IMTAN("1+360i")`, `IMSECH("720")`) the result is unavailable.

### CONVERT

Unit names are case-sensitive (`km`, not `KM`). An unknown unit, a prefix the unit does not take, or
units of different kinds are `#N/A`. Metric units take the decimal prefixes; `bit` and `byte` also
take the binary ones.

## Math

### GCD, LCM, MULTINOMIAL, SERIESSUM

`GCD`, `LCM`, and `MULTINOMIAL` read text anywhere as a number. A blank cell within a range is 0, so
`LCM` over one is 0; an argument that is one blank cell is passed over. The coefficients of
`SERIESSUM` skip blanks without using up a power; text and logical values among them are `#VALUE!`.

`MULTINOMIAL` is `#NUM!` when its arguments add up to more than 170, where Excel's factorial of the
sum passes the largest number.

### COMBIN, COMBINA, PERMUT, PERMUTATIONA

An argument of 2^31 − 1 or more is `#NUM!`; for `COMBINA`, that is the limit of `number +
number_chosen − 1`.

### MDETERM

Needs a square array of numbers and returns errors in it. A singular matrix is 0.

## Information

### CELL

`CELL(info_type, reference)` calculates the types that the workbook alone defines, in any ASCII
case. A range reports its upper-left cell.

| Type | Result |
| --- | --- |
| `"address"` | `$A$1` text, for a reference on the formula's sheet |
| `"row"`, `"col"` | row or column number |
| `"contents"` | the value, 0 for an empty cell |
| `"type"` | `"b"` for an empty cell, `"l"` for text, `"v"` otherwise |
| `"format"` | the code Microsoft documents for the number format, such as `"G"`, `"F0"`, `",2"`, `"C0-"`, `"P2"`, `"S2"`, or `"D1"` to `"D9"`; `yyyy-mm-dd` is `"G"` |
| `"color"` | 1 for a format code that ends in `-` (negative values in color), otherwise 0 |
| `"parentheses"` | 0 |

A session recalculates formulas that call `CELL` after a number-format edit. A `CELL` formula that
refers to its own cell is a circular reference.

Unavailable: the types that read the column width, alignment, protection, or file name; an omitted
or empty reference, which means the selection; the address of a cell on another sheet, which
includes the file name; the format of an empty position or of a format Microsoft does not list; and
the `"type"` of a formula with a blank result.

### ISEVEN, ISODD

They test the truncated number, and accept text that reads as a number. The other `IS` functions
look at the type of the value and do not convert text.

### ERROR.TYPE

`#SPILL!` is 9 and `#CALC!` is 14.

## Random

`RAND`, `RANDBETWEEN`, and `RANDARRAY` draw from the `random_seed` of the calculation options.
Without a seed they report `calculation.volatile_input_missing`; invalid arguments still return
their Excel error.

- `RAND()` is at least 0 and below 1.
- `RANDBETWEEN(bottom, top)` is an integer from `bottom` rounded up through `top` rounded down, or
  `bottom` rounded up when no integer lies between them (`RANDBETWEEN(1.5,1.6)` is 2). `bottom` above
  `top`, or a span too wide for a double, is `#NUM!`.
- `RANDARRAY([rows], [columns], [min], [max], [whole_number])` spills numbers from `min` (default 0)
  up to `max` (default 1), or integers from `min` through `max` when `whole_number` is TRUE. `rows`
  and `columns` default to 1 and are truncated; `min` may equal `max`.

| `RANDARRAY` argument | Error |
| --- | --- |
| Negative dimension or one above 1,048,576, `min` above `max`, or fractional `min` or `max` with `whole_number` | `#VALUE!` |
| Dimension that truncates to 0 | `#CALC!` |
| Span from `min` to `max` too wide for a double | `#NUM!` |

## Web

### ENCODEURL

Keeps ASCII letters, digits, `-`, `.`, and `_`, and replaces each byte of any other character in
UTF-8 with `%` and two uppercase hexadecimal digits: `ENCODEURL("~가")` is `%7E%EA%B0%80`.

### FILTERXML

`FILTERXML(xml, xpath)` reads `xml` as XML 1.0 with namespaces and spills the string values of the
nodes that the XPath 1.0 expression selects, in document order, down one column. Text that is not
well-formed XML or that uses an undeclared namespace prefix is `#VALUE!`.

Only Excel for Windows runs `FILTERXML`, so what Microsoft does not document is unavailable:

- a selected value that reads as a number or is empty, and an empty selection;
- an expression that is not XPath 1.0 or whose value is not a node set;
- a DTD, variables, namespace prefixes in the expression, the `namespace` axis, `id()`, and
  `lang()`;
- any result, position, count, or string value that a white-space-only text node would change.
