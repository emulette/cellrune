# Numerical behavior

This reference describes where CellRune's calculated values match Microsoft Excel exactly, where
they match within a tolerance, and where they deliberately differ. The arguments, errors, and
limits of individual functions are in [FUNCTIONS.md](FUNCTIONS.md).

## Reference workbooks

Compatibility statements are made against committed workbooks that named Excel builds calculated
and saved, not against "Excel" in general. Excel Online is the primary reference; Mac Excel 2021
is an additional one.

| Workbook source | Excel cache producer | Locale | Recorded |
| --- | --- | --- | --- |
| CellRune 0.1.8 formula oracle | Microsoft Excel Online, AppVersion `16.0300` | en-US UI; ko-KR regional format | 2026-07-30 |
| CellRune 0.1.8 formula oracle | Microsoft Macintosh Excel, AppVersion `16.0300` | en-US UI; ko-KR regional format | 2026-07-30 |
| Apache POI formula fixture | Microsoft Excel 2013, AppVersion `15.0300` | en-US currency formatting observed; `1900` date system | 2016-02-15 |
| Apache POI matrix fixture | Microsoft Excel 2016, AppVersion `16.0300` | not recorded; `1900` date system | 2017-07-27 |

An arbitrary workbook's cached values can be stale. The CellRune oracle workbooks were fully
recalculated before they were saved, and they are evidence only for the builds named here.

[conformance/README.md](../conformance/README.md) describes the workbooks, the classification of
each case, and the command that audits CellRune against them. In the audit, finite numbers match
within a scale-relative `1e-8` unless the case has its own comparator; cancellation and
signed-zero cases compare exact bits.

Statements that name another build, such as Mac Excel 16.114, come from separate measurements in
that build.

### What the evidence covers

Every supported function has at least one case in the oracle workbook that matches Excel, except:

- the volatile functions `RAND`, `RANDBETWEEN`, `RANDARRAY`, `NOW`, and `TODAY`;
- `CELL`, whose result can depend on the file name;
- `ENCODEURL` and `FILTERXML`, which neither recorded host implements.

Most functions have a nominal, a coercion, and a domain case. A match shows agreement for the
recorded inputs, not over the function's whole domain, and agreement to `1e-8` rather than to the
last bit. Transcendental and trigonometric functions are evaluated through `libm`.

## Options that change results

The defaults follow Excel. Each option below is part of `CalculationOptions`.

### Arithmetic that cancels to near zero

Writing `0.1` in binary is inexact, so a sum or difference of decimal literals can leave a residue
where the exact answer is zero. Excel corrects some such results to zero but preserves others;
IEEE-754 preserves every residue. `ArithmeticSemantics` selects between the two.

| Formula | Default (`ExcelNearZero`) | Opt-in (`Ieee754`) |
| --- | --- | --- |
| `=0.1+0.2-0.3` | `0` | `5.551115123125783e-17` |
| `=SUM(0.1,0.2,-0.3)` | `0` | `5.551115123125783e-17` |
| `=(0.1+0.2-0.3)` | `5.551115123125783e-17` | `5.551115123125783e-17` |
| `=(0.1+0.2-0.3)*1E+17` | `5.551115123125783` | `5.551115123125783` |
| `=SUM(0.1,0.2,-0.3,0)` | `5.551115123125783e-17` | `5.551115123125783e-17` |
| `=SUMPRODUCT({0.1,0.2,-0.3})` | `5.551115123125783e-17` | `5.551115123125783e-17` |
| `=100.1-100-0.1` | `-5.689893001203927e-15` | `-5.689893001203927e-15` |

Every value in the default column is what Excel 16.0 build 20326 returns, bit for bit. Excel
corrects only:

- the addition or subtraction a formula ends with, unparenthesized, element by element when it
  spills (`={0.1,1}+0.2-0.3` spills `0` and `0.8999999999999999`). Text operands are read as the
  operator reads them first, so `=0.1+0.2-"0.3"` is `0` (Mac Excel 16.114). A defined name's
  formula is a formula of its own, so a name defined as `=0.1+0.2-0.3` is `0` wherever it is used.
  A parenthesized root, a further operation, an `IF` branch, and a `LET` or `LAMBDA` body keep the
  residue, so `=0.1+0.2-0.3=0` is `FALSE`;
- the final addition of the totals of `SUM`, `AVERAGE`, `AVERAGEA`, `SUBTOTAL`, and `AGGREGATE`,
  so `=SUM(0.1,0.2,-0.3)*1E+17` is `0` while `=SUM(0.1,0.2,-0.3,0)`, whose final addition adds
  zero, keeps the residue. `SUMIF(S)`, `AVERAGEIF(S)`, the database functions, `SUMPRODUCT`, and
  `NPV` do not correct their totals.

A corrected result is zero when it is smaller than eight units in the last place of the larger
operand: below `2^(e-49)` for a larger operand in `[2^e, 2^(e+1))`. So `=1+7*2^-52-1` is `0`
and `=1+8*2^-52-1` is `1.7763568394002505e-15`, `=100.1-100-0.1` keeps its residue, and
`=1E+15+0.3-1E+15` is `0` although its exact decimal value is `0.3`: the rule looks at the binary
result only. Microsoft describes the correction in its
[floating-point accuracy note](https://learn.microsoft.com/en-us/troubleshoot/microsoft-365-apps/excel/floating-point-arithmetic-inaccurate-result)
without publishing the boundary; the boundary above is measured.

```rust
use cellrune::{ArithmeticSemantics, CalculationOptions};

let options = CalculationOptions::default()
    .with_arithmetic_semantics(ArithmeticSemantics::Ieee754);
```

### Fifteen-digit comparison and rounding

`ArithmeticSemantics` also selects how numbers compare and round. `=1.1-1` keeps its residue,
`0.10000000000000009`, under either policy; Excel shows it as `0.1` because it renders fifteen
significant digits, and so do comparisons and rounding. Under the default:

- The comparison operators, `SWITCH`, and the criteria of `COUNTIF`, `SUMIF(S)`, `AVERAGEIF(S)`,
  `MAXIFS`, `MINIFS`, and the database functions compare two numbers by their roundings to
  fifteen significant digits, so `=(1.1-1)=0.1` and `=0.1+0.2=0.3` are `TRUE` as in Excel (the
  oracle cases `curated:arithmetic:c004` and `c015`), `=1=1+4E-15` and
  `=POWER(10,15)+1=POWER(10,15)` are `TRUE`, and `=1+4E-15=1+6E-15` and `=5=5+5E-15` are `FALSE`
  (Mac Excel 16.114). Numbers of different signs and a zero compare exactly. `<=` is "less or
  equal", `<>` is "not equal", so `=0.1+0.2>0.3` is `FALSE`. Comparing with zero stays exact; only
  the correction of a formula's root or an aggregate's total makes a residue zero.
- Sorting, `MATCH`, `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `LOOKUP`, `UNIQUE`, `GROUPBY`, and `MODE`
  keep exact order and equality.
- `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `TRUNC`, `INT`, `MROUND`, `CEILING`, `FLOOR`, their `.MATH` and
  `.PRECISE` forms, `ISO.CEILING`, and `PERCENTRANK` read the scaled quotient to fifteen
  significant digits, a tie toward zero, before rounding it, so `ROUND(1.005,2)` is `1.01` and
  `ROUNDDOWN(1.15,2)` is `1.15`. The product is not snapped again: `FLOOR(0.3,0.1)` is three units
  of `0.1`, `0.30000000000000004`, which Excel also returns. A place past the fifteenth significant
  digit leaves the value unchanged (`ROUND(1,400)` is `1`, and `ROUND(1.23456789012345E+20,-2)`
  keeps every bit).
- `TEXT`, `FIXED`, and `DOLLAR` round half away from zero the number's fifteen-significant-digit
  decimal, itself rounded with a tie toward zero and scaled exactly by `%` and thousands commas,
  and show digits past the fifteenth as zeros: `TEXT(1.005,"0.00")` and `FIXED(1.005,2)` are
  `1.01`, `TEXT(0.285,"0%")` is `29%`, `TEXT(1234567890123450+5,"0")` is `1234567890123450`, and
  `TEXT(2^60,"0")` is `1152921504606850000` (Mac Excel 16.114). The display text of a cell rounds
  the same way, since it has no calculation options.

Under `Ieee754` comparison is exact and rounding uses the binary quotient, so `ROUND(1.005,2)` is
`1`, `TEXT(1.005,"0.00")` is `1.00`, `TEXT(0.285,"0%")` is `28%`, and `TEXT(2^60,"0")` is
`1152921504606846976`, the exact decimal of the binary value. Formatting rounds that exact decimal,
as C `printf`, Python, and JavaScript's `toFixed` do, while `ROUND` rounds the binary quotient:
`TEXT(0.015,"0.00")` is `0.01` because the double nearest `0.015` lies below the half, and
`ROUND(0.015,2)` is `0.02` because `0.015*100` rounds to the double `1.5`. `FIXED` and `DOLLAR`
round with `ROUND` first.

### Iterative financial solvers

`IRR`, `XIRR`, `RATE`, `YIELD` with more than one coupon left, and `ODDFYIELD` search for a root,
so their results depend on the search. `FinancialSolverSemantics` selects its budget.

| Function | Default budget | Default tolerance | `ExtendedSearch` |
| --- | --- | --- | --- |
| `IRR` | 20 iterations | `1e-7` | 1,000 / `1e-10` |
| `RATE` | 128 iterations | `1e-7` | 1,000 / `1e-10` |
| `XIRR` | 100 iterations | `1e-8` | 1,000 / `1e-10` |
| `YIELD`, `ODDFYIELD` | 100 evaluations | `1e-7` | 1,000 / `1e-12` |

For `IRR` and `XIRR` the default is the budget and step tolerance Microsoft documents for each
function. Excel tries `RATE` more often than the 20 times it documents, so its budget is the one
that separates the loans Excel solves from those it gives `#NUM!`. `IRR` runs Newton's method on the
logarithm of the present value of the receipts over that of the payments, which finds the rate of a
long loan within its budget. A Newton step that would land at or below -1 moves halfway from the current rate
toward -1 instead, so a search that overshoots the pole can still converge. A search that exhausts
its budget returns `#NUM!`.

`YIELD` and `ODDFYIELD` use a safeguarded Newton search with a bracket. The tolerance applies both
to the step and to the absolute price residual; a small step is accepted only after a separate
residual evaluation also passes. `YIELD` with one coupon left and `ODDLYIELD` are closed forms.

The default reproduces the budget, not Excel's search itself, which Microsoft does not document.
Two searches with the same budget can still disagree on which borderline inputs converge.
`ExtendedSearch` returns a value for some inputs where Excel returns `#NUM!`. When both policies
converge they find the same root; they differ only in when they give up.

```rust
use cellrune::{CalculationOptions, FinancialSolverSemantics};

let options = CalculationOptions::default()
    .with_financial_solver_semantics(FinancialSolverSemantics::ExtendedSearch);
```

### Locale conventions

Some Excel results depend on regional settings: Excel 16.114 for Mac with Korean settings shows
`₩1.50` and `(₩1.50)` for the `DOLLAR` formulas that show `$1.50` and `($1.50)` under English
(United States) ones. CellRune never reads the host locale, so a workbook calculates the same on
every machine. `CalculationOptions::with_locale_profile` selects English (United States), the
default, or Korean (Korea) instead. The locale decides:

| Convention | `EnUs` | `KoKr` |
| --- | --- | --- |
| `DOLLAR` symbol | `$` | `₩` |
| Currency text that reads as a number | `$5` | `₩5` |
| Dates that read as a number | year first or month first (`1/15/2024`) | year first only |
| Month, weekday, and `AM`/`PM` names in `TEXT` | English | not measured, so unsupported |
| `GROUPBY` and `PIVOTBY` total label | `Total` | `합계` |
| Label of a grand total over several levels | `Grand Total` | not measured, so unsupported |
| Byte-counting text functions | [UTF-16 code units](FUNCTIONS.md#byte-counting-and-width-functions) | code page 949 |

The total labels follow a separate display language, because an Excel with an English interface and
Korean regional settings may label totals in English.

## Numbers in formulas and numbers joined to text

These rules hold under either `ArithmeticSemantics`, because they decide how a number is written
rather than how it is calculated.

- A number written in a formula keeps fifteen significant digits, and the digits after them become
  zeros, as Excel reads it: `1234567890123456` is `1234567890123450` and `0.30000000000000004`
  is `0.3`.
- A number joined to text (`&`, `CONCAT`, `LEN`, and the other text arguments) is rounded to
  fifteen significant digits, a tie toward zero (`(1234567890123450+5)&""` is `1234567890123450`,
  Mac Excel 16.114). It is written as a plain decimal when that takes at most twenty
  characters besides the sign and in scientific notation otherwise, with a signed exponent of at
  least two digits: `2/3&""` is `0.666666666666667`, `1E+19&""` is `10000000000000000000`,
  `1E+20&""` is `1E+20`, `1.5E-17&""` is `0.000000000000000015`, and `PI()*1E-5&""` is
  `3.14159265358979E-05`, as in Excel 16.0 build 20326.

### Signed zero

No calculated value is negative zero under either policy: an empty `SUM`, `MIN(-0)`, and
`PRODUCT(-1,0)` all return positive zero, as Excel reports.

## Dates and the 1900 leap-year bug

The `1900` date system reproduces Excel's historical calendar rather than the correct one. Serial
`60` is the non-existent date 1900-02-29, and the weekday sequence is preserved accordingly, so
serial `1` is a Sunday. Workbooks authored in Excel carry serials produced under that calendar.

The `1904` date system has no such adjustment.

## The height of a whole-column array

This is a deliberate difference. Excel treats `A:A` in an array expression as the full 1,048,576
rows. CellRune materializes a bounded height, so `=COUNT(A:A*B:B)` counts the populated extent
rather than a million rows.

The extent is the greatest populated row among the columns the expression references, not the
sheet's used range. Two whole-column operands of different heights share the taller height, and the
shorter one contributes blanks that arithmetic coerces to zero. `SUM(T:T*U:U)` at equal heights and
`SUM(T:T*V:V)` at unequal heights both match the saved Excel results.

Because the extent depends only on the referenced columns, a value written into a column the
expression never names cannot change its result, and full and incremental recalculation agree.

Aggregates that walk a whole-column reference directly, such as `SUM(A:A)`, are unaffected: they
skip blank cells.

## Probability distributions

[FUNCTIONS.md](FUNCTIONS.md#distributions) lists the domains and errors of these functions. A
kernel that cannot produce a value it can stand behind returns an Excel error; none returns an
unconverged number.

### Kernels

A family's cumulative and quantile forms are evaluated through one shared tail kernel, so they
cannot drift apart; the density forms are built on the same `ln_gamma` and `ln_beta` primitives.
Right tails, such as those of the F, t, and chi-squared distributions, are computed directly
instead of as one minus the CDF, so small tails keep their relative precision.

`ln_gamma` is a Lanczos approximation with `g = 607/128` and the 14-term Godfrey coefficient set.
Its relative error stays below `1e-13` across the representable domain, degrading to a few ULP of
absolute error near the zeros at `x = 1` and `x = 2`. Its normalization is assembled in log space,
so small positive arguments do not overflow an otherwise representable result. Every other kernel
here inherits that accuracy floor.

The gamma, beta, chi-squared, F, and t inverses bracket the root and refine it against the same
tails as the cumulative form. A probability as small as `1e-300` is bracketed by binary orders, so
its quantile keeps its digits. A quantile below the smallest double is zero, except that `BETA.INV`
returns `#NUM!` for it, as Excel does.

### Gamma and beta

The incomplete gamma function of a shape below `1e4` uses a power series or a continued fraction.
From `1e4`, which is 20,000 degrees of freedom of a chi-squared distribution, it is a Gauss–Legendre
quadrature of the integrand around its mean, and the density takes the same form of the integrand,
so `GAMMA.DIST`, `GAMMA.INV`, `POISSON.DIST`, and the `CHISQ` functions keep their digits at every
shape.

`GAMMA.DIST` forms `ln(x) - ln(beta)` when `x / beta` leaves the range of a double. This preserves
finite lower tails when direct division would underflow and resolves ratios above the largest
finite double at their limiting CDF or density. `BETA.DIST` and `BETA.INV` normalize finite support
coordinates before subtraction when `B - A` overflows; density Jacobians use the resulting log
width, and inverse interpolation uses a finite convex combination.

At extreme equal shapes, `a = b` on the order of `5e6` and above (a bound derived from the ULP
error of the kernel's `lnΓ` terms), the two branches of the incomplete-beta symmetry can disagree
by the ULP of those terms. A quantile refinement that cannot meet both the bracket-width and the
probability-residual tolerance returns `#N/A` from `GAMMA.INV`, the error Microsoft documents for a
failed search, and `#NUM!` from `BETA.INV`.

Below shape `1e4`, the incomplete-gamma kernel resolves a tail below `ln(f64::MIN_POSITIVE)`, about `-708.396`, to
zero. The incomplete-beta kernel keeps the direct tail in log space through its final
exponentiation, preserving subnormal F, t, beta, binomial, and negative-binomial probabilities when
`f64` can represent them. Values below the smallest `f64` subnormal resolve to zero and their
complements to one.

Density endpoints follow Excel's pole, limit, and zero cases rather than the IEEE result of the
formula. `GAMMA.DIST` gives `#NUM!` at shape 1 too, where the limit is `1 / beta`, although
`CHISQ.DIST(0,2,FALSE)` is that limit:

| Function | Endpoint | Shape < 1 | Shape = 1 | Shape > 1 |
| --- | --- | --- | --- | --- |
| `GAMMA.DIST` | `x = 0` | `#NUM!` | `#NUM!` | `0` |
| `BETA.DIST` | `x = A` | `#NUM!` | `beta / (B - A)` | `0` |
| `BETA.DIST` | `x = B` | `#NUM!` | `alpha / (B - A)` | `0` |

Interior `BETA.DIST` densities carry the `1 / (B - A)` Jacobian, matching Microsoft's documented
example.

### Chi-squared

Excel 16.114 returns `#NUM!` for some quantiles near `1e10` degrees of freedom, the most it accepts,
such as `CHISQ.INV.RT(0.05,1E10)`, `CHISQ.INV.RT(0.05,9.9E9)`, and `CHISQ.INV(0.95,1E10)`, while it
calculates `CHISQ.INV.RT(0.05,5E9)` and `CHISQ.INV.RT(0.1,1E10)`. CellRune returns the quantile for
all of them.

### F and t

The kernel carries the logarithms of both coordinates, so an F ratio that overflows or a coordinate
that underflows can still produce a representable subnormal answer. For shapes of at least `1e6`
within twelve standard deviations of the mean it uses a uniform central expansion; outside that
region a compensated continued fraction avoids cancellation between a large normalization term and
the fraction. The covariance and test functions scale sample moments and standard errors before
squaring or summing, so extreme finite samples do not overflow.

### Binomial, negative binomial, and hypergeometric

`BINOM.DIST` lower CDFs, cumulative `NEGBINOM.DIST`, and the CDF probes of `BINOM.INV` and
`CRITBINOM` use regularized incomplete-beta identities instead of enumerating the support.
Binomial and negative-binomial masses form `ln(1-p)` with `ln1p`, and the two one-term binomial
CDF edges use closed forms, so a tiny probability is not rounded away before exponentiation.

`BINOM.INV` and `CRITBINOM` bisect over integer results and verify `CDF(k-1) < alpha ≤ CDF(k)`
before returning; a failed verification is `#NUM!`. Minimality is exact against this `f64` CDF.
Full-support and degenerate-probability cases return their exact endpoint. Interior
`BINOM.DIST.RANGE` sums and non-degenerate binomial quantiles return `#NUM!` for support indices
above `2^53`, which a double cannot index exactly.

`HYPGEOM.DIST` and `HYPGEOMDIST` evaluate sample sizes through 10,000 as a falling-factorial
product, so no two large `lnΓ` values are subtracted. Above that sample size the kernel uses the
`lnΓ` form, whose relative error grows with the population as `N·ln(N)·f64::EPSILON`.

### Normal and lognormal

The quantile behind `NORM.INV` and `NORM.S.INV` solves a centered erf residual near the median and
a logarithmic smaller-tail residual elsewhere. The far-tail branch uses the
[Laplace continued fraction](https://dlmf.nist.gov/7.9.E1) without exponentiating the tail, so
probabilities down to the smallest `f64` subnormal resolve. A failed solve or a non-finite result
returns `#NUM!`.

The lognormal CDF uses the normal lower tail at `(ln(x) - mean) / standard_dev`; its density is
assembled in log space. The inverse exponentiates the scaled normal quantile: overflow returns
`#NUM!`, and underflow returns zero. These tails follow the mathematics and do not impose Excel's
narrower numeric input and display conventions.

## Engineering functions

The `BESSELI`, `BESSELJ`, `BESSELK`, and `BESSELY` cases compare with Excel under a tolerance of
`2e-7 + 5e-13 * max(abs(actual), abs(expected))`, because some of Excel's saved values carry fewer
significant digits or differ from the mathematical function. It is not the accuracy target of the
kernels, which are tested against 100-decimal-digit references under stricter tolerances.

Complex results compare as exact text, including the `i` or `j` suffix, the sign, and the omitted
unit coefficient. The complex exponential, logarithm, power, division, product, magnitude, and
square root use scaled intermediates, so a finite result is not lost because an intermediate
overflows; a non-finite result is an Excel error. `IMTAN` and `IMCOT` use double-angle forms with
denominators written as `2(cos² a + sinh² b)` and `2(sin² a + sinh² b)` when the imaginary part is
below 1, so small real parts survive and arguments near a real pole, such as `IMTAN("1.5707963")`
and `IMCOT("1E-9")`, keep their digits.

## Financial closed forms

`DDB` evaluates the declining book value directly rather than period by period. `CUMIPMT` and
`CUMPRINC` come from closed forms of the balances rather than from the payments minus the other
part, so the interest at a small rate, such as `CUMIPMT(1E-8,12,1000,1,12,0)`, keeps its digits.

Day counts, coupon dates, and error values of the fixed-income functions compare with Excel
exactly; prices, durations, and yields use the default tolerance.

## Determinants

`MDETERM` uses partial-pivot LU elimination with row-swap parity and a normalized diagonal product.
It returns zero on an exact zero pivot and keeps tiny nonzero determinants that `MINVERSE` rejects
under its conditioning threshold. A non-finite intermediate or final overflow returns `#NUM!`;
final underflow returns zero.

## Reporting a difference

Open an issue with the formula text, the input values, the CellRune result, and the Excel result
together with the Excel build that produced it. Excel's answer can differ between builds, so the
build matters.
