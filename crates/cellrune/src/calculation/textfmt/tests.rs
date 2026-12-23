use super::super::value::ErrorKind;
use super::{FormatContext, format_number, format_text};
use crate::{DateSystem, Locale};

const CONTEXT: FormatContext = FormatContext {
    date_system: DateSystem::Excel1900,
    locale: Locale::EnUs,
    formula: true,
    decimal: true,
};

fn text(value: f64, format: &str) -> Result<String, ErrorKind> {
    format_number(value, format, CONTEXT)
}

fn assert_text(value: f64, format: &str, expected: &str) {
    assert_eq!(
        text(value, format).as_deref(),
        Ok(expected),
        "{value} with {format:?}"
    );
}

fn assert_unsupported(value: f64, format: &str) {
    assert_eq!(
        text(value, format),
        Err(ErrorKind::Unsupported),
        "{value} with {format:?}"
    );
}

/// Serial date-time of a clock time on day zero.
fn clock(hours: f64, minutes: f64, seconds: f64) -> f64 {
    (hours * 3_600.0 + minutes * 60.0 + seconds) / 86_400.0
}

#[test]
fn digit_codes_follow_mac_excel_16_114() {
    assert_text(1234.567, "$#,##0.00", "$1,234.57");
    assert_text(-5.0, "$0", "-$5");
    assert_text(12.0, "00000", "00012");
    assert_text(123.0, "\"000\"#", "000123");
    assert_text(0.631, "0.#", "0.6");
    assert_text(12.0, "#.0#", "12.0");
    assert_text(0.5, "#.00", ".50");
    assert_text(0.5, "#", "1");
    assert_text(-2.5, "0", "-3");
    assert_text(-1234.5, "#,##0", "-1,235");
    // A zero integer part without a `0` placeholder shows nothing, and the decimal point always
    // shows.
    assert_text(0.0, "#", "");
    assert_text(0.0, "#.##", ".");
    assert_text(1.0, "0.#", "1.");
    assert_text(1.0, "#.", "1.");
    assert_text(0.5, "0.", "1.");
    assert_text(1.0, "0.#;-0.#", "1.");
    assert_text(-1.0, "0.#;-0.#", "-1.");
    assert_text(0.0, "#;-#", "");
    assert_text(1.0, "#,", "");
    assert_text(-0.4, "#;(#)", "()");
    assert_text(1.0, "0.#?", "1. ");
    assert_text(0.5, "#.0?", ".5 ");
    // A negative number shows its sign only when a nonzero digit shows.
    assert_text(-0.4, "#.#", "-.4");
    assert_text(-0.4, "0", "0");
    assert_text(-0.4, "#", "");
    assert_text(-0.04, "#.#", ".");
    assert_text(-0.001, "0.00", "0.00");
    assert_text(-0.001, "0.00 \"x\"", "0.00 x");
    assert_text(-0.001, "0.0?", "0.0 ");
    assert_text(-0.001, "#.#?", ". ");
    assert_text(-0.4, "0%", "-40%");
    assert_text(-0.004, "0%", "0%");
    assert_text(-1e-20, "0", "0");
    assert_text(-0.000_4, "0.00E+00", "-4.00E-04");
    // Scientific layouts that would need the rules of an unshown decimal point are unmeasured.
    assert_unsupported(1.0, "0.#E+0");
    assert_unsupported(0.0, "#.0E+0");
    assert_text(0.0, "0.0E+0", "0.0E+0");
}

#[test]
fn digits_round_the_fifteen_digit_decimal_half_away_from_zero() {
    assert_text(1.005, "0.00", "1.01");
    assert_text(-1.005, "0.00", "-1.01");
    assert_text(2.675, "0.00", "2.68");
    assert_text(1.15, "0.0", "1.2");
    assert_text(0.285, "0%", "29%");
    assert_text(0.285, "0.0%", "28.5%");
    assert_text(0.1 + 0.2, "0.00000000000000000", "0.30000000000000000");
    assert_text(1_234_567.0, "#,##0,", "1,235");
    assert_text(1_234_500.0, "0.0,,", "1.2");
    assert_text(1.005, "0.00E+00", "1.01E+00");
    assert_text(1005.0, "0.00E+0", "1.01E+3");
    assert_text(1.005e20, "0.00E+00", "1.01E+20");
    assert_text(12_345.0, "##0.0E+0", "12.3E+3");
    assert_text(999.999_999_999_999_9, "0.0E+0", "1.0E+3");
    // A tie past the fifteenth digit rounds toward zero (Mac Excel 16.114).
    assert_text(1_234_567_890_123_455.0, "0", "1234567890123450");
    assert_text(12_345_678_901_234.75, "0.0", "12345678901234.7");
    assert_text(1_234_567_890_123_456.0, "0", "1234567890123460");
    // Subnormal magnitudes keep their exponent.
    assert_text(f64::from_bits(1), "0.00E+00", "4.94E-324");
    assert_text(5e-310, "0.00E+00", "5.00E-310");
}

#[test]
fn large_numbers_show_fifteen_significant_digits_then_zeros() {
    assert_text(1e20, "0", "100000000000000000000");
    assert_text(1e20, "#,##0", "100,000,000,000,000,000,000");
    assert_text(2_f64.powi(60), "0", "1152921504606850000");
    assert_text(1e15 + 0.3, "0.0", "1000000000000000.0");
    assert_text(
        1.234e25,
        "#,##0.00",
        "12,340,000,000,000,000,000,000,000.00",
    );
    assert_text(
        0.000_123_456_789_012_345,
        "0.000000000000000000000000",
        "0.000123456789012345000000",
    );
    assert_text(1e16, "0.00;(0.00)", "10000000000000000.00");
    assert_text(-1e16, "0.00;(0.00)", "(10000000000000000.00)");
    assert_text(1e14, "#,##0.00_)", "100,000,000,000,000.00 ");
    assert_text(1.0, "0.0000000000000000E+0", "1.0000000000000000E+0");
    // A fraction past 2^53 units is beyond the engine.
    assert_unsupported(1e16, "0 ?/?");
}

#[test]
fn results_past_255_characters_or_127_decimals_are_rejected() {
    assert_eq!(text(1e254, "0").map(|text| text.len()), Ok(255));
    assert_eq!(text(1e252, "0.0").map(|text| text.len()), Ok(255));
    let decimals = |count: usize| format!("0.{}", "0".repeat(count));
    assert_eq!(text(1.0, &decimals(127)).map(|text| text.len()), Ok(129));
    let scientific = |count: usize| format!("{}E+0", decimals(count));
    assert_eq!(text(1.0, &scientific(127)).map(|text| text.len()), Ok(132));
    for (value, format) in [
        (1.0, scientific(128)),
        (1.0, format!("0;{}", decimals(128))),
        (1.0, "0 nn".to_owned()),
        (1.0, "nn".to_owned()),
        (-1e254, "0".to_owned()),
        (1e255, "0".to_owned()),
        (1.5e300, "0".to_owned()),
        (1e240, "#,##0".to_owned()),
        (1e253, "0.0".to_owned()),
        (1.0, decimals(128)),
        (1.0, format!("0.{}", "#".repeat(128))),
    ] {
        assert_eq!(text(value, &format), Err(ErrorKind::Value), "{value:e}");
    }
    assert_eq!(text(1e300, "0.0E+0").as_deref(), Ok("1.0E+300"));
    // Text counts UTF-16 code units, as Excel does.
    let emoji = |count: usize| "😀".repeat(count);
    assert_eq!(
        format_text(&emoji(127), "@", CONTEXT).map(|text| text.encode_utf16().count()),
        Ok(254)
    );
    assert_eq!(
        format_text(&emoji(128), "@", CONTEXT),
        Err(ErrorKind::Value)
    );
    assert_eq!(
        format_text("abc", &decimals(128), CONTEXT),
        Err(ErrorKind::Value)
    );
}

#[test]
fn binary_rounding_rounds_the_exact_binary_value() {
    let binary = FormatContext {
        decimal: false,
        ..CONTEXT
    };
    for (value, format, expected) in [
        (1.005, "0.00", "1.00"),
        (0.285, "0%", "28%"),
        // 0.015 is 0.01499999…, although `0.015*100` rounds to the double 1.5.
        (0.015, "0.00", "0.01"),
        (0.015, "0%", "1%"),
        // A binary value that is exactly half rounds away from zero.
        (0.125, "0.00", "0.13"),
        (2_f64.powi(60), "0", "1152921504606846976"),
        (2.5, "0", "3"),
        (-0.001, "0.00", "0.00"),
        // Digits past those a double holds show its exact binary expansion.
        (
            1.0,
            "0.00000000000000000000000",
            "1.00000000000000000000000",
        ),
        (1_234_567.89, "0.0000000000", "1234567.8899999999"),
        (0.3, "0.0000000000000000000", "0.2999999999999999889"),
        (f64::from_bits(1), "0.00E+00", "4.94E-324"),
    ] {
        assert_eq!(
            format_number(value, format, binary).as_deref(),
            Ok(expected),
            "{value} with {format:?}"
        );
    }
}

#[test]
fn sections_select_positive_negative_and_zero_layouts() {
    assert_text(5.0, "0.00;(0.00)", "5.00");
    assert_text(-5.0, "0.00;(0.00)", "(5.00)");
    assert_text(0.0, "0.00;(0.00)", "0.00");
    assert_text(0.0, "0;-0;\"zero\"", "zero");
    assert_text(-0.0, "0;-0;\"zero\"", "zero");
    assert_text(-3.0, "0;;0", "");
    assert_text(7.0, ";;;", "");
    assert_text(7.0, "", "");
    assert_text(7.0, "0;-0;0;@", "7");
}

#[test]
fn unquoted_letters_follow_excel_16_114() {
    // Excel 16.114 for Mac, as Excel Online for curated:arithmetic:c019, shows the letters that are
    // not codes as written and `e` as the four-digit year (excel-measure RESULTS.md, sections N
    // and N2); Mac Excel 2021 stored "z3333o" for the first.
    assert_text(-0.0, "0.00;-0.00;zero", "z1900ro");
    assert_text(45_000.0, "zero", "z2023ro");
    assert_text(0.0, "x", "x");
    assert_text(-5.0, "0 \"x\";0 x", "5 x");
    assert_text(46_230.0, "yyyy r", "2026 r");
    assert_text(3.0, "General x", "3 x");
    assert_text(45_000.25, "yyyyy", "2023");
    assert_text(5.0, "0 x", "5 x");
    assert_text(5.0, "0 \"x\";0", "5 x");
    // Mac Excel 16.114 shows runs of letters that are not codes and letters of other scripts
    // beside digits as written.
    assert_text(5.0, "0 zz", "5 zz");
    assert_text(5.0, "0 aa", "5 aa");
    assert_text(5.0, "#,##0원", "5원");
    assert_text(5.0, "0.0 ㄱㄴ", "5.0 ㄱㄴ");
    assert_text(5.0, "0 α", "5 α");
    assert_text(5.0, "0;\"x\" d", "5");
    assert_text(5.0, "\"x\" d", "x 5");
    // Excel rejects n, N, B, and E as codes, and digits beside date, time, era, and weekday codes,
    // in whichever section they stand.
    for format in [
        "n", "N", "B", "E", "0n;0", "yyyyE", "0n", "0;0n", "0 d", "d 0", "# d", "0 D", "0 e",
        "0 g", "0 b", "0 bb", "0 aaa", "0;0 d", "ss.##", "[h] 0", "0 [h]",
    ] {
        assert_eq!(text(5.0, format), Err(ErrorKind::Value), "{format}");
    }
    assert_text(0.5, "ss.000", "00.000");
    // Accented Latin letters beside digits differ by letter (`0 ä` shows, `0 é` rejects).
    assert_unsupported(5.0, "0 ä");
    assert_unsupported(5.0, "0;0 é");
    // The era and Buddhist-year codes depend on the regional format, and A/P beside digits is
    // unmeasured.
    assert_unsupported(5.0, "abc");
    assert_unsupported(0.0, "g");
    assert_unsupported(5.0, "0 a/p;0");
    assert_unsupported(1.0, "0 a/p");
}

#[test]
fn text_takes_the_text_section_as_in_mac_excel_16_114() {
    let formatted = |format: &str| format_text("abc", format, CONTEXT);
    for (format, expected) in [
        ("0", "abc"),
        ("0.00", "abc"),
        ("0.00E+00", "abc"),
        ("yyyy", "abc"),
        ("\"lit\"", "abc"),
        ("", "abc"),
        ("@", "abc"),
        ("@@", "abcabc"),
        ("0;0;0;\"x\"@", "xabc"),
        ("0;\"x\"@", "xabc"),
        ("0;0;\"x\"@", "xabc"),
        ("0;@", "abc"),
        ("0;0;0;\"lit\"", "lit"),
        ("0;0;0;", ""),
        ("[<5]0", "abc"),
        ("[>5]0;@", "abc"),
        ("[Red]@", "abc"),
        ("_(@_)", " abc "),
        ("*x@", "abc"),
        ("0원", "abc"),
        ("0/2", "abc"),
        ("0 a/p", "abc"),
        ("0.0.0", "abc"),
    ] {
        assert_eq!(formatted(format).as_deref(), Ok(expected), "{format:?}");
    }
    for format in [
        "General",
        "0;General",
        "General;0",
        "0;0;0;General",
        "General@",
        "@;0",
        "0;@;0",
        "\"x\"@;0;0;0",
        "0;0;0;0",
        "0;0;0;[<5]@",
        "0n",
        "TRUE",
        "0 d",
        "d 0",
        "0;0 d",
        "0 g",
        "0 aaa",
        "yyyy n",
        "@0",
        "@%",
        "@.",
        "@/@",
        "[>1]@",
        "0;0;0;yyyy",
    ] {
        assert_eq!(formatted(format), Err(ErrorKind::Value), "{format:?}");
    }
    // A cell shows text in `General` and has no fill width.
    let display = FormatContext {
        formula: false,
        ..CONTEXT
    };
    assert_eq!(format_text("abc", "General", display).as_deref(), Ok("abc"));
    assert_eq!(
        format_text("abc", "*x@", display),
        Err(ErrorKind::Unsupported)
    );
}

#[test]
fn conditions_choose_sections_and_colors_are_not_shown() {
    let phone = "[<=9999999]###-####;(###) ###-####";
    assert_text(1_234_567_898.0, phone, "(123) 456-7898");
    assert_text(5_551_234.0, phone, "555-1234");
    assert_text(150.0, "[Red][<=100]0;[Blue][>100]0.0", "150.0");
    assert_text(50.0, "[Red][<=100]0;[Blue][>100]0.0", "50");
    assert_text(1.5, "[Red]0.00", "1.50");
    assert_unsupported(-5.0, "[<=100]0;0");
    assert_unsupported(5.0, "[Color57]0");
    assert_unsupported(5.0, "[Color0]0");
}

#[test]
fn excel_16_114_measurements_of_fills_palette_colors_fractions_and_seconds() {
    // excel-measure RESULTS.md, section B.
    assert_text(1.5, "*x0", "2");
    assert_text(1.5, "0*x", "2");
    assert_text(1.5, "_x0", " 2");
    assert_text(1.0, "[Color5]0", "1");
    assert_text(1.0, "[color56]0.0", "1.0");
    assert_text(1.999, "# ?/?", "2    ");
    assert_text(5.0, "# ???/???", "5        ");
    assert_text(-0.25, "# ?/?", "- 1/4");
    assert_text(-1.999, "# ?/?", "-2    ");
    let time = |seconds: f64| (16.0 * 3_600.0 + 36.0 * 60.0 + 3.0) / 86_400.0 + seconds / 86_400.0;
    assert_text(time(0.5), "h:mm:ss", "16:36:03");
    assert_text(time(0.49), "h:mm:ss", "16:36:03");
    assert_text(time(0.75), "h:mm:ss", "16:36:04");
    assert_text(time(0.75), "h:mm:ss.0", "16:36:03.8");
    // A zero fraction without a whole part or beside `#`, and a negative number without a whole
    // part, are unmeasured.
    assert_unsupported(0.001, "# ?/?");
    assert_unsupported(1.999, "# #/#");
    assert_unsupported(-0.25, "?/?");
}

#[test]
fn unestablished_combinations_are_unsupported() {
    // A third section after an unconditional second one.
    assert_unsupported(2.0, "[>3]0;0.0;0.00");
    assert_text(2.0, "[>3]0;[<1]0.0;0.00", "2.00");
    // Elapsed time beside a half-day marker or another elapsed code is rejected.
    for format in ["[h]:mm AM/PM", "[mm]:ss A/P", "[h]:[mm]"] {
        assert_eq!(text(0.75, format), Err(ErrorKind::Value), "{format}");
    }
    // A slash beside digits that forms no fraction is unmeasured.
    assert_unsupported(0.25, "#%/#");
}

#[test]
fn literals_between_digit_placeholders_take_digits_from_the_right() {
    assert_text(123_456_789.0, "000-00-0000", "123-45-6789");
    assert_text(123_456.0, "##0° 00' 00''", "12° 34' 56''");
    assert_text(7.0, "0_)", "7 ");
}

#[test]
fn question_marks_pad_with_spaces() {
    assert_text(44.398, "???.???", " 44.398");
    assert_text(102.65, "???.???", "102.65 ");
    assert_text(2.8, "???.???", "  2.8  ");
    assert_text(8.9, "0.0?", "8.9 ");
    assert_text(88.99, "0.0?", "88.99");
}

#[test]
fn trailing_commas_scale_by_thousands() {
    assert_text(12_000.0, "#,###", "12,000");
    assert_text(12_000.0, "#,", "12");
    assert_text(12_200_000.0, "0.0,,\"M\"", "12.2M");
    assert_text(12_200_000.0, "#,###.0,", "12,200.0");
}

#[test]
fn scientific_layouts_show_the_exponent() {
    assert_text(12_200_000.0, "0.00E+00", "1.22E+07");
    assert_text(12_200_000.0, "#0.0E+0", "12.2E+6");
    assert_text(12_200_000.0, "##0.0E+0", "12.2E+6");
    assert_text(0.000_12, "0.00E+00", "1.20E-04");
    assert_text(0.000_12, "0.00E-00", "1.20E-04");
    assert_text(1_200.0, "0.00e-00", "1.20e03");
    assert_text(9.999, "0.00E+00", "1.00E+01");
    assert_text(0.0, "0.00E+00", "0.00E+00");
    assert_text(-12_200_000.0, "0.00E+00", "-1.22E+07");
    assert_unsupported(12.0, "00.0E+0");
}

#[test]
fn fractions_use_the_closest_denominator_their_placeholders_allow() {
    assert_text(4.34, "# ?/?", "4 1/3");
    assert_text(0.34, "# ?/?", " 1/3");
    assert_text(5.25, "# ???/???", "5   1/4  ");
    assert_text(5.3, "# ???/???", "5   3/10 ");
    assert_text(5.25, "?/?", "21/4");
    assert_text(-4.34, "# ?/?", "-4 1/3");
}

#[test]
fn fixed_denominator_fractions_round_to_the_nearest_numerator() {
    // Mac Excel 16.115.2: the nearest numerator, a half rounding up, never reduced; a whole part
    // takes a numerator that reaches the denominator.
    for (value, code, expected) in [
        (0.125, "# ?/8", " 1/8"),
        (0.125, "# ??/16", "  2/16"),
        (1.0 / 16.0, "# ?/8", " 1/8"),
        (3.0 / 16.0, "# ?/8", " 2/8"),
        (5.0 / 16.0, "# ?/8", " 3/8"),
        (7.0 / 16.0, "# ?/8", " 4/8"),
        (1.0 / 32.0, "# ??/16", "  1/16"),
        (3.0 / 32.0, "# ??/16", "  2/16"),
        (0.5, "# ??/16", "  8/16"),
        (2.5, "# ?/8", "2 4/8"),
        (-1.375, "# ?/8", "-1 3/8"),
        (-0.125, "# ?/8", "- 1/8"),
        (0.125, "0 ?/8", "0 1/8"),
        (12.125, "0 ?/8", "12 1/8"),
        (0.125, "# ??/8", "  1/8"),
        (1.5, "# #/8", "1 4/8"),
        (1.5, "# 0/8", "1 4/8"),
        (0.125, "# ?/4", " 1/4"),
        (1.0 / 3.0, "# ?/3", " 1/3"),
        (1.0 / 3.0, "# ?/7", " 2/7"),
        (0.6, "# ?/10", " 6/10"),
        (0.05, "# ?/10", " 1/10"),
        (0.5, "# ?/100", " 50/100"),
        (0.123, "# ??/100", " 12/100"),
        (0.125, "# ?/8 x", " 1/8 x"),
        // Without a whole part the numerator holds the whole value.
        (2.5, "?/8", "20/8"),
        (0.125, "?/8", "1/8"),
        (1.0, "?/8", "8/8"),
        (0.99, "?/8", "8/8"),
        (-0.125, "?/8", "-1/8"),
        (0.0, "?/8", "0/8"),
        (0.03, "?/8", "0/8"),
        (0.125, "#/8", "1/8"),
        (0.125, "0/8", "1/8"),
        (1.5, "0/8", "12/8"),
        (1.0, "0/2", "2/2"),
        (2.5, "0/2;0", "5/2"),
        (-2.5, "0/2;0", "3"),
        // A fraction rounding to zero beside a whole part shows the whole part, zero included,
        // and spaces as wide as the fraction after it.
        (0.0, "# ?/8", "0    "),
        (1.0, "# ?/8", "1    "),
        (2.0, "# ?/8", "2    "),
        (0.03, "# ?/8", "0    "),
        (0.99, "# ?/8", "1    "),
        (-0.03, "# ?/8", "-0    "),
        (-1.0, "# ?/8", "-1    "),
        (0.0, "# ??/16", "0      "),
        (2.0, "# ??/16", "2      "),
        (0.0, "# ?/10", "0     "),
        (0.0, "0 ?/8", "0    "),
        (0.01, "0 ?/8", "0    "),
        (0.0, "0 ??/16", "0      "),
    ] {
        assert_text(value, code, expected);
    }
    // Excel shows a zero fraction beside `#` or `0` numerator placeholders irregularly
    // (`TEXT(0,"# #/8")` is `0`, `TEXT(0,"# 0/8")` is `0/8`).
    assert_unsupported(0.0, "# #/8");
    assert_unsupported(0.0, "# 0/8");
}

#[test]
fn dates_follow_both_date_systems() {
    // DATE(2026,7,27)
    assert_text(46_230.0, "yyyy-mm-dd", "2026-07-27");
    assert_text(46_230.0, "MM/DD/YY", "07/27/26");
    assert_text(46_230.0, "d-mmm-yy", "27-Jul-26");
    assert_text(46_230.0, "dddd, mmmm d, yyyy", "Monday, July 27, 2026");
    assert_text(46_230.0, "ddd mmmmm", "Mon J");
    assert_text(46_230.0, " ", " ");
    assert_text(60.0, "yyyy-mm-dd", "1900-02-29");
    assert_text(0.0, "yyyy-mm-dd ddd", "1900-01-00 Sat");
    assert_text(1.0, "dddd", "Sunday");
    let excel_1904 = FormatContext {
        date_system: DateSystem::Excel1904,
        ..CONTEXT
    };
    assert_eq!(
        format_number(0.0, "yyyy-mm-dd", excel_1904).as_deref(),
        Ok("1904-01-01")
    );
    assert_eq!(
        format_number(44_768.0, "yyyy-mm-dd", excel_1904).as_deref(),
        Ok("2026-07-27")
    );
    assert_text(46_230.0, "yyyyyy eee", "2026 2026");
}

#[test]
fn year_codes_follow_the_measured_lengths() {
    // Excel 16.114 shows DATE(2024,1,15) with "y yyy ee" as "24 2024 2024" and with "e" as
    // "2024" (excel-measure RESULTS.md, section B).
    assert_text(45_306.0, "y yyy ee", "24 2024 2024");
    assert_text(45_306.0, "e", "2024");
    assert_text(45_306.0, "y", "24");
    assert_text(45_306.0, "yyy", "2024");
}

#[test]
fn times_use_twelve_hours_with_a_marker_and_round_to_the_shown_second() {
    let afternoon = clock(16.0, 36.0, 3.75);
    assert_text(clock(4.0, 0.0, 0.0), "h AM/PM", "4 AM");
    assert_text(afternoon, "h:mm AM/PM", "4:36 PM");
    assert_text(afternoon, "h:mm:ss A/P", "4:36:04 P");
    assert_text(afternoon, "hh:mm:ss.00", "16:36:03.75");
    assert_text(afternoon, "h:mm:ss a/p", "4:36:04 p");
    assert_text(clock(0.0, 30.0, 0.0), "h:mm AM/PM", "12:30 AM");
    assert_text(clock(12.0, 0.0, 0.0), "h AM/PM", "12 PM");
    assert_text(
        clock(23.0, 59.0, 59.6),
        "yyyy-mm-dd hh:mm:ss",
        "1900-01-01 00:00:00",
    );
    assert_text(46_230.5, "m/d/yyyy h:mm", "7/27/2026 12:00");
    assert_text(afternoon, "h am/pm", "4 pm");
    assert_text(clock(4.0, 0.0, 0.0), "h aM/PM", "4 aM");
    // A locale code replaces every marker.
    assert_text(afternoon, "[$-409]h a/p", "4 PM");
}

#[test]
fn elapsed_codes_count_past_a_day() {
    assert_text(clock(1.0, 2.0, 0.0), "[h]:mm", "1:02");
    assert_text(clock(0.0, 62.0, 16.0), "[mm]:ss", "62:16");
    assert_text(clock(0.0, 0.0, 3_735.8), "[ss].00", "3735.80");
    assert_text(1.5, "[h]:mm:ss", "36:00:00");
    assert_text(1.999_999, "[h].0", "47.9");
    assert_text(0.51, "m.0", "14.0");
}

#[test]
fn general_shows_the_number_as_text() {
    assert_text(1234.5, "General", "1234.5");
    assert_text(-5.0, "General", "-5");
    assert_text(-5.0, "General;(General)", "(5)");
    assert_text(3.0, "General\" units\"", "3 units");
    assert_text(12_345_678_901.0, "General", "12345678901");
    assert_text(-1_234_567_890.0, "General", "-1234567890");
    assert_text(0.3 + 0.000_000_000_000_000_04, "General", "0.3");
    assert_text(0.001, "General", "0.001");
}

#[test]
fn general_and_a_text_section_show_a_number_in_eleven_characters() {
    // Windows Excel 16.0.20326 shows `@` and, under its Korean name, `General` alike.
    for (value, expected) in [
        (1234.5, "1234.5"),
        (0.1 + 0.2, "0.3"),
        (-std::f64::consts::PI, "-3.141592654"),
        (12_345_678.123_45, "12345678.12"),
        (-1_234_567_890.5, "-1234567891"),
        (99_999_999_999.0, "99999999999"),
        (99_999_999_999.5, "1E+11"),
        (123_456_789_012.0, "1.23457E+11"),
        (0.000_123_456_78, "0.000123457"),
        (0.000_099_999, "0.000099999"),
        (0.000_099_999_999, "1E-04"),
        (0.000_012_345_6, "1.23456E-05"),
        (1e-9, "0.000000001"),
        (1.1e-9, "1.1E-09"),
        (1.234_567_89e100, "1.2346E+100"),
        (9.999_995e99, "1E+100"),
    ] {
        assert_text(value, "General", expected);
        assert_text(value, "@", expected);
    }
    assert_text(-5.0, "\"x\"@", "-5");
    assert_text(-5.0, "0.0;@", "-5.0");
    assert_text(-5.0, "0.0;0;@", "5");
    for format in ["@0", "@ yyyy", "@;0", "0;0;0;0"] {
        assert_eq!(text(5.0, format), Err(ErrorKind::Value), "{format}");
    }
    // How a cell shortens a number depends on its width.
    let display = FormatContext {
        formula: false,
        ..CONTEXT
    };
    for value in [
        123_456_789_012.0,
        std::f64::consts::PI,
        -12_345_678_901.0,
        0.000_01,
    ] {
        assert_eq!(
            format_number(value, "General", display),
            Err(ErrorKind::Unsupported),
            "{value}"
        );
    }
}

#[test]
fn commas_and_placeholders_follow_windows_excel_16_0_20326() {
    for (value, format, expected) in [
        (1_234_567_890.0, "0,## ##, ##", "1,234,56 7,8 90"),
        (5.0, "0,## ##, ##", "0,  5"),
        (1_234_567_890.0, "0,0 000", "1,234,567, 890"),
        (1_234_567.0, "0,0 0,", "1,23 5"),
        (1_234_567.0, "0,0,,-0", "1,234,56-7"),
        // A comma that neither groups nor trails has no effect.
        (12.0, "0, 0", "1 2"),
        (1_234.5, "0,-.0", "1234-.5"),
        (1_234.5, "0.0,0", "1234.50"),
        // A comma that trails or stands before the decimal point divides.
        (1_234_567.0, "0,\"a\"", "1235a"),
        (1_234_567.0, "0,.,0", "1234.6"),
        (1_234_567.0, "0.,-", "1235.-"),
        // Commas after a literal show once.
        (5.0, "x,,0", "x,5"),
        (5.0, "0 ,", "5 ,"),
        (5.0, "0%,", "500%,"),
        (5.0, "\"a\",,\"b\"", "a,b"),
        // Every placeholder without a digit shows its own character.
        (5.0, "0##", "05"),
        (0.0, "0?", "0 "),
        (5.0, "0,###", "0,5"),
        (5.0, "??,???", "     5"),
        (12.0, "0?,???", "0   12"),
        (0.04, "0.0#0", "0.040"),
        (5.0, "0.?0", "5. 0"),
        // Decimal points after the first are literals, and one alone shows the integer part.
        (-1_234.567, "0.0.0", "-1234.5.7"),
        (-5.0, "\"a\".", "-a5."),
        (-0.4, ".", "."),
        // A lone section without digits shows the sign of every negative number.
        (-0.4, "\"pos\"", "-pos"),
        (-0.4, "", "-"),
        (-5.0, "%", "-%"),
        (5.0, "원 zz", "원 zz"),
    ] {
        assert_text(value, format, expected);
    }
    // Slashes after letters of other scripts can be half-day markers.
    assert_unsupported(0.5, "上午/下午 h");
}

#[test]
fn negative_dates_show_in_the_1904_date_system_alone() {
    let excel_1904 = FormatContext {
        date_system: DateSystem::Excel1904,
        ..CONTEXT
    };
    for (value, format, excel_1900, expected_1904) in [
        (-1.0, "yyyy-mm-dd", None, Some("-1904-01-02")),
        (-0.51, "h:mm", None, Some("-12:14")),
        (-0.51, "[h]:mm", None, Some("-12:14")),
        (-1e-9, "ss.0", None, Some("-00.0")),
        (-1.0, "0;yyyy", None, Some("1904")),
        (-1.0, "yyyy;\"n\"", Some("n"), Some("n")),
        // Elapsed time alone has a sign and no last day.
        (-0.51, "[h]\"x\"", Some("-12x"), Some("-12x")),
        (-1.0, "yyyy;[h]", Some("24"), Some("24")),
        (2_958_466.0, "[h]", Some("71003184"), Some("71003184")),
        (2_958_466.0, "h:mm", None, None),
        (2_958_465.999_999, "yyyy", None, None),
        (1e30, "yyyy", None, None),
    ] {
        for (context, expected) in [(CONTEXT, excel_1900), (excel_1904, expected_1904)] {
            assert_eq!(
                format_number(value, format, context),
                expected.map(str::to_owned).ok_or(ErrorKind::Value),
                "{value} with {format:?} in {:?}",
                context.date_system
            );
        }
    }
}

#[test]
fn unmeasured_constructs_stay_unsupported() {
    assert_unsupported(-5.0, "abc");
    assert_unsupported(46_230.0, "[$-F800]dddd");
    assert_unsupported(46_230.0, "[$-407]mmmm");
    assert_unsupported(46_230.0, "[$-411]e");
    // `aaa` has been measured under the Korean regional format alone.
    assert_unsupported(46_230.0, "aaa");
    assert_unsupported(46_230.0, "ggge");
    assert_unsupported(5.0, "0;0;0;0;0");
    assert_text(46_230.0, "[$-409]mmmm", "July");
    assert_text(1234.5, "[$₩-412]#,##0", "₩1,235");
}

#[test]
fn korean_names_show_in_a_korean_section_and_in_the_korean_weekday_code() {
    let korean = FormatContext {
        locale: Locale::KoKr,
        ..CONTEXT
    };
    // 2024-10-14 14:24, a Monday, and the days after it.
    for (value, format, expected) in [
        (45_579.6, "mmm mmmm d ddd dddd", "Oct October 14 Mon Monday"),
        (45_579.6, "h AM/PM", "2 PM"),
        (45_579.6, "aaa aaaa", "월 월요일"),
        (45_579.6, "m월 d일 (aaa)", "10월 14일 (월)"),
        (45_579.6, "[$-409]aaa", "Mon"),
        (45_579.6, "[$-412]mmm mmmm mmmmm", "10 10월 1"),
        (45_579.6, "[$-412]ddd dddd", "월 월요일"),
        (45_579.6, "[$-ko-KR]h AM/PM", "2 오후"),
        (45_579.1, "[$-412]h a/p", "2 오전"),
        (45_580.0, "aaa", "화"),
        (45_581.0, "aaa", "수"),
        (45_582.0, "aaa", "목"),
        (45_583.0, "aaa", "금"),
        (45_584.0, "aaa", "토"),
        (45_585.0, "aaa", "일"),
    ] {
        assert_eq!(
            format_number(value, format, korean).as_deref(),
            Ok(expected),
            "{value} with {format:?}"
        );
    }
    // The locale code decides in the English regional format too.
    assert_text(45_579.6, "[$-412]mmmm aaaa", "10월 월요일");
    assert_text(45_579.6, "[$-en-US]dddd", "Monday");
}
