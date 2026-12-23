//! The letter case of UPPER, LOWER, and PROPER, as measured in Windows Excel 16.0.20326 for every
//! character up to U+FFFF.
//!
//! Excel changes one character into one character, so `UPPER("straße")` is `STRAßE`. It also leaves
//! many letters that Unicode gives another case as they are.

/// Ranges in which Excel changes no lowercase letter: the micro sign, phonetic letters, Georgian,
/// polytonic Greek, Roman numerals, and other scripts.
const WITHOUT_UPPERCASE: [(char, char); 25] = [
    ('\u{B5}', '\u{B5}'),
    ('\u{17F}', '\u{17F}'),
    ('\u{19B}', '\u{19B}'),
    ('\u{23F}', '\u{240}'),
    ('\u{250}', '\u{252}'),
    ('\u{25C}', '\u{25C}'),
    ('\u{261}', '\u{261}'),
    ('\u{264}', '\u{266}'),
    ('\u{26A}', '\u{26A}'),
    ('\u{26C}', '\u{26C}'),
    ('\u{271}', '\u{271}'),
    ('\u{282}', '\u{282}'),
    ('\u{287}', '\u{287}'),
    ('\u{29D}', '\u{37D}'),
    ('\u{3D7}', '\u{3D9}'),
    ('\u{3F2}', '\u{3FB}'),
    ('\u{515}', '\u{52F}'),
    ('\u{10D0}', '\u{1D79}'),
    ('\u{1D8E}', '\u{1D8E}'),
    ('\u{1E9B}', '\u{1E9B}'),
    ('\u{1EFB}', '\u{1FE5}'),
    ('\u{2170}', '\u{217F}'),
    ('\u{2C30}', '\u{2C5F}'),
    ('\u{2C73}', '\u{2C73}'),
    ('\u{2C81}', '\u{ABBF}'),
];

/// Ranges in which Excel changes no capital letter.
const WITHOUT_LOWERCASE: [(char, char); 11] = [
    ('\u{370}', '\u{37F}'),
    ('\u{3CF}', '\u{3D8}'),
    ('\u{3F4}', '\u{3FF}'),
    ('\u{514}', '\u{52E}'),
    ('\u{10C7}', '\u{1CBF}'),
    ('\u{1E9E}', '\u{1E9E}'),
    ('\u{1EFA}', '\u{212B}'),
    ('\u{2160}', '\u{216F}'),
    ('\u{2C00}', '\u{2C2F}'),
    ('\u{2C6D}', '\u{2C72}'),
    ('\u{2C7E}', '\u{A7F5}'),
];

/// Excel changes no letter from here on, in UTF-16 the letters of two code units.
const FIRST_SUPPLEMENTARY: char = '\u{10000}';

pub(super) fn uppercase(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_uppercase();
    }
    text.chars()
        .map(|character| match character {
            // UPPER takes the accent of a Greek vowel away, and PROPER keeps it.
            'ά' => 'Α',
            'έ' => 'Ε',
            'ή' => 'Η',
            'ί' => 'Ι',
            'ό' => 'Ο',
            'ύ' => 'Υ',
            'ώ' => 'Ω',
            _ => capital(character),
        })
        .collect()
}

pub(super) fn lowercase(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut characters = text.chars().peekable();
    let mut output = String::with_capacity(text.len());
    while let Some(character) = characters.next() {
        output.push(small(character, characters.peek().copied()));
    }
    output
}

/// Capitalizes each letter that starts the text or follows a character other than a letter, a
/// digit included, and lowercases the other letters.
pub(super) fn proper(text: &str) -> String {
    let mut characters = text.chars().peekable();
    let mut output = String::with_capacity(text.len());
    let mut starts_word = true;
    while let Some(character) = characters.next() {
        let character = small(character, characters.peek().copied());
        // Rust counts the circled letters as alphabetic.
        let letter = character.is_alphabetic() && !('\u{24B6}'..='\u{24E9}').contains(&character);
        output.push(if letter && starts_word {
            capital(character)
        } else {
            character
        });
        starts_word = !letter;
    }
    output
}

fn capital(character: char) -> char {
    match character {
        'ΐ' => 'Ϊ',
        'ΰ' => 'Ϋ',
        _ if within(character, &WITHOUT_UPPERCASE) => character,
        _ => single(character.to_uppercase()).unwrap_or(character),
    }
}

fn small(character: char, next: Option<char>) -> char {
    match character {
        'İ' => 'i',
        // A final sigma stands before anything but a letter, a digit, or a combining mark.
        'Σ' if next.is_none_or(|next| {
            !next.is_alphanumeric() && !('\u{300}'..='\u{36F}').contains(&next)
        }) =>
        {
            'ς'
        }
        'ϒ' => 'υ',
        'ϓ' => 'ύ',
        'ϔ' => 'ϋ',
        // The old Georgian capitals become the letters in use.
        '\u{10A0}'..='\u{10C5}' => char::from_u32(u32::from(character) + 0x30).unwrap_or(character),
        _ if within(character, &WITHOUT_LOWERCASE) => character,
        _ => single(character.to_lowercase()).unwrap_or(character),
    }
}

fn within(character: char, ranges: &[(char, char)]) -> bool {
    character >= FIRST_SUPPLEMENTARY
        || ranges
            .iter()
            .any(|&(first, last)| (first..=last).contains(&character))
}

fn single(mut characters: impl ExactSizeIterator<Item = char>) -> Option<char> {
    if characters.len() == 1 {
        characters.next()
    } else {
        None
    }
}
