//! Finds the words of Thai, Lao, Khmer and Burmese, which are written
//! without spaces between them.

/// Longer pieces without any other place to break are cut before they are
/// searched.
#[cfg(feature = "word-breaks")]
const MAX_PIECE: usize = 6000;

/// Whether a character belongs to a script without spaces between words.
fn is_complex(c: char) -> bool {
    matches!(c,
        '\u{e01}'..='\u{e3a}' | '\u{e40}'..='\u{e4e}'
        | '\u{e81}'..='\u{ece}' | '\u{edc}'..='\u{edf}'
        | '\u{1000}'..='\u{103f}' | '\u{1050}'..='\u{108f}' | '\u{109a}'..='\u{109f}'
        | '\u{1780}'..='\u{17d3}' | '\u{17d7}' | '\u{17dc}' | '\u{17dd}'
        | '\u{a9e0}'..='\u{a9ef}' | '\u{a9fa}'..='\u{a9fe}' | '\u{aa60}'..='\u{aa7f}')
}

/// Whether a text has writing without spaces between its words.
pub(crate) fn is_needed(text: &str) -> bool {
    cfg!(feature = "word-breaks") && text.chars().any(is_complex)
}

/// The places inside of words written together at which a line may end, in
/// order. Empty for text of other scripts.
#[cfg(feature = "word-breaks")]
pub(crate) fn breaks_in(text: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if is_complex(c) {
            let from = *start.get_or_insert(i);
            if i - from >= MAX_PIECE {
                search(text, from, i, &mut found);
                start = Some(i);
            }
        } else if let Some(from) = start.take() {
            search(text, from, i, &mut found);
        }
    }
    if let Some(from) = start {
        search(text, from, text.len(), &mut found);
    }
    found
}

#[cfg(not(feature = "word-breaks"))]
pub(crate) fn breaks_in(_: &str) -> Vec<usize> {
    Vec::new()
}

#[cfg(feature = "word-breaks")]
fn search(text: &str, from: usize, to: usize, found: &mut Vec<usize>) {
    use icu_segmenter::LineSegmenter;
    use icu_segmenter::options::LineBreakOptions;
    let Some(part) = text.get(from..to) else {
        return;
    };
    let segmenter = LineSegmenter::new_lstm(LineBreakOptions::default());
    found.extend(
        segmenter
            .segment_str(part)
            .filter(|i| {
                *i > 0
                    && *i < part.len()
                    && part.split_at_checked(*i).is_some_and(|(a, b)| {
                        !a.ends_with(is_leading) && !b.starts_with(is_trailing)
                    })
            })
            .map(|i| from + i),
    );
}

/// Whether no line begins with a character: marks and vowels that belong to
/// the letter before them, signs of repetition and the end of a sentence.
/// The models put a break before some of them.
#[cfg(feature = "word-breaks")]
fn is_trailing(c: char) -> bool {
    matches!(c,
        // Thai
        '\u{e2f}'..='\u{e3a}' | '\u{e45}'..='\u{e4e}' | '\u{e5a}' | '\u{e5b}'
        // Lao
        | '\u{eaf}'..='\u{ebc}' | '\u{ec6}'..='\u{ece}'
        // Burmese
        | '\u{102b}'..='\u{103e}' | '\u{104a}' | '\u{104b}'
        | '\u{1056}'..='\u{1059}' | '\u{105e}'..='\u{1060}'
        | '\u{1062}'..='\u{1064}' | '\u{1067}'..='\u{106d}'
        | '\u{1071}'..='\u{1074}' | '\u{1082}'..='\u{108d}' | '\u{108f}'
        | '\u{109a}'..='\u{109d}'
        // Khmer
        | '\u{17b4}'..='\u{17d7}' | '\u{17dd}')
}

/// Whether no line ends with a character: vowels written before their letter,
/// and signs that join two letters.
#[cfg(feature = "word-breaks")]
fn is_leading(c: char) -> bool {
    matches!(
        c,
        '\u{e40}'..='\u{e44}' | '\u{ec0}'..='\u{ec4}' | '\u{1039}' | '\u{17d2}'
    )
}

#[cfg(all(test, feature = "word-breaks"))]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<&str> {
        let mut from = 0;
        let mut out = Vec::new();
        for at in breaks_in(text).into_iter().chain([text.len()]) {
            out.push(&text[from..at]);
            from = at;
        }
        out
    }

    #[test]
    fn finds_the_words_of_four_scripts() {
        assert_eq!(cut("ภาษาไทย"), ["ภาษา", "ไทย"]);
        assert_eq!(cut("ພາສາລາວ"), ["ພາສາ", "ລາວ"]);
        assert!(cut("ប្រទេសកម្ពុជាមានទីតាំងស្ថិតនៅ").len() > 2);
        assert!(cut("မြန်မာဘာသာစကား").len() > 1);
        assert_eq!(cut("plain text, 漢字 and ä"), ["plain text, 漢字 and ä"]);
        // Long text, and marks without a letter.
        let long = "ภาษาไทย".repeat(2000);
        assert!(breaks_in(&long).windows(2).all(|w| w[0] < w[1]));
        assert_eq!(cut("\u{e48}\u{e48}\u{e31}").concat().chars().count(), 3);
    }
}
