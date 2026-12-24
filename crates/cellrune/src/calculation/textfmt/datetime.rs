//! Date and time layouts: `yyyy-mm-dd`, `h:mm AM/PM`, `[h]:mm:ss.00`, and the like.

use super::super::functions::{date_from_serial, weekday_monday_zero};
use super::super::value::ErrorKind;
use super::lexer::{EN_US_LOCALE_ID, KO_KR_LOCALE_ID, Meridiem, Placeholder, Token};
use super::{ChosenSection, FormatContext, literal_text};
use crate::{DateSystem, Locale};

/// The primary language, the low ten bits, of Japanese locale identifiers.
const JAPANESE: u32 = 0x11;

/// Month and weekday names and the half-day markers.
pub(super) struct DateNames {
    months: [&'static str; 12],
    month_abbreviations: [&'static str; 12],
    weekdays: [&'static str; 7],
    weekday_abbreviations: [&'static str; 7],
    morning: &'static str,
    evening: &'static str,
}

/// The English (United States) names Microsoft documents for `mmm`, `mmmm`, `ddd`, `dddd`, and
/// `AM/PM`.
pub(super) const EN_US_NAMES: DateNames = DateNames {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    month_abbreviations: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    weekdays: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    weekday_abbreviations: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    morning: "AM",
    evening: "PM",
};

/// The Korean names, as Windows Excel 16.0.20326 shows them. The abbreviated month is its number,
/// and `mmmmm` shows the first digit of it.
const KO_KR_NAMES: DateNames = DateNames {
    months: [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ],
    month_abbreviations: [
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
    ],
    weekdays: [
        "일요일",
        "월요일",
        "화요일",
        "수요일",
        "목요일",
        "금요일",
        "토요일",
    ],
    weekday_abbreviations: ["일", "월", "화", "수", "목", "금", "토"],
    morning: "오전",
    evening: "오후",
};

/// The names a section shows, where they are known. A locale code names the language of them all.
/// Without one, the month, `ddd`, and the half-day markers are English in the Korean regional
/// format too, while `aaa` is Korean there (Windows Excel 16.0.20326) and unmeasured in the English
/// one.
struct SectionNames {
    /// The names of months and of `ddd`.
    dates: Option<&'static DateNames>,
    /// The names of `aaa`.
    weekdays: Option<&'static DateNames>,
    /// Whether the half-day markers show as written.
    written_markers: bool,
}

impl SectionNames {
    fn new(locale_id: Option<u32>, locale: Locale) -> Self {
        let Some(locale_id) = locale_id else {
            return Self {
                dates: Some(&EN_US_NAMES),
                weekdays: (locale == Locale::KoKr).then_some(&KO_KR_NAMES),
                written_markers: true,
            };
        };
        let names = match locale_id {
            EN_US_LOCALE_ID => Some(&EN_US_NAMES),
            KO_KR_LOCALE_ID => Some(&KO_KR_NAMES),
            _ => None,
        };
        Self {
            dates: names,
            weekdays: names,
            written_markers: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Literal(String),
    /// The year in 2 or 4 digits: `y` and `yy` show two, `yyy` and longer four.
    Year(usize),
    /// `e`, the year of the era in a Japanese section and the four-digit year in others.
    EraYear,
    /// `m` or `mm` before resolving to a month or a minute; `mmm` and longer are months.
    MonthOrMinute(usize),
    Month(usize),
    Minute(usize),
    Day(usize),
    /// `ddd`, or `aaa` when `local`; more letters show the full name.
    Weekday {
        abbreviated: bool,
        local: bool,
    },
    Hour(usize),
    Second(usize),
    Elapsed {
        unit: char,
        width: usize,
    },
    /// The `00` of `ss.00` or of `[h].00`.
    SubSecond(usize),
    Meridiem(Meridiem),
}

/// Whether a section shows a date or a time rather than digits.
pub(super) fn is_date_section(tokens: &[Token]) -> bool {
    let has_placeholders = tokens
        .iter()
        .any(|token| matches!(token, Token::Placeholder(_)));
    tokens.iter().any(|token| match token {
        Token::Letters { letter, count, .. } => {
            matches!(letter, 'd' | 'm' | 'y' | 'h' | 's' | 'e') || (*letter == 'a' && *count >= 3)
        }
        Token::Elapsed { .. } => true,
        // Beside digit placeholders `A/P` shows the half of the day of a number (`TEXT(1,"0 a/p")`
        // is `1 a`, Mac Excel 16.114), which digit layouts do not support.
        Token::Meridiem(meridiem) => !(meridiem.is_letter() && has_placeholders),
        _ => false,
    })
}

/// Renders a serial date-time with a date section.
///
/// The 1904 date system shows a negative one as the date and time of its magnitude after a minus
/// sign, and the 1900 one rejects it, unless the section shows only the hours, minutes, or seconds
/// of `[h]`, `[mm]`, or `[ss]` (`TEXT(-1,"[h]")` is `-24`); such a section also has no last day
/// (Windows Excel 16.0.20326).
pub(super) fn render(
    tokens: &[Token],
    chosen: ChosenSection<'_>,
    context: FormatContext,
) -> Result<String, ErrorKind> {
    let parts = resolve_minutes(parts(tokens)?);
    let names = SectionNames::new(chosen.section.locale_id, context.locale);
    let decimals = parts
        .iter()
        .filter_map(|part| match part {
            Part::SubSecond(digits) => Some(*digits),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let twelve_hour = parts.iter().any(|part| matches!(part, Part::Meridiem(_)));
    let elapsed = parts
        .iter()
        .filter(|part| matches!(part, Part::Elapsed { .. }))
        .count();
    if elapsed > 1 || (elapsed == 1 && twelve_hour) {
        return Err(ErrorKind::Value);
    }
    let only_elapsed = elapsed == 1
        && parts
            .iter()
            .all(|part| matches!(part, Part::Elapsed { .. } | Part::Literal(_)));
    if chosen.negative && !only_elapsed && context.date_system == DateSystem::Excel1900 {
        return Err(ErrorKind::Value);
    }
    let ticks_per_second = 10_u64.pow(decimals as u32);
    let ticks_per_day = 86_400 * ticks_per_second;
    let ticks = rounded_ticks(chosen.value.abs(), ticks_per_day as f64);
    if !ticks.is_finite() || ticks >= u64::MAX as f64 {
        return Err(if only_elapsed {
            ErrorKind::Unsupported
        } else {
            ErrorKind::Value
        });
    }
    let ticks = ticks as u64;
    let day = ticks / ticks_per_day;
    let of_day = ticks % ticks_per_day;
    // A section of only elapsed time shows nothing of the date.
    let date_of = if only_elapsed { 0 } else { day };
    let date = date_from_serial(date_of as f64, context.date_system).ok_or(ErrorKind::Value)?;
    let hour = of_day / (3_600 * ticks_per_second);
    let minute = of_day / (60 * ticks_per_second) % 60;
    let second = of_day / ticks_per_second % 60;
    let sub_second = of_day % ticks_per_second;

    let mut output = String::new();
    if chosen.signed && chosen.negative {
        output.push('-');
    }
    for part in &parts {
        match part {
            Part::Literal(text) => output.push_str(text),
            Part::Year(2) => output.push_str(&format!("{:02}", date.year.rem_euclid(100))),
            Part::EraYear
                if chosen
                    .section
                    .locale_id
                    .is_some_and(|id| id & 0x3FF == JAPANESE) =>
            {
                return Err(ErrorKind::Unsupported);
            }
            Part::Year(_) | Part::EraYear => output.push_str(&format!("{:04}", date.year)),
            Part::Month(1) => output.push_str(&date.month.to_string()),
            Part::Month(2) => output.push_str(&format!("{:02}", date.month)),
            Part::Month(count) => {
                let names = names.dates.ok_or(ErrorKind::Unsupported)?;
                let index = date.month as usize - 1;
                match count {
                    3 => output.push_str(names.month_abbreviations[index]),
                    5 => output.extend(names.months[index].chars().next()),
                    _ => output.push_str(names.months[index]),
                }
            }
            Part::Day(count) => output.push_str(&padded(u64::from(date.day), *count)),
            Part::Weekday { abbreviated, local } => {
                let names = if *local { names.weekdays } else { names.dates };
                let names = names.ok_or(ErrorKind::Unsupported)?;
                let weekday = weekday_monday_zero(day as f64, context.date_system)
                    .ok_or(ErrorKind::Unsupported)?;
                let index = (weekday as usize + 1) % 7;
                output.push_str(if *abbreviated {
                    names.weekday_abbreviations[index]
                } else {
                    names.weekdays[index]
                });
            }
            Part::Hour(count) => {
                let shown = if twelve_hour {
                    match hour % 12 {
                        0 => 12,
                        other => other,
                    }
                } else {
                    hour
                };
                output.push_str(&padded(shown, *count));
            }
            Part::Minute(count) => output.push_str(&padded(minute, *count)),
            Part::Second(count) => output.push_str(&padded(second, *count)),
            Part::Elapsed { unit, width } => {
                let total = match unit {
                    'h' => ticks / (3_600 * ticks_per_second),
                    'm' => ticks / (60 * ticks_per_second),
                    _ => ticks / ticks_per_second,
                };
                output.push_str(&padded(total, *width));
            }
            Part::SubSecond(digits) => {
                let text = format!("{:0width$}", sub_second, width = decimals);
                output.push_str(&text[..*digits]);
            }
            Part::Meridiem(written) => {
                let (morning, evening) = if names.written_markers {
                    (written.morning.as_str(), written.evening.as_str())
                } else {
                    let names = names.dates.ok_or(ErrorKind::Unsupported)?;
                    (names.morning, names.evening)
                };
                output.push_str(if hour < 12 { morning } else { evening });
            }
            Part::MonthOrMinute(_) => {
                unreachable!("resolve_minutes leaves months and minutes only")
            }
        }
    }
    Ok(output)
}

/// Rounds `value` days to whole ticks by the exact value of the double. Excel 16.114 shows
/// `TIME(16,36,3)+0.5/86400`, whose double lies just below 16:36:03.5, as `16:36:03`, and the same
/// time plus 0.75 s, just above, as `16:36:04`, while the
/// product in floating point is the half exactly in the first case.
fn rounded_ticks(value: f64, ticks_per_day: f64) -> f64 {
    let product = value * ticks_per_day;
    let rounded = product.round();
    if (rounded - product).abs() != 0.5 {
        return rounded;
    }
    // The fused multiply-add gives the exact rounding error of the product.
    let error = value.mul_add(ticks_per_day, -product);
    if error < 0.0 {
        product.floor()
    } else if error > 0.0 {
        product.ceil()
    } else {
        rounded
    }
}

fn padded(value: u64, width: usize) -> String {
    format!("{value:0width$}")
}

/// Reads date section tokens; constructs whose output has not been established are rejected.
fn parts(tokens: &[Token]) -> Result<Vec<Part>, ErrorKind> {
    let mut parts = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        index += 1;
        let after_time = matches!(
            parts.last(),
            Some(
                Part::Hour(_) | Part::MonthOrMinute(1 | 2) | Part::Second(_) | Part::Elapsed { .. }
            )
        );
        let part = match token {
            Token::Literal(text) => Part::Literal(text.clone()),
            Token::Letters { letter, count, .. } => match (letter, count) {
                // Excel 16.114 shows `y yyy ee` as `24 2024 2024` and `yyyyy` as the four-digit
                // year.
                ('y', 1 | 2) => Part::Year(2),
                ('y', 3..) => Part::Year(4),
                ('e', _) => Part::EraYear,
                ('m', 1..) => Part::MonthOrMinute(*count),
                ('d', 1 | 2) => Part::Day(*count),
                ('d' | 'a', 3..) => Part::Weekday {
                    abbreviated: *count == 3,
                    local: *letter == 'a',
                },
                ('h', 1..=2) => Part::Hour(*count),
                ('s', 1..=2) => Part::Second(*count),
                // `hhh` and `sss` are unmeasured.
                ('h' | 's', _) => return Err(ErrorKind::Unsupported),
                _ => Part::Literal(literal_text(token)?),
            },
            Token::Elapsed { unit, width } => Part::Elapsed {
                unit: *unit,
                width: *width,
            },
            Token::DecimalPoint
                if after_time
                    && tokens.get(index) == Some(&Token::Placeholder(Placeholder::Zero)) =>
            {
                let digits = tokens[index..]
                    .iter()
                    .take_while(|token| **token == Token::Placeholder(Placeholder::Zero))
                    .count();
                if digits > 3 {
                    return Err(ErrorKind::Unsupported);
                }
                index += digits;
                parts.push(Part::Literal(".".to_owned()));
                Part::SubSecond(digits)
            }
            Token::DecimalPoint => Part::Literal(".".to_owned()),
            // A run of commas shows one.
            Token::Comma if index > 1 && tokens[index - 2] == Token::Comma => continue,
            Token::Comma => Part::Literal(",".to_owned()),
            Token::Slash => Part::Literal("/".to_owned()),
            Token::Skip => Part::Literal(" ".to_owned()),
            Token::Meridiem(meridiem) => Part::Meridiem(meridiem.clone()),
            Token::Placeholder(_)
            | Token::Invalid(_)
            | Token::Percent
            | Token::Exponent { .. }
            | Token::TextValue
            | Token::Fill
            | Token::General => return Err(ErrorKind::Unsupported),
        };
        parts.push(part);
    }
    Ok(parts)
}

/// Resolves `m` and `mm`: minutes right after an hour or right before a second or its fraction,
/// months otherwise.
fn resolve_minutes(mut parts: Vec<Part>) -> Vec<Part> {
    let is_code = |part: &Part| !matches!(part, Part::Literal(_));
    for index in 0..parts.len() {
        let Part::MonthOrMinute(count) = parts[index] else {
            continue;
        };
        let after_hour = parts[..index]
            .iter()
            .rev()
            .find(|part| is_code(part))
            .is_some_and(|part| matches!(part, Part::Hour(_) | Part::Elapsed { unit: 'h', .. }));
        let before_second = parts[index + 1..]
            .iter()
            .find(|part| is_code(part))
            .is_some_and(|part| {
                matches!(
                    part,
                    Part::Second(_) | Part::SubSecond(_) | Part::Elapsed { unit: 's', .. }
                )
            });
        parts[index] = if count <= 2 && (after_hour || before_second) {
            Part::Minute(count)
        } else {
            Part::Month(count)
        };
    }
    parts
}
