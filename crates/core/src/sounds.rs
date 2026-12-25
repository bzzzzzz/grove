//! Words compared across the Latin and Cyrillic letters: `ola` is in `Оладьи`, and `виола` is `Viola`.

/// What stands for each letter or run of letters, the first that fits. Latin spellings of one Cyrillic letter differ
/// (`й` is `y`, `j` or `i`), so both sides are brought to one rough spelling. A letter that isn't here stays.
const SPELLINGS: &[(&str, &str)] = &[
    ("shch", "sh"),
    ("sch", "sh"),
    ("ch", "ch"),
    ("ck", "k"),
    ("kh", "h"),
    ("ph", "f"),
    ("tz", "ts"),
    ("c", "k"),
    ("q", "k"),
    ("w", "v"),
    ("x", "ks"),
    ("y", "i"),
    ("j", "i"),
    // Before a vowel these two are heard: `платье` is `platye`.
    ("ье", "ie"),
    ("ьё", "ie"),
    ("ьи", "i"),
    ("ьо", "io"),
    ("ъе", "ie"),
    ("ъё", "ie"),
    ("ь", ""),
    ("ъ", ""),
    ("а", "a"),
    ("б", "b"),
    ("в", "v"),
    ("г", "g"),
    ("ґ", "g"),
    ("д", "d"),
    ("е", "e"),
    ("ё", "e"),
    ("є", "ie"),
    ("ж", "zh"),
    ("з", "z"),
    ("и", "i"),
    ("і", "i"),
    ("ї", "i"),
    ("й", "i"),
    ("к", "k"),
    ("л", "l"),
    ("м", "m"),
    ("н", "n"),
    ("о", "o"),
    ("п", "p"),
    ("р", "r"),
    ("с", "s"),
    ("т", "t"),
    ("у", "u"),
    ("ў", "u"),
    ("ф", "f"),
    ("х", "h"),
    ("цц", "ts"),
    ("ц", "ts"),
    ("ч", "ch"),
    ("ш", "sh"),
    ("щ", "sh"),
    ("ы", "i"),
    ("э", "e"),
    ("ю", "iu"),
    ("я", "ia"),
];

/// Whether a word has a Cyrillic letter.
pub(crate) fn is_cyrillic(word: &str) -> bool {
    word.chars().any(|c| ('\u{400}'..='\u{52F}').contains(&c))
}

/// The rough Latin spelling of a folded word, with a doubled letter written once. Only for comparing words of
/// different letters: in one alphabet it would mix up words that differ.
pub(crate) fn rough(word: &str) -> String {
    let mut spelled = String::with_capacity(word.len());
    let mut rest = word;
    while let Some(first) = rest.chars().next() {
        let fitting = SPELLINGS
            .iter()
            .find_map(|(from, to)| rest.strip_prefix(from).map(|after| (*to, after)));
        let (piece, after) = fitting.unwrap_or_else(|| rest.split_at(first.len_utf8()));
        for c in piece.chars() {
            if c.is_numeric() || !spelled.ends_with(c) {
                spelled.push(c);
            }
        }
        rest = after;
    }
    spelled
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    #[gtest]
    fn the_usual_latin_spellings_of_a_word_are_one() {
        for (cyrillic, latin) in [
            ("оладьи", &["oladi", "oladyi", "oladji"][..]),
            ("платье", &["platye", "platie"]),
            ("борщ", &["borsch", "borshch", "borsh"]),
            ("хлеб", &["hleb", "khleb"]),
            ("мария", &["maria", "mariya"]),
            ("дмитрий", &["dmitry", "dmitri", "dmitriy"]),
            ("пицца", &["pitsa", "pitssa"]),
            ("алекс", &["alex", "aleks"]),
            ("тёплый", &["teply", "teplyj"]),
        ] {
            for spelling in latin {
                expect_eq!(rough(spelling), rough(cyrillic), "{spelling} and {cyrillic}");
            }
        }
    }

    #[gtest]
    fn numbers_and_other_letters_stay() {
        expect_eq!(rough("1100"), "1100");
        expect_eq!(rough("日本"), "日本");
    }
}
