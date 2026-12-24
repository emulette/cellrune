use cellrune::{
    ArithmeticSemantics, CalculationCellId, CalculationCellResult, CalculationHints,
    CalculationOptions, CellAddress, CellContent, CellValue, DateSystem, ExcelError, FormulaCell,
    FormulaDialect, FormulaMetadata, FormulaText, Locale, LocaleProfile, Provenance,
    ProviderIdentity, SavedResult, Sheet, SheetId, SheetName, SheetVisibility, WorkbookSnapshot,
    WorkbookSource, calculate_workbook, scan_formula_capabilities,
};

#[derive(Debug, Clone, Copy)]
enum Expected {
    Number { value: f64, tolerance: f64 },
    Text(&'static str),
    Logical(bool),
    Error(ExcelError),
}

#[derive(Debug, Clone, Copy)]
struct FormulaCase {
    formula: &'static str,
    expected: Expected,
}

#[test]
fn math_trigonometry_and_combinatorics_match_documented_examples() {
    let pi = std::f64::consts::PI;
    let cases = [
        number("ACOS(-1)", pi, 1e-14),
        number("ACOSH(1)", 0.0, 0.0),
        number("ACOT(1)", pi / 4.0, 1e-14),
        number("ACOTH(2)", 0.549_306_144_334_054_9, 1e-14),
        number("ASIN(1)", pi / 2.0, 1e-14),
        number("ASINH(1)", 0.881_373_587_019_543, 1e-14),
        number("ATAN(1)", pi / 4.0, 1e-14),
        number("ATAN2(-1,-1)", -3.0 * pi / 4.0, 1e-14),
        number("ATANH(0.5)", 0.549_306_144_334_054_9, 1e-14),
        number("COS(0)", 1.0, 0.0),
        number("COSH(0)", 1.0, 0.0),
        number("COT(PI()/4)", 1.0, 1e-14),
        number("COTH(1)", 1.313_035_285_499_331_2, 1e-14),
        number("CSC(PI()/2)", 1.0, 1e-14),
        number("CSCH(1)", 0.850_918_128_239_321_6, 1e-14),
        number("DEGREES(PI())", 180.0, 1e-14),
        number("RADIANS(180)", pi, 1e-14),
        number("SEC(0)", 1.0, 0.0),
        number("SECH(0)", 1.0, 0.0),
        number("SIN(PI()/2)", 1.0, 1e-14),
        number("SINH(0)", 0.0, 0.0),
        number("TAN(PI()/4)", 1.0, 1e-14),
        number("TANH(0)", 0.0, 0.0),
        number("EVEN(-1.1)", -2.0, 0.0),
        number("ODD(0)", 1.0, 0.0),
        number("LOG(8,2)", 3.0, 1e-14),
        number("LOG10(100)", 2.0, 1e-14),
        number("MROUND(10,3)", 9.0, 0.0),
        number("PI()", pi, 0.0),
        number("QUOTIENT(-7,3)", -2.0, 0.0),
        number("SQRTPI(1)", pi.sqrt(), 1e-14),
        number("FACT(5)", 120.0, 0.0),
        number("FACTDOUBLE(10)", 3_840.0, 0.0),
        number("GCD(24,36)", 12.0, 0.0),
        number("LCM(4,6)", 12.0, 0.0),
        number("COMBIN(8,2)", 28.0, 0.0),
        number("COMBINA(4,3)", 20.0, 0.0),
        number("PERMUT(8,2)", 56.0, 0.0),
        number("PERMUTATIONA(3,2)", 9.0, 0.0),
        number("MULTINOMIAL(2,3,4)", 1_260.0, 0.0),
        number("SUMSQ(3,4)", 25.0, 0.0),
        number("SUMX2MY2({2,3,9,1,8,7,5},{6,5,11,7,5,4,4})", -55.0, 0.0),
        number("SUMX2PY2({2,3},{4,5})", 54.0, 0.0),
        number("SUMXMY2({2,3},{4,5})", 8.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let capabilities = scan_formula_capabilities(&workbook);
    assert!(
        capabilities.is_supported(),
        "new function names must be supported by capability analysis: {capabilities:?}"
    );

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn new_functions_propagate_excel_errors_at_documented_boundaries() {
    let cases = [
        error("ACOS(2)", ExcelError::Number),
        error("ACOTH(1)", ExcelError::Number),
        error("ATAN2(0,0)", ExcelError::DivisionByZero),
        error("COT(0)", ExcelError::DivisionByZero),
        error("COT(134217728)", ExcelError::Number),
        error("LOG(-1)", ExcelError::Number),
        error("MROUND(10,-3)", ExcelError::Number),
        error("QUOTIENT(1,0)", ExcelError::DivisionByZero),
        error("FACT(-1)", ExcelError::Number),
        error("COMBIN(2,3)", ExcelError::Number),
        error("SUMXMY2({1,2},{1})", ExcelError::NotAvailable),
        error("SUMSQ(\"not numeric\")", ExcelError::Value),
        error("PI(1)", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn rounding_at_places_beyond_a_double_zeroes_or_leaves_the_value() {
    let cases = [
        number("ROUND(1.5,-2147483648)", 0.0, 0.0),
        error("ROUNDUP(1.5,-2147483648)", ExcelError::Number),
        number("ROUNDDOWN(1.5,-2147483648)", 0.0, 0.0),
        number("TRUNC(1.5,-1E10)", 0.0, 0.0),
        number("ROUND(1,400)", 1.0, 0.0),
        number("ROUND(1E307,2)", 1e307, 0.0),
        number("ROUNDUP(1E307,2)", 1e307, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn v0_1_10_text_and_pcre2_functions_match_documented_semantics() {
    let cases = [
        text(
            "ARRAYTOTEXT({0.1,\"K001\",\"A\";0.2,\"K002\",\"B\";-0.3,\"K003\",\"C\"},1)",
            "{0.1,\"K001\",\"A\";0.2,\"K002\",\"B\";-0.3,\"K003\",\"C\"}",
        ),
        text("ARRAYTOTEXT({\"a\",\"b\"},0)", "a, b"),
        text("REGEXEXTRACT(\"CR-2026-0727\",\"[0-9]{4}\")", "2026"),
        text(
            "REGEXEXTRACT(\"prefix-cell-cell\",\"(?<=prefix-)([a-z]+)-\\1\")",
            "cell-cell",
        ),
        text(
            "REGEXREPLACE(\"CR-2026-0727\",\"[0-9]\",\"#\")",
            "CR-####-####",
        ),
        text(
            "REGEXREPLACE(\"2026-0727\",\"([0-9]{4})-([0-9]{4})\",\"$2/$1\")",
            "0727/2026",
        ),
        text(
            "REGEXREPLACE(\"cellrune\",\"(?<word>[a-z]+)\",\"$<word>-$&\")",
            "cellrune-cellrune",
        ),
        text("REGEXREPLACE(\"a\",\"(?:|a)\",\"X\")", "XXX"),
        text(
            "REGEXREPLACE(\"b\",\"(?J)(?<part>a)|(?<part>b)\",\"${part}\")",
            "b",
        ),
        text(
            "REGEXREPLACE(\"a1 b22 c333\",\"[0-9]+\",\"#\",-2)",
            "a1 b# c333",
        ),
        logical("REGEXTEST(\"CellRune\",\"^cellrune$\",1)", true),
        logical("REGEXTEST(\"CellRune\",\"^cellrune$\")", false),
        logical("REGEXTEST(\"a\",\"(*NO_AUTO_POSSESS)a\")", true),
        logical("REGEXTEST(\"a\",\"(*UTF)a\")", true),
        logical("REGEXTEST(\"abc\",\"\\Qabc\")", true),
        text(
            "REGEXREPLACE(\"a\",\"(*NO_AUTO_POSSESS)(?:|a)\",\"X\")",
            "XXX",
        ),
        text("REGEXREPLACE(\"a\",\"(?x)# (?R)\n(?:|a)\",\"X\")", "XXX"),
        text("REGEXREPLACE(\"a\",\"(*MARK:(?R)\",\"X\")", "XaX"),
        text("REGEXREPLACE(\"a\",\"(?C\"\"(?R)\"\")\",\"X\")", "XaX"),
        text(
            "REGEXREPLACE(\"a\",\"(?x)# comment\"&CHAR(13)&\"|a(?R)\",\"X\")",
            "XaX",
        ),
        text("REGEXREPLACE(\"a\",\"[](?R)]|\",\"X\")", "XaX"),
        text("REGEXREPLACE(\"a\",\"\\Q\",\"X\")", "XaX"),
        text("TEXTSPLIT(\"alpha|beta\",\"|\")", "alpha"),
        error("REGEXEXTRACT(\"abc\",\"[0-9]+\")", ExcelError::NotAvailable),
        error("REGEXTEST(\"abc\",\"(\")", ExcelError::Value),
        error(
            "REGEXTEST(\"a\",\"(*LIMIT_MATCH=999999999999999)a\")",
            ExcelError::Value,
        ),
        error("REGEXREPLACE(\"a\",\"|a(?0)\",\"X\")", ExcelError::Value),
        error("REGEXREPLACE(\"a\",\"|a(?000)\",\"X\")", ExcelError::Value),
        error("REGEXREPLACE(\"a\",\"|a\\g<00>\",\"X\")", ExcelError::Value),
        error(
            "REGEXREPLACE(\"a\",\"(?#\\)|a(?R)\",\"X\")",
            ExcelError::Value,
        ),
        error(
            "REGEXREPLACE(\"a\",\"(*CR)(?x)# comment\"&CHAR(13)&\"|a(?R)\",\"X\")",
            ExcelError::Value,
        ),
        error("REGEXREPLACE(\"b\",\"(a)?b\",\"$1\")", ExcelError::Value),
        error("TEXTSPLIT(\"abc\",\"\")", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn collection_arguments_follow_excel_direct_and_range_coercion_rules() {
    let sheet_id = SheetId::new(1).expect("valid sheet ID");
    let mut sheet = Sheet::new(
        sheet_id,
        SheetName::new("Sheet1").expect("valid sheet name"),
        SheetVisibility::Visible,
    );
    insert_literal(&mut sheet, 1, 1, CellValue::number(2.0).expect("finite"));
    insert_literal(&mut sheet, 2, 1, CellValue::Text("3".to_owned()));
    insert_literal(&mut sheet, 3, 1, CellValue::Logical(true));
    insert_literal(&mut sheet, 5, 1, CellValue::Error(ExcelError::NotAvailable));

    for (row, formula) in [
        (1, "SUMSQ(A1:A4)"),
        (2, "SUMSQ(A1:A5)"),
        (3, "GCD(A1:A2,6)"),
        (4, "SUMSQ(\"2\",TRUE,{3,\"4\",TRUE})"),
        (5, "GCD(\"12\",{18,\"24\"})"),
    ] {
        insert_formula(&mut sheet, row, 2, formula);
    }
    let workbook = workbook_with_sheet(sheet);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    assert_cell_number(&calculation, 1, 2, 4.0, 0.0);
    assert_cell_error(&calculation, 2, 2, ExcelError::NotAvailable);
    assert_cell_number(&calculation, 3, 2, 1.0, 0.0);
    assert_cell_number(&calculation, 4, 2, 14.0, 0.0);
    assert_cell_number(&calculation, 5, 2, 6.0, 0.0);
}

#[test]
fn and_or_and_xor_skip_text_in_references() {
    // Mac Excel 16.114: text in a referenced cell, `TRUE` included, takes no part.
    let mut sheet = Sheet::new(
        SheetId::new(1).expect("valid sheet ID"),
        SheetName::new("Sheet1").expect("valid sheet name"),
        SheetVisibility::Visible,
    );
    insert_literal(&mut sheet, 1, 1, CellValue::Text("x".to_owned()));
    insert_literal(&mut sheet, 2, 1, CellValue::Text("TRUE".to_owned()));
    insert_literal(&mut sheet, 3, 1, CellValue::Text("0".to_owned()));
    for (row, formula) in [
        (1, "AND(A1,TRUE)"),
        (2, "AND(A1:A1,TRUE)"),
        (3, "AND(A3,TRUE)"),
        (4, "OR(A1,FALSE)"),
        (5, "XOR(A1,TRUE)"),
        (6, "AND(A2)"),
        (7, "OR(A2)"),
        (8, "AND(A1)"),
    ] {
        insert_formula(&mut sheet, row, 2, formula);
    }
    let workbook = workbook_with_sheet(sheet);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for row in 1..=3 {
        assert_cell_logical(&calculation, row, 2, true);
    }
    assert_cell_logical(&calculation, 4, 2, false);
    assert_cell_logical(&calculation, 5, 2, true);
    for row in 6..=8 {
        assert_cell_error(&calculation, row, 2, ExcelError::Value);
    }
}

#[test]
fn second_expansion_wave_matches_documented_examples_and_aliases() {
    let normal_cumulative = 0.5 * libm::erfc(-1.0 / std::f64::consts::SQRT_2);
    let normal_density = (-0.5_f64).exp() / (2.0 * std::f64::consts::PI).sqrt();
    let effective = (1.0_f64 + 0.0525 / 4.0).powi(4) - 1.0;
    let mirr = 1.324_32_f64.powf(1.0 / 3.0) - 1.0;
    let cases = [
        number("ERROR.TYPE(NA())", 7.0, 0.0),
        logical("ISERR(1/0)", true),
        logical("ISNONTEXT(1)", true),
        logical("ISREF($A$1048576)", true),
        logical("XOR(TRUE,FALSE,TRUE)", false),
        text("CLEAN(\"abc\")", "abc"),
        text("CONCATENATE(\"a\",1,TRUE)", "a1TRUE"),
        text("UNICHAR(9731)", "☃"),
        number("UNICODE(\"☃\")", 9_731.0, 0.0),
        text("TEXTBEFORE(\"red-blue\",\"-\")", "red"),
        text("TEXTAFTER(\"red-blue\",\"-\")", "blue"),
        text("VALUETOTEXT(\"abc\",1)", "\"abc\""),
        number("DAYS(DATE(2021,3,15),DATE(2021,2,1))", 42.0, 0.0),
        number("DAYS360(DATE(2011,1,1),DATE(2011,12,31))", 360.0, 0.0),
        number("HOUR(0.75)", 18.0, 0.0),
        number("MINUTE(TIME(12,34,56))", 34.0, 0.0),
        number("SECOND(TIME(12,34,56))", 56.0, 0.0),
        number("TIME(12,34,56)", 45_296.0 / 86_400.0, 1e-14),
        number("ISOWEEKNUM(DATE(2012,3,9))", 10.0, 0.0),
        number("WEEKNUM(DATE(2012,3,9),2)", 11.0, 0.0),
        number("CEILING.MATH(-4.3,2)", -4.0, 0.0),
        number("CEILING.PRECISE(-4.3,2)", -4.0, 0.0),
        number("FLOOR.MATH(-4.3,2)", -6.0, 0.0),
        number("FLOOR.PRECISE(-4.3,2)", -6.0, 0.0),
        number("ISO.CEILING(-4.3,2)", -4.0, 0.0),
        text("BASE(15,2,8)", "00001111"),
        number("DECIMAL(\"FF\",16)", 255.0, 0.0),
        number("SERIESSUM(1,0,1,{1,2,3})", 6.0, 0.0),
        number("BIN2DEC(1100100)", 100.0, 0.0),
        text("BIN2HEX(11111011,4)", "00FB"),
        text("BIN2OCT(1001,3)", "011"),
        number("BITAND(13,25)", 9.0, 0.0),
        number("BITLSHIFT(4,2)", 16.0, 0.0),
        number("BITOR(23,10)", 31.0, 0.0),
        number("BITRSHIFT(13,2)", 3.0, 0.0),
        number("BITXOR(5,3)", 6.0, 0.0),
        text("DEC2BIN(9,4)", "1001"),
        text("DEC2HEX(100,4)", "0064"),
        text("DEC2OCT(58,3)", "072"),
        number("DELTA(5,4)", 0.0, 0.0),
        number("ERF(0)", 0.0, 0.0),
        number("ERF.PRECISE(1)", libm::erf(1.0), 1e-14),
        number("ERFC(0)", 1.0, 0.0),
        number("ERFC.PRECISE(1)", libm::erfc(1.0), 1e-14),
        number("GESTEP(5,4)", 1.0, 0.0),
        text("HEX2BIN(\"F\",8)", "00001111"),
        number("HEX2DEC(\"A5\")", 165.0, 0.0),
        text("HEX2OCT(\"F\",3)", "017"),
        text("OCT2BIN(7,4)", "0111"),
        number("OCT2DEC(54)", 44.0, 0.0),
        text("OCT2HEX(100,4)", "0040"),
        number("DOLLARDE(1.02,16)", 1.125, 1e-14),
        number("DOLLARFR(1.125,16)", 1.02, 1e-14),
        number("EFFECT(0.0525,4)", effective, 1e-14),
        number("FVSCHEDULE(1,{0.1,0.2})", 1.32, 1e-14),
        number("ISPMT(0.1,1,10,1000)", -90.0, 1e-14),
        number("MIRR({-100,30,40,50},0.1,0.12)", mirr, 1e-14),
        number("NOMINAL(0.053542667,4)", 0.0525, 1e-9),
        number(
            "PDURATION(0.1,1000,2000)",
            2.0_f64.ln() / 1.1_f64.ln(),
            1e-14,
        ),
        number("RRI(10,1000,2000)", 2.0_f64.powf(0.1) - 1.0, 1e-14),
        number("AVEDEV({2,4,6})", 4.0 / 3.0, 1e-14),
        number("AVERAGEA({2,TRUE,\"x\"})", 1.0, 1e-14),
        number("COVARIANCE.P({1,2,3},{2,4,6})", 4.0 / 3.0, 1e-14),
        number("DEVSQ({2,4,6})", 8.0, 1e-14),
        number("EXPON.DIST(1,2,TRUE)", 1.0 - (-2.0_f64).exp(), 1e-14),
        number("GAUSS(1)", normal_cumulative - 0.5, 1e-14),
        number("GEOMEAN(1,4)", 2.0, 1e-14),
        number("HARMEAN(1,2)", 4.0 / 3.0, 1e-14),
        number("INTERCEPT({2,4,6},{1,2,3})", 0.0, 1e-14),
        number("MAXA({-2,FALSE,\"x\"})", 0.0, 0.0),
        number("MINA({2,TRUE,\"x\"})", 0.0, 0.0),
        number("NORM.DIST(1,0,1,TRUE)", normal_cumulative, 1e-14),
        number("PEARSON({1,2,3},{2,4,6})", 1.0, 1e-14),
        number("PHI(0)", 1.0 / (2.0 * std::f64::consts::PI).sqrt(), 1e-14),
        number(
            "POISSON.DIST(2,3,FALSE)",
            (-3.0_f64).exp() * 9.0 / 2.0,
            1e-14,
        ),
        number("RSQ({1,2,3},{2,4,6})", 1.0, 1e-14),
        number("STANDARDIZE(42,40,1.5)", 4.0 / 3.0, 1e-14),
        number("STDEV.P({2,4})", 1.0, 1e-14),
        number("VAR.P({2,4})", 1.0, 1e-14),
        number("COVAR({1,2,3},{2,4,6})", 4.0 / 3.0, 1e-14),
        number("EXPONDIST(1,2,FALSE)", 2.0 * (-2.0_f64).exp(), 1e-14),
        number("MODE(1,2,2)", 2.0, 0.0),
        number("NORMDIST(1,0,1,FALSE)", normal_density, 1e-14),
        number("POISSON(2,3,FALSE)", (-3.0_f64).exp() * 9.0 / 2.0, 1e-14),
        number("QUARTILE({1,2,3,4},2)", 2.5, 1e-14),
        number("RANK(3,{1,2,3})", 1.0, 0.0),
        number("STDEVP({2,4})", 1.0, 1e-14),
        number("VAR(2,4)", 2.0, 1e-14),
        number("VARP({2,4})", 1.0, 1e-14),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let capabilities = scan_formula_capabilities(&workbook);
    assert!(
        capabilities.is_supported(),
        "all second-wave names must pass capability analysis: {capabilities:?}"
    );
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn second_expansion_wave_rejects_invalid_domains_and_widths() {
    let mirr = 1.324_32_f64.powf(1.0 / 3.0) - 1.0;
    let cases = [
        error("UNICHAR(0)", ExcelError::Value),
        error("TEXTBEFORE(\"abc\",\"-\")", ExcelError::NotAvailable),
        text("TEXTBEFORE(\"abc\",\"x\",-1,0,1)", ""),
        // From the end, the last two letters match first (Mac Excel).
        text("TEXTBEFORE(\"aaa\",\"aa\",-1)", "a"),
        text("TEXTAFTER(\"aaa\",\"AA\",-1,1)", ""),
        text("TEXTAFTER(\"abc\",\"x\",-1,0,1)", "abc"),
        error("HEX2DEC(\" A5 \")", ExcelError::Number),
        error("TIME(-1,0,0)", ExcelError::Number),
        error("BASE(-1,2)", ExcelError::Number),
        error("DECIMAL(\"2\",2)", ExcelError::Number),
        error("BITAND(-1,1)", ExcelError::Number),
        error("DEC2BIN(512)", ExcelError::Number),
        error("EFFECT(-0.1,4)", ExcelError::Number),
        error("FVSCHEDULE(1,{0.1,\"x\"})", ExcelError::Value),
        error("MIRR({-100,-50,200},-1,0.1)", ExcelError::DivisionByZero),
        error("MIRR({-100,30,40,50},0.1,-1)", ExcelError::DivisionByZero),
        number("MIRR({-100,30,40,50},-1,0.12)", mirr, 1e-14),
        error("RRI(-1,1000,2000)", ExcelError::Number),
        error("GEOMEAN(0,1)", ExcelError::Number),
        error(
            "HARMEAN($XFD$1048575:$XFD$1048576)",
            ExcelError::NotAvailable,
        ),
        error("NORM.DIST(1,0,0,TRUE)", ExcelError::Number),
        // Only a negative mean is outside the documented domain.
        number("POISSON.DIST(1,0,TRUE)", 1.0, 0.0),
        text("VALUETOTEXT(1/0,1)", "#DIV/0!"),
        logical("XOR({TRUE,FALSE,TRUE})", false),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn rounding_reads_the_scaled_quotient_to_fifteen_significant_digits() {
    let cases = [
        number("ROUND(1.005,2)", 1.01, 0.0),
        number("ROUND(-1.005,2)", -1.01, 0.0),
        number("ROUND(0.285,2)", 0.29, 0.0),
        number("ROUNDDOWN(1.15,2)", 1.15, 0.0),
        number("TRUNC(1.15,2)", 1.15, 0.0),
        number("ROUNDUP(0.1+0.2,1)", 0.3, 0.0),
        // The quotient is corrected to whole units, but the product is not snapped to 15 digits:
        // both are three units of 0.1, which Excel displays as 0.3.
        number("CEILING(0.1+0.2,0.1)", 0.300_000_000_000_000_04, 0.0),
        number("FLOOR(0.3,0.1)", 0.300_000_000_000_000_04, 0.0),
        number("FLOOR.MATH(0.7,0.1)", 0.700_000_000_000_000_1, 0.0),
        number("MROUND(1.05,0.1)", 1.1, 0.0),
        number("ROUND(2.5,0)", 3.0, 0.0),
        number("ROUND(1234.5,-2)", 1200.0, 0.0),
        number(
            "PERCENTRANK.INC({1,2,3,4,5,6,7,8,9,10,11},3.3,3)",
            0.23,
            0.0,
        ),
        // Mac Excel 16.114: a tie past the fifteenth digit reads toward zero, and a place past it
        // leaves the value unchanged for negative digit counts too.
        number("ROUND(1234567890123470+5,-1)", 1_234_567_890_123_470.0, 0.0),
        number("ROUND(123456789012344+0.5,0)", 123_456_789_012_344.0, 0.0),
        number(
            "(ROUND(1.23456789012345E+20,-2)-1.23456789012345E+20)*1",
            0.0,
            0.0,
        ),
        // INT reads fifteen digits as TRUNC does; QUOTIENT, EVEN, and ODD do not.
        number("INT(0.3/0.1)", 3.0, 0.0),
        number("INT(1-1E-16)", 1.0, 0.0),
        number("INT(-0.3/0.1)", -3.0, 0.0),
        number("QUOTIENT(0.3,0.1)", 2.0, 0.0),
        number("EVEN(2+4E-16)", 4.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn numbers_join_text_with_fifteen_digits_and_literals_keep_fifteen() {
    // Excel 16.0 build 20326.
    let cases = [
        text("2/3&\"\"", "0.666666666666667"),
        text("(1-1E-16)&\"\"", "1"),
        text("(1234567890123450+8)&\"\"", "1234567890123460"),
        text("1234567890123456&\"\"", "1234567890123450"),
        text("0.99999999999999999&\"\"", "0.999999999999999"),
        text("1E+19&\"\"", "10000000000000000000"),
        text("1E+20&\"\"", "1E+20"),
        text("1.5E-17&\"\"", "0.000000000000000015"),
        text("1.23456E-14&\"\"", "1.23456E-14"),
        text("PI()*1E-5&\"\"", "3.14159265358979E-05"),
        text("CEILING(0.1+0.2,0.1)&\"\"", "0.3"),
        number("LEN(1/3)", 17.0, 0.0),
        logical("0.30000000000000004=0.3", true),
        number("(0.30000000000000004-0.3)*1E+17", 0.0, 0.0),
        // Mac Excel 16.114: a tie past the fifteenth digit rounds toward zero.
        text("(1234567890123450+5)&\"\"", "1234567890123450"),
        text("(-1234567890123450-5)&\"\"", "-1234567890123450"),
        // Comparison rounds both numbers to fifteen significant digits.
        logical("1=1+4E-15", true),
        logical("1+4E-15=1+6E-15", false),
        logical("9=9+3E-14", false),
        logical("5=5+5E-15", false),
        logical("0.3=0.3+6E-16", false),
        logical("1E+15=1E+15+4", true),
        // The root correction reads text operands as the operator does.
        number("0.1+0.2-\"0.3\"", 0.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn powers_and_logarithms_follow_excel_zero_and_odd_root_rules() {
    // Mac Excel 16.114: a negative base takes an exponent whose reciprocal is an odd whole number.
    // The odd root is the negated power of the magnitude. Excel's own power is an ulp or so from
    // the correctly rounded one (`(-8)^(1/3)` is -1.9999999999999998 there), which CellRune does
    // not reproduce.
    let odd_root = |base: f64, exponent: f64| -(base.powf(exponent));
    let cases = [
        number("(-8)^(1/3)", -2.0, 0.0),
        number("POWER(-8,1/3)", odd_root(8.0, 1.0 / 3.0), 0.0),
        number("(-27)^(1/3)", odd_root(27.0, 1.0 / 3.0), 0.0),
        number("(-32)^0.2", odd_root(32.0, 0.2), 0.0),
        number("(-8)^(-1/3)", odd_root(8.0, -1.0 / 3.0), 0.0),
        number(
            "(-8)^0.333333333333333",
            odd_root(8.0, 0.333_333_333_333_333),
            0.0,
        ),
        number("(-8)^(1/1000001)", odd_root(8.0, 1.0 / 1_000_001.0), 0.0),
        number("(-8)^3", -512.0, 0.0),
        error("(-8)^(2/3)", ExcelError::Number),
        error("(-8)^0.5", ExcelError::Number),
        error("(-8)^(1/3+1E-12)", ExcelError::Number),
        error("(-8)^(1/1000000)", ExcelError::Number),
        error("0^-1", ExcelError::DivisionByZero),
        error("POWER(0,-1)", ExcelError::DivisionByZero),
        error("0^-0.5", ExcelError::DivisionByZero),
        error("0^0", ExcelError::Number),
        error("POWER(0,0)", ExcelError::Number),
        error("LOG(10,1)", ExcelError::DivisionByZero),
        error("LOG(1,1)", ExcelError::DivisionByZero),
        error("LOG(0,1)", ExcelError::Number),
        error("LOG(10,0)", ExcelError::Number),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    for options in [
        CalculationOptions::default(),
        CalculationOptions::default().with_arithmetic_semantics(ArithmeticSemantics::Ieee754),
    ] {
        let calculation = calculate_workbook(&workbook, options);
        for (offset, case) in cases.iter().enumerate() {
            assert_expected(&calculation, offset as u32 + 1, case);
        }
    }
}

#[test]
fn text_reads_as_a_number_in_the_forms_excel_accepts() {
    // Mac Excel 16.114.
    let time = |hours: f64, minutes: f64| (hours * 3_600.0 + minutes * 60.0) / 86_400.0;
    let cases = [
        number("VALUE(\"1,234\")", 1_234.0, 0.0),
        number("\"1,000\"+1", 1_001.0, 0.0),
        number("\"50%\"*2", 1.0, 0.0),
        number("VALUE(\"1.1%\")", 0.011, 0.0),
        number("--\"%5\"", 0.05, 0.0),
        number("--\"(5)\"", -5.0, 0.0),
        number("--\"$1,000\"", 1_000.0, 0.0),
        number("--\" 1 1/2 \"", 1.5, 0.0),
        number("VALUE(\"1234567890123456\")", 1_234_567_890_123_450.0, 0.0),
        number("VALUE(\"2024-01-15\")", 45_306.0, 0.0),
        number("VALUE(\"1/15/2024\")", 45_306.0, 0.0),
        number("YEAR(\"2024-01-15\")", 2_024.0, 0.0),
        number("DAY(\"2024-01-15 12:30\")", 15.0, 0.0),
        number(
            "VALUE(\"2024-01-15 12:30\")",
            45_306.0 + time(12.0, 30.0),
            0.0,
        ),
        number("--\"12:30\"", time(12.0, 30.0), 0.0),
        number("HOUR(\"2:30 PM\")", 14.0, 0.0),
        number("TIMEVALUE(\"2:30 PM\")", time(14.0, 30.0), 0.0),
        number("DATEVALUE(\"2024-01-15 12:30\")", 45_306.0, 0.0),
        number("SUM(\" 5 \")", 5.0, 0.0),
        number("SUM(\"2024-01-15\")", 45_306.0, 0.0),
        number("COUNT(\"1,000\",\"nan\",\"x\")", 1.0, 0.0),
        number("AVERAGEA(\"50%\")", 0.5, 0.0),
        number("SQRT(\"1,600\")", 40.0, 0.0),
        number("CHOOSE(\"2\",1,2,3)", 2.0, 0.0),
        text("LEFT(\"abc\",\"200%\")", "ab"),
        number("ROUND(\"1,234.567\",1)", 1_234.6, 0.0),
        error("VALUE(\"1,2\")", ExcelError::Value),
        error("VALUE(\"(-5)\")", ExcelError::Value),
        // Mac Excel 16.114 allows spaces after a sign, percent sign, currency symbol, or opening
        // parenthesis, and a percent sign inside the parentheses.
        number("VALUE(\"(5%)\")", -0.05, 0.0),
        number("VALUE(\"( 5 %)\")", -0.05, 0.0),
        number("VALUE(\"- 5\")", -5.0, 0.0),
        number("VALUE(\"% 5\")", 0.05, 0.0),
        number("VALUE(\"$ -5\")", -5.0, 0.0),
        number(
            "VALUE(\"1234567890123456 1/2\")",
            1_234_567_890_123_450.5,
            0.0,
        ),
        error("VALUE(\"-(5%)\")", ExcelError::Value),
        error("VALUE(\"$5%\")", ExcelError::Value),
        error("VALUE(\"inf\")", ExcelError::Value),
        error("VALUE(\"1E+308\")", ExcelError::Value),
        error("--(CHAR(160)&\"5\")", ExcelError::Value),
        error("VALUE(\"2:30PM\")", ExcelError::Value),
        error("SUM(\"x\")", ExcelError::Value),
        error("DATEVALUE(\"5\")", ExcelError::Value),
        // Excel reads these as dates in the current year; CellRune leaves them unread.
        error("VALUE(\"1/2\")", ExcelError::Value),
        error("VALUE(\"5-3\")", ExcelError::Value),
        // Text other than TRUE and FALSE takes no part in AND, OR, and XOR.
        logical("AND(\"0\",1)", true),
        logical("AND(\"x\",1)", true),
        logical("AND(\"\"&\"FALSE\",1)", false),
        logical("OR(\"1\",0)", false),
        logical("XOR(\"1\",TRUE)", true),
        error("OR(\"x\")", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn ieee754_rounding_keeps_the_binary_quotient() {
    let cases = [
        number("ROUND(1.005,2)", 1.0, 0.0),
        number("ROUNDDOWN(1.15,2)", 1.14, 0.0),
        number("TRUNC(1.15,2)", 1.14, 0.0),
        number("ROUNDUP(0.1+0.2,1)", 0.4, 0.0),
        number("CEILING(0.1+0.2,0.1)", 0.4, 0.0),
        number("MROUND(0.285,0.01)", 0.28, 0.0),
        number("FLOOR(0.3,0.1)", 0.2, 0.0),
        number("INT(0.3/0.1)", 2.0, 0.0),
        number(
            "PERCENTRANK.INC({1,2,3,4,5,6,7,8,9,10,11},3.3,3)",
            0.229,
            0.0,
        ),
        number("ROUND(1234567890123470+5,-1)", 1_234_567_890_123_480.0, 0.0),
        // A place past the range of a double leaves the value unchanged in either mode.
        number("ROUND(1,400)", 1.0, 0.0),
        number("ROUND(1E+307,2)", 1e307, 0.0),
        // Comparison is exact and the root correction is off.
        logical("1=1+4E-15", false),
        logical("0.1+0.2=0.3", false),
        number("0.1+0.2-\"0.3\"", 0.1 + 0.2 - 0.3, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(
        &workbook,
        CalculationOptions::default().with_arithmetic_semantics(ArithmeticSemantics::Ieee754),
    );
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn ieee754_reads_and_writes_numbers_as_the_default_does() {
    // Reading numbers from literals and text and writing them as text, and the function
    // semantics, do not depend on the arithmetic semantics.
    let cases = [
        text("2/3&\"\"", "0.666666666666667"),
        text("1E+20&\"\"", "1E+20"),
        text("1234567890123456&\"\"", "1234567890123450"),
        text("(1234567890123450+5)&\"\"", "1234567890123450"),
        logical("0.30000000000000004=0.3", true),
        number("VALUE(\"1,234\")", 1_234.0, 0.0),
        number("VALUE(\"(5%)\")", -0.05, 0.0),
        number("\"50%\"*2", 1.0, 0.0),
        number("DATEVALUE(\"2024-01-15 12:30\")", 45_306.0, 0.0),
        error("VALUE(\"1/2\")", ExcelError::Value),
        logical("AND(\"x\",1)", true),
        error("(-8)^(2/3)", ExcelError::Number),
        error("0^-1", ExcelError::DivisionByZero),
        text("TEXT(\"abc\",\"0\")", "abc"),
        text("TEXT(TRUE,\"0\")", "TRUE"),
        text("TEXT(0,\"#\")", ""),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(
        &workbook,
        CalculationOptions::default().with_arithmetic_semantics(ArithmeticSemantics::Ieee754),
    );
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn left_bit_shifts_past_48_bits_return_num() {
    let cases = [
        number("BITLSHIFT(1,47)", 140_737_488_355_328.0, 0.0),
        error("BITLSHIFT(1,48)", ExcelError::Number),
        error("BITLSHIFT(1073741825,40)", ExcelError::Number),
        error("BITLSHIFT(281474976710655,53)", ExcelError::Number),
        error("BITRSHIFT(1073741825,-40)", ExcelError::Number),
        number("BITRSHIFT(1073741825,-17)", 140_737_488_486_400.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn iso_week_numbers_count_weeks_from_the_first_thursday() {
    let cases = [
        number("ISOWEEKNUM(DATE(2021,1,1))", 53.0, 0.0),
        number("ISOWEEKNUM(DATE(2021,1,4))", 1.0, 0.0),
        number("ISOWEEKNUM(DATE(2021,12,31))", 52.0, 0.0),
        number("ISOWEEKNUM(DATE(2027,1,1))", 53.0, 0.0),
        number("WEEKNUM(DATE(2027,1,4),21)", 1.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn gamma_distribution_family_matches_documented_examples() {
    let cases = [
        number("GAMMA(2.5)", 1.329_340_388_179_137, 1e-12),
        number("GAMMA(-3.75)", 0.267_866_128_861_416_6, 1e-12),
        number(
            "GAMMA.DIST(10.00001131,9,2,FALSE)",
            0.032_639_130_418_294,
            1e-12,
        ),
        number(
            "GAMMA.DIST(10.00001131,9,2,TRUE)",
            0.068_094_003_869_787_33,
            1e-12,
        ),
        number("GAMMA.INV(0.068094,9,2)", 10.000_011_191_437_178, 1e-8),
        number("GAMMALN(4)", 1.791_759_469_228_055, 1e-12),
        number("GAMMALN.PRECISE(4)", 1.791_759_469_228_055, 1e-12),
        number(
            "GAMMADIST(10.00001131,9,2,TRUE)",
            0.068_094_003_869_787_33,
            1e-12,
        ),
        number("GAMMAINV(0.068094,9,2)", 10.000_011_191_437_178, 1e-8),
        error("GAMMA(0)", ExcelError::Number),
        error("GAMMA(-2)", ExcelError::Number),
        error("GAMMA.DIST(-1,9,2,TRUE)", ExcelError::Number),
        error("GAMMA.INV(1,9,2)", ExcelError::Number),
        error("GAMMALN(0)", ExcelError::Number),
        error("GAMMALN.PRECISE(-1)", ExcelError::Number),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn binomial_distribution_family_matches_documented_examples() {
    let cases = [
        number("BINOM.DIST(6,10,0.5,FALSE)", 0.205_078_125, 1e-12),
        number("BINOM.DIST(6,10,0.5,TRUE)", 0.828_125, 1e-12),
        // Forming 1-p directly would round away p before raising the
        // complement to this large trial count.
        number(
            "BINOM.DIST(0,1E20,1E-20,FALSE)",
            0.367_879_441_171_442_33,
            1e-15,
        ),
        number(
            "BINOM.DIST(0,1E20,1E-20,TRUE)",
            0.367_879_441_171_442_33,
            1e-15,
        ),
        number("BINOMDIST(6,10,0.5,FALSE)", 0.205_078_125, 1e-12),
        number(
            "BINOM.DIST.RANGE(60,0.75,48)",
            0.083_974_967_429_047_5,
            1e-12,
        ),
        number(
            "BINOM.DIST.RANGE(60,0.75,45,50)",
            0.523_629_793_471_887_2,
            1e-12,
        ),
        number("BINOM.INV(6,0.5,0.75)", 4.0, 0.0),
        // Large-support CDF probes use the incomplete-beta identity, keeping
        // the integer quantile search inside the default work budget.
        number("BINOM.INV(200000,0.5,0.6)", 100_057.0, 0.0),
        number("CRITBINOM(6,0.5,0.75)", 4.0, 0.0),
        // The p = 1 point mass is resolved before any f64-to-u64 conversion.
        number("BINOM.DIST.RANGE(1E20,1,1E20)", 1.0, 0.0),
        number(
            "NEGBINOM.DIST(10,5,0.25,TRUE)",
            0.313_514_058_478_176_6,
            1e-12,
        ),
        number(
            "NEGBINOM.DIST(10,5,0.25,FALSE)",
            0.055_048_660_375_177_86,
            1e-12,
        ),
        number("NEGBINOMDIST(10,5,0.25)", 0.055_048_660_375_177_86, 1e-12),
        error("BINOM.DIST(-1,10,0.4,FALSE)", ExcelError::Number),
        error("BINOM.DIST.RANGE(10,0.4,3,11)", ExcelError::Number),
        error("BINOM.INV(10,0.4,2)", ExcelError::Number),
        error("NEGBINOM.DIST(-1,4,0.4,TRUE)", ExcelError::Number),
        error("NEGBINOMDIST(6,0,0.4)", ExcelError::Number),
    ];
    let workbook = workbook_with_formula_cases(&cases);
    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn beta_distribution_family_matches_documented_examples() {
    // Microsoft's documented example uses x = 2, alpha = 8, beta = 10 on the
    // interval [1, 3]; the docs round the results to 0.6854706 and 1.4837646.
    let cases = [
        number("BETA.DIST(2,8,10,TRUE,1,3)", 0.685_470_581_054_687_5, 1e-12),
        number("BETA.DIST(2,8,10,FALSE,1,3)", 1.483_764_648_437_5, 1e-12),
        number("BETA.INV(0.685470581,8,10,1,3)", 2.0, 1e-9),
        number("BETADIST(2,8,10,1,3)", 0.685_470_581_054_687_5, 1e-12),
        number("BETAINV(0.685470581,8,10,1,3)", 2.0, 1e-9),
        number("BETA.DIST(0.6,8,10,TRUE)", 0.908_100_745_828_761_5, 1e-12),
        number("BETA.INV(1,2,3)", 1.0, 0.0),
        error("BETA.DIST(2,8,10,TRUE,1,1)", ExcelError::Number),
        error("BETA.DIST(0.5,0,3,TRUE)", ExcelError::Number),
        error("BETA.DIST(0.5,2,-1,TRUE)", ExcelError::Number),
        error("BETA.DIST(-1,8,10,TRUE)", ExcelError::Number),
        error("BETA.INV(0,2,3)", ExcelError::Number),
        error("BETA.INV(1.5,2,3)", ExcelError::Number),
        error("BETADIST(-1,2,3)", ExcelError::Number),
        error("BETAINV(0,2,3)", ExcelError::Number),
        error("BETA.DIST(\"abc\",8,10,TRUE)", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn hypergeometric_distribution_family_matches_documented_examples() {
    // Microsoft documents 1 success drawn from a sample of 4, taken from a
    // population of 20 holding 8 successes: 0.4654 cumulative, 0.3633 mass.
    let cases = [
        number(
            "HYPGEOM.DIST(1,4,8,20,TRUE)",
            0.465_428_276_573_787_44,
            1e-12,
        ),
        number(
            "HYPGEOM.DIST(1,4,8,20,FALSE)",
            0.363_261_093_911_248_7,
            1e-12,
        ),
        number("HYPGEOMDIST(1,4,8,20)", 0.363_261_093_911_248_7, 1e-12),
        error("HYPGEOM.DIST(-1,4,8,20,TRUE)", ExcelError::Number),
        error("HYPGEOM.DIST(5,4,8,20,TRUE)", ExcelError::Number),
        error("HYPGEOM.DIST(1,4,8,0,TRUE)", ExcelError::Number),
        error("HYPGEOMDIST(-1,4,8,20)", ExcelError::Number),
        error("HYPGEOMDIST(1,21,8,20)", ExcelError::Number),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn corpus_driven_functions_match_excel_scalar_contracts() {
    let cases = [
        text("ADDRESS(2,3)", "$C$2"),
        text("ADDRESS(2,3,2)", "C$2"),
        text("ADDRESS(2,3,3,TRUE,\"[Book1]Sheet1\")", "[Book1]Sheet1!$C2"),
        text("ADDRESS(2,3,4,FALSE,\"My Sheet\")", "'My Sheet'!R[2]C[3]"),
        text("CHAR(65)", "A"),
        text("CHAR(128)", "€"),
        number("COLUMN()", 7.0, 0.0),
        number("COLUMN(C7)", 3.0, 0.0),
        number("COLUMN(2:3)", 1.0, 0.0),
        number("COLUMN(B7:B11)", 2.0, 0.0),
        number("COLUMN(B11:D11)", 2.0, 0.0),
        number("COLUMN(E15:G19)", 5.0, 0.0),
        text("DOLLAR(1234.567,2)", "$1,234.57"),
        text("DOLLAR(-1234.5,0)", "($1,235)"),
        text("DOLLAR(1234.567,-2)", "$1,200"),
        text("DOLLAR(M1)", "$1,234.57"),
        text("HYPERLINK(\"https://example.com\")", "https://example.com"),
        text("HYPERLINK(\"https://example.com\",\"Example\")", "Example"),
        text("HYPERLINK(123)", "123"),
        text("LOOKUP(4,{1,2,4,8},{\"a\",\"b\",\"d\",\"h\"})", "d"),
        text("LOOKUP(5,{1,2,4,8},{\"a\",\"b\",\"d\",\"h\"})", "d"),
        text("LOOKUP(4,{8,1,4,2},{\"h\",\"a\",\"d\",\"b\"})", "d"),
        number("LOOKUP(5,{1,2,4,8})", 4.0, 0.0),
        number("LOOKUP(2,{1,10;2,20;3,30})", 20.0, 0.0),
        number("VALUE(\"0.33\")", 0.33, 0.0),
        number("VALUE(\"$1,000\")", 1_000.0, 0.0),
        number("VALUE(\"12.5%\")", 0.125, 0.0),
        number("VALUE(\"($1,234)\")", -1_234.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn corpus_driven_functions_reject_invalid_boundaries() {
    let cases = [
        error("ADDRESS(0,1)", ExcelError::Value),
        error("ADDRESS(1,16385)", ExcelError::Value),
        error("ADDRESS(1,1,5)", ExcelError::Value),
        error("CHAR(0)", ExcelError::Value),
        error("CHAR(129)", ExcelError::Value),
        error("DOLLAR(\"not numeric\")", ExcelError::Value),
        error("HYPERLINK()", ExcelError::Value),
        error("LOOKUP(0,{1,2,4},{10,20,40})", ExcelError::NotAvailable),
        error(
            "LOOKUP(1,{1,2;3,4},{10,20;30,40})",
            ExcelError::NotAvailable,
        ),
        error("VALUE(\"1,00\")", ExcelError::Value),
        error("VALUE(\"NaN\")", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn text_formats_sections_dates_times_fractions_and_exponents() {
    let cases = [
        text("TEXT(DATE(2026,7,27),\"yyyy-mm-dd\")", "2026-07-27"),
        text("TEXT(DATE(2026,7,27),\"dddd\")", "Monday"),
        text("TEXT(60,\"yyyy-mm-dd\")", "1900-02-29"),
        text("TEXT(TIME(13,29,0),\"H:MM AM/PM\")", "1:29 PM"),
        text("TEXT(TIME(1,2,0),\"[h]:mm\")", "1:02"),
        text("TEXT(0*-1,\"0.00;-0.00;\"\"zero\"\"\")", "zero"),
        text(
            "TEXT(1234567898,\"[<=9999999]###-####;(###) ###-####\")",
            "(123) 456-7898",
        ),
        text("TEXT(4.34,\"# ?/?\")", "4 1/3"),
        text("TEXT(12200000,\"0.00E+00\")", "1.22E+07"),
        text("TEXT(12200000,\"#,###.0,\")", "12,200.0"),
        text("TEXT(1234.5,\"General\")", "1234.5"),
        text("TEXT(1.5,\"[Red]0.00\")", "1.50"),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn text_fixed_and_dollar_round_and_format_as_mac_excel_16_114() {
    let cases = [
        text("TEXT(1.005,\"0.00\")", "1.01"),
        text("TEXT(0.285,\"0%\")", "29%"),
        text("TEXT(2^60,\"0\")", "1152921504606850000"),
        text("TEXT(1E+20,\"#,##0\")", "100,000,000,000,000,000,000"),
        text("TEXT(0,\"#\")", ""),
        text("TEXT(1,\"0.#\")", "1."),
        text("TEXT(-0.001,\"0.00\")", "0.00"),
        text("TEXT(\"abc\",\"0.00\")", "abc"),
        text("TEXT(\"abc\",\"0;0;0;\"\"x\"\"@\")", "xabc"),
        text("TEXT(\"5\",\"0.00\")", "5.00"),
        text("TEXT(\"50%\",\"0.00\")", "0.50"),
        text("TEXT(\"\",\"0\")", ""),
        text("TEXT(TRUE,\"0\")", "TRUE"),
        text("TEXT(FALSE,\"\"\"x\"\"@\"\"y\"\"\")", "xFALSEy"),
        text("TEXT(TRUE,\"yyyy\")", "TRUE"),
        text("TEXT(5,\"#,##0원\")", "5원"),
        text("TEXT(-5,\"#,##0원;-#,##0원\")", "-5원"),
        text("FIXED(1.005,2)", "1.01"),
        text("FIXED(-1.005,2)", "-1.01"),
        text("FIXED(1225,-1)", "1,230"),
        text("FIXED(2^60,0)", "1,152,921,504,606,850,000"),
        text("DOLLAR(-1.005)", "($1.01)"),
        error("TEXT(1234.5,\"0n\")", ExcelError::Value),
        error("TEXT(5,\"0;0 d\")", ExcelError::Value),
        error("TEXT(\"abc\",\"General\")", ExcelError::Value),
        error("TEXT(TRUE,\"General\")", ExcelError::Value),
        error("TEXT(\"abc\",\"@;0\")", ExcelError::Value),
        error("TEXT(1E+255,\"0\")", ExcelError::Value),
        error("TEXT(-1E+254,\"0\")", ExcelError::Value),
        error("TEXT(1,\"0;0.\"&REPT(\"0\",128))", ExcelError::Value),
        error("TEXT(1,\"0 nn\")", ExcelError::Value),
        error("FIXED(1E+190,2)", ExcelError::Value),
        error("DOLLAR(1E+190,0)", ExcelError::Value),
        number("LEN(DOLLAR(-1E+188,0))", 254.0, 0.0),
        text("TEXT(1234567890123450+5,\"0\")", "1234567890123450"),
        // Text Excel keeps as text, and the value's error before the format's.
        text(
            "TEXT(\"2024년 1월 15일\",\"yyyy-mm-dd\")",
            "2024년 1월 15일",
        ),
        text("TEXT(\"Jan\",\"mm\")", "Jan"),
        error("TEXT(1/0,NA())", ExcelError::DivisionByZero),
        error("TEXT(NA(),1/0)", ExcelError::NotAvailable),
        error("TEXT(REPT(\"a\",256),\"0\")", ExcelError::Value),
        number("LEN(TEXT(REPT(\"a\",255),\"0\"))", 255.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn text_excel_reads_as_a_number_in_unread_forms_is_unsupported_in_text() {
    // Mac Excel 16.114 reads these as numbers (`TEXT("1/2","mm-dd")` is `01-02`), which the
    // text reader leaves unread, so `TEXT` reports them instead of showing them as written.
    for formula in [
        "TEXT(\"1/2\",\"mm-dd\")",
        "TEXT(\"Jan 2\",\"yyyy-mm-dd\")",
        "TEXT(\"Janua 2\",\"yyyy-mm-dd\")",
        "TEXT(\"15-Jan\",\"yyyy-mm-dd\")",
        "TEXT(\"12:99\",\"h:mm\")",
        "TEXT(\"1,0000\",\"0\")",
    ] {
        let calculation = calculate_workbook(
            &workbook_with_formula_cases(&[text(formula, "")]),
            CalculationOptions::default(),
        );
        assert!(
            matches!(
                calculation.cell(calculation_cell_id(1, 1)),
                Some(CalculationCellResult::Unavailable(_))
            ),
            "{formula}: {:?}",
            calculation.cell(calculation_cell_id(1, 1))
        );
    }
    // Mac Excel 16.114 in the en-KR region reads a currency symbol of another locale, `€5`, which
    // the text reader reads only with the locale's own symbol.
    for (locale, formula) in [
        (Locale::KoKr, "TEXT(\"€5\",\"0.00\")"),
        (Locale::EnUs, "TEXT(\"₩5\",\"0.00\")"),
    ] {
        let calculation = calculate_workbook(
            &workbook_with_formula_cases(&[text(formula, "")]),
            CalculationOptions::default().with_locale_profile(LocaleProfile::new(locale)),
        );
        assert!(
            matches!(
                calculation.cell(calculation_cell_id(1, 1)),
                Some(CalculationCellResult::Unavailable(_))
            ),
            "{formula}: {:?}",
            calculation.cell(calculation_cell_id(1, 1))
        );
    }
}

#[test]
fn ieee754_formats_round_the_binary_value() {
    let cases = [
        text("TEXT(1.005,\"0.00\")", "1.00"),
        text("TEXT(0.285,\"0%\")", "28%"),
        text("TEXT(2^60,\"0\")", "1152921504606846976"),
        text("FIXED(1.005,2)", "1.00"),
        text("DOLLAR(1.005)", "$1.00"),
        text("TEXT(1234567.89,\"0.0000000000\")", "1234567.8899999999"),
        text("TEXT(1,\"0.\"&REPT(\"0\",23))", "1.00000000000000000000000"),
        text("TEXT(\"abc\",\"0\")", "abc"),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    let calculation = calculate_workbook(
        &workbook,
        CalculationOptions::default().with_arithmetic_semantics(ArithmeticSemantics::Ieee754),
    );
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn fixed_rounds_and_formats_decimals_with_optional_grouping() {
    let cases = [
        text("FIXED(1234.567,1)", "1,234.6"),
        text("FIXED(1234.567,-1)", "1,230"),
        text("FIXED(-1234.567,-1,TRUE)", "-1230"),
        text("FIXED(44.332)", "44.33"),
        text("FIXED(12345.6789,2,TRUE)", "12345.68"),
        text("FIXED(\"2\",2,TRUE)", "2.00"),
        text("FIXED(-0.001,2)", "0.00"),
        text("FIXED(1234.5,0,FALSE)", "1,235"),
        error("FIXED(\"K001\",2,TRUE)", ExcelError::Value),
        error("FIXED(1,128)", ExcelError::Value),
    ];
    let workbook = workbook_with_formula_cases(&cases);

    assert!(scan_formula_capabilities(&workbook).is_supported());
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

const fn number(formula: &'static str, value: f64, tolerance: f64) -> FormulaCase {
    FormulaCase {
        formula,
        expected: Expected::Number { value, tolerance },
    }
}

const fn error(formula: &'static str, expected: ExcelError) -> FormulaCase {
    FormulaCase {
        formula,
        expected: Expected::Error(expected),
    }
}

const fn text(formula: &'static str, expected: &'static str) -> FormulaCase {
    FormulaCase {
        formula,
        expected: Expected::Text(expected),
    }
}

const fn logical(formula: &'static str, expected: bool) -> FormulaCase {
    FormulaCase {
        formula,
        expected: Expected::Logical(expected),
    }
}

fn workbook_with_formula_cases(cases: &[FormulaCase]) -> WorkbookSnapshot {
    let sheet_id = SheetId::new(1).expect("valid sheet ID");
    let mut sheet = Sheet::new(
        sheet_id,
        SheetName::new("Sheet1").expect("valid sheet name"),
        SheetVisibility::Visible,
    );
    for (offset, case) in cases.iter().enumerate() {
        insert_formula(&mut sheet, 1, offset as u32 + 1, case.formula);
    }
    workbook_with_sheet(sheet)
}

fn workbook_with_sheet(sheet: Sheet) -> WorkbookSnapshot {
    WorkbookSnapshot::new(
        vec![sheet],
        DateSystem::Excel1900,
        CalculationHints::default(),
        WorkbookSource::default(),
        Provenance::new(
            ProviderIdentity::new("function-coverage-test", "1").expect("valid provider identity"),
            None,
        ),
    )
    .expect("valid workbook")
}

fn insert_formula(sheet: &mut Sheet, row: u32, column: u32, formula: &str) {
    let address = CellAddress::from_indices(row, column).expect("valid formula address");
    sheet
        .insert_cell(
            address,
            CellContent::Formula(FormulaCell::new(
                FormulaDialect::ExcelA1,
                FormulaText::from_xlsx(formula).expect("valid formula text"),
                SavedResult::Missing,
                FormulaMetadata::Normal,
            )),
        )
        .expect("unique formula address");
}

fn insert_literal(sheet: &mut Sheet, row: u32, column: u32, value: CellValue) {
    sheet
        .insert_cell(
            CellAddress::from_indices(row, column).expect("valid literal address"),
            CellContent::Literal(value),
        )
        .expect("unique literal address");
}

fn assert_expected(calculation: &cellrune::CalculationSnapshot, column: u32, case: &FormulaCase) {
    match case.expected {
        Expected::Number { value, tolerance } => {
            assert_cell_number(calculation, 1, column, value, tolerance);
        }
        Expected::Text(text) => assert_cell_text(calculation, 1, column, text),
        Expected::Logical(value) => assert_cell_logical(calculation, 1, column, value),
        Expected::Error(error) => assert_cell_error(calculation, 1, column, error),
    }
}

fn assert_cell_number(
    calculation: &cellrune::CalculationSnapshot,
    row: u32,
    column: u32,
    expected: f64,
    tolerance: f64,
) {
    let cell = calculation_cell_id(row, column);
    let Some(CalculationCellResult::Value(CellValue::Number(actual))) = calculation.cell(cell)
    else {
        panic!(
            "expected numeric result at {row},{column}, got {:?}",
            calculation.cell(cell)
        );
    };
    assert!(
        (actual.get() - expected).abs() <= tolerance,
        "unexpected result at {row},{column}: formula expected {expected}, got {}",
        actual.get()
    );
}

fn assert_cell_error(
    calculation: &cellrune::CalculationSnapshot,
    row: u32,
    column: u32,
    expected: ExcelError,
) {
    let cell = calculation_cell_id(row, column);
    assert_eq!(
        calculation.cell(cell),
        Some(&CalculationCellResult::Value(CellValue::Error(expected))),
        "unexpected error result at {row},{column}"
    );
}

fn assert_cell_text(
    calculation: &cellrune::CalculationSnapshot,
    row: u32,
    column: u32,
    expected: &str,
) {
    let cell = calculation_cell_id(row, column);
    assert_eq!(
        calculation.cell(cell),
        Some(&CalculationCellResult::Value(CellValue::Text(
            expected.to_owned()
        ))),
        "unexpected text result at {row},{column}"
    );
}

fn assert_cell_logical(
    calculation: &cellrune::CalculationSnapshot,
    row: u32,
    column: u32,
    expected: bool,
) {
    let cell = calculation_cell_id(row, column);
    assert_eq!(
        calculation.cell(cell),
        Some(&CalculationCellResult::Value(CellValue::Logical(expected))),
        "unexpected logical result at {row},{column}"
    );
}

fn calculation_cell_id(row: u32, column: u32) -> CalculationCellId {
    CalculationCellId::new(
        SheetId::new(1).expect("valid sheet ID"),
        CellAddress::from_indices(row, column).expect("valid cell address"),
    )
}

#[test]
fn radix_conversions_refuse_a_plus_sign() {
    // Mac Excel 16.115.2: a sign is no digit of a hexadecimal, octal, or binary number.
    let cases = [
        error("HEX2DEC(\"+A\")", ExcelError::Number),
        error("OCT2DEC(\"+7\")", ExcelError::Number),
        error("BIN2DEC(\"+1\")", ExcelError::Number),
        error("HEX2BIN(\"+1\")", ExcelError::Number),
        error("HEX2OCT(\"+1\")", ExcelError::Number),
        error("OCT2BIN(\"+1\")", ExcelError::Number),
        error("BIN2HEX(\"+1\")", ExcelError::Number),
        error("HEX2DEC(\"+\")", ExcelError::Number),
        error("HEX2DEC(\"+FFFFFFFFF\")", ExcelError::Number),
        number("HEX2DEC(\"A\")", 10.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn acoth_keeps_its_precision_over_the_whole_domain() {
    // An independent reference: atanh(1/x) where 1/x is at most a half, and the logarithm of
    // (x+1)/(x-1) between 1 and 2, where x-1 is exact.
    let reference = |x: f64| {
        if x.abs() >= 2.0 {
            (1.0 / x).atanh()
        } else {
            0.5 * ((x + 1.0) / (x - 1.0)).ln()
        }
    };
    // 1 + 10^-14 through 1.9, decimal literals of at most fifteen digits, which read exactly, and
    // 2 through 2E300, both signs.
    let literals = (1..=14)
        .map(|digits| format!("1.{}1", "0".repeat(digits - 1)))
        .chain(["1.5".to_owned(), "1.9".to_owned()])
        .chain((0..=300).step_by(7).map(|exponent| format!("2E{exponent}")))
        .chain(["1E10".to_owned(), "1E17".to_owned()])
        .flat_map(|literal| [literal.clone(), format!("-{literal}")])
        .collect::<Vec<_>>();
    let cases = literals
        .iter()
        .map(|literal| {
            let x = literal.parse::<f64>().expect("literal");
            FormulaCase {
                formula: Box::leak(format!("ACOTH({literal})").into_boxed_str()),
                expected: Expected::Number {
                    value: reference(x),
                    tolerance: reference(x).abs() * 4.0 * f64::EPSILON,
                },
            }
        })
        .collect::<Vec<_>>();
    let workbook = workbook_with_formula_cases(&cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn proper_capitalizes_a_letter_after_any_other_character() {
    // The Microsoft PROPER example and Mac Excel 16.115.2: a digit is no letter, so the letter after
    // it is capitalized.
    let cases = [
        text("PROPER(\"76BudGet\")", "76Budget"),
        text("PROPER(\"a1b2c3\")", "A1B2C3"),
        text("PROPER(\"2-way street\")", "2-Way Street"),
        text("PROPER(\"this is a TITLE\")", "This Is A Title"),
        text("PROPER(\"x's\")", "X'S"),
    ];
    let workbook = workbook_with_formula_cases(&cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn address_quotes_the_sheet_names_excel_quotes() {
    // Mac Excel 16.115.2: a name that could not stand bare in a formula is quoted, one that is a
    // cell in A1 form, an R1C1 reference within the sheet, or a logical value included; a
    // workbook-prefixed name is checked after its prefix, and an empty one is written as `!`.
    let cases = [
        ("S2", "'S2'!$A$1"),
        ("R1C1", "'R1C1'!$A$1"),
        ("1abc", "'1abc'!$A$1"),
        ("a[b]", "'a[b]'!$A$1"),
        ("my sheet", "'my sheet'!$A$1"),
        ("Sheet1", "Sheet1!$A$1"),
        ("A1", "'A1'!$A$1"),
        ("R", "'R'!$A$1"),
        ("RC", "'RC'!$A$1"),
        ("C", "'C'!$A$1"),
        ("C1", "'C1'!$A$1"),
        ("R1", "'R1'!$A$1"),
        ("C16385", "'C16385'!$A$1"),
        ("XFD1", "'XFD1'!$A$1"),
        ("xfd1048576", "'xfd1048576'!$A$1"),
        ("TRUE", "'TRUE'!$A$1"),
        ("true", "'true'!$A$1"),
        ("FALSE", "'FALSE'!$A$1"),
        ("1", "'1'!$A$1"),
        ("€", "'€'!$A$1"),
        ("ab$", "'ab$'!$A$1"),
        ("a-b", "'a-b'!$A$1"),
        ("a#b", "'a#b'!$A$1"),
        ("a\u{a0}b", "'a\u{a0}b'!$A$1"),
        ("[x", "'[x'!$A$1"),
        ("x]", "'x]'!$A$1"),
        ("[]S", "'[]S'!$A$1"),
        ("[Book]my sheet", "'[Book]my sheet'!$A$1"),
        ("[Book]1x", "'[Book]1x'!$A$1"),
        ("a'b", "'a''b'!$A$1"),
        ("a.b", "a.b!$A$1"),
        ("Ab.1", "Ab.1!$A$1"),
        ("가나", "가나!$A$1"),
        ("_x", "_x!$A$1"),
        ("_", "_!$A$1"),
        ("a?b", "a?b!$A$1"),
        ("a\\b", "a\\b!$A$1"),
        ("x€", "x€!$A$1"),
        ("a\u{3000}b", "a\u{3000}b!$A$1"),
        ("Ⅷ", "Ⅷ!$A$1"),
        ("XFE1", "XFE1!$A$1"),
        ("A1B", "A1B!$A$1"),
        ("a1b", "a1b!$A$1"),
        ("R0", "R0!$A$1"),
        ("RC0", "RC0!$A$1"),
        ("R1048577", "R1048577!$A$1"),
        ("R99999999", "R99999999!$A$1"),
        ("[Book]S", "[Book]S!$A$1"),
        ("[Book]R1C1", "[Book]R1C1!$A$1"),
        ("[B]", "[B]!$A$1"),
        ("", "!$A$1"),
    ];
    let formulas = cases
        .iter()
        .map(|(sheet, _)| format!("ADDRESS(1,1,1,TRUE,\"{sheet}\")"))
        .collect::<Vec<_>>();
    let formula_cases = formulas
        .iter()
        .zip(cases)
        .map(|(formula, (_, expected))| FormulaCase {
            formula: Box::leak(formula.clone().into_boxed_str()),
            expected: Expected::Text(expected),
        })
        .collect::<Vec<_>>();
    let workbook = workbook_with_formula_cases(&formula_cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in formula_cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn vlookup_and_hlookup_tell_an_index_below_one_from_one_past_the_table() {
    // The VLOOKUP and HLOOKUP documentation and Mac Excel 16.115.2: an index below 1 is #VALUE!,
    // one greater than the table's columns or rows #REF!.
    let cases = [
        error("VLOOKUP(1,{1,2},0)", ExcelError::Value),
        error("VLOOKUP(1,{1,2},-1)", ExcelError::Value),
        error("VLOOKUP(1,{1,2},0.5)", ExcelError::Value),
        error("VLOOKUP(1,{1,2},3)", ExcelError::Reference),
        error("HLOOKUP(1,{1;2},0)", ExcelError::Value),
        error("HLOOKUP(1,{1;2},3)", ExcelError::Reference),
        number("VLOOKUP(1,{1,2},2.9)", 2.0, 0.0),
    ];
    let workbook = workbook_with_formula_cases(&cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}

#[test]
fn textbefore_and_textafter_cut_at_the_first_of_several_delimiters() {
    // Mac Excel 16.115.2. Forward, the first delimiter to occur cuts, the longest of those starting
    // there, and the next search starts after it. Backward, the search steps left from the end
    // and takes a start where a delimiter ends before the previous match, reporting the longest
    // one starting there.
    let cases = [
        text("TEXTBEFORE(\"a-b_c\",{\"_\",\"-\"})", "a"),
        text("TEXTAFTER(\"a-b_c\",{\"_\",\"-\"})", "b_c"),
        text("TEXTBEFORE(\"a--b\",{\"-\",\"--\"})", "a"),
        text("TEXTBEFORE(\"a--b\",{\"--\",\"-\"})", "a"),
        text("TEXTAFTER(\"a--b\",{\"-\",\"--\"})", "b"),
        text("TEXTAFTER(\"a--b\",{\"--\",\"-\"})", "b"),
        text("TEXTBEFORE(\"a-b_c-d\",{\"_\",\"-\"},2)", "a-b"),
        text("TEXTAFTER(\"a-b_c-d\",{\"_\",\"-\"},-1)", "d"),
        text("TEXTBEFORE(\"aXbxc\",{\"x\",\"y\"},1,1)", "a"),
        error(
            "TEXTBEFORE(\"abc\",{\"x\",\"y\"})",
            ExcelError::NotAvailable,
        ),
        text("TEXTBEFORE(\"a--b\",{\"-\",\"--\"},-1)", "a-"),
        text("TEXTAFTER(\"a--b\",{\"-\",\"--\"},-1)", "b"),
        text("TEXTBEFORE(\"a---b\",{\"-\",\"--\"},-1)", "a--"),
        text("TEXTAFTER(\"a---b\",{\"-\",\"--\"},-1)", "b"),
        text("TEXTBEFORE(\"a---b\",{\"-\",\"--\"},-2)", "a-"),
        text("TEXTAFTER(\"a---b\",{\"-\",\"--\"},-2)", "b"),
        text("TEXTBEFORE(\"a---b\",{\"-\",\"--\"},1)", "a"),
        text("TEXTBEFORE(\"a---b\",{\"-\",\"--\"},2)", "a--"),
        text("TEXTAFTER(\"a---b\",{\"-\",\"--\"},2)", "b"),
        text("TEXTBEFORE(\"x-yz-y\",{\"-y\",\"z-\"},-1)", "x-yz"),
        text("TEXTAFTER(\"x-yz-y\",{\"-y\",\"z-\"},-1)", ""),
        text("TEXTBEFORE(\"x-yz-y\",{\"-y\",\"z-\"},2)", "x-y"),
        text("TEXTBEFORE(\"abc\",{\"x\",\"\"})", ""),
        text("TEXTAFTER(\"abc\",{\"x\",\"\"})", "abc"),
        text("TEXTBEFORE(\"abc\",{\"x\",\"\"},-1)", "abc"),
        text("TEXTBEFORE(\"a,b\",{\"x\",\"y\"},1,0,1)", "a,b"),
        text("TEXTAFTER(\"a,b\",{\"x\",\"y\"},-1,0,1)", "a,b"),
        text("TEXTBEFORE(\"a-b\",{\"-\";\"b\"})", "a"),
        text("TEXTBEFORE(\"a-b\",{\"-\",1})", "a"),
    ];
    let workbook = workbook_with_formula_cases(&cases);
    let calculation = calculate_workbook(&workbook, CalculationOptions::default());
    for (offset, case) in cases.iter().enumerate() {
        assert_expected(&calculation, offset as u32 + 1, case);
    }
}
