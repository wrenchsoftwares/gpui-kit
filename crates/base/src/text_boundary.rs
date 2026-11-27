use std::ops::Range;

#[derive(Clone, Copy)]
enum CharacterKind {
    Word,
    Whitespace,
    Newline,
    Other,
}

impl From<char> for CharacterKind {
    fn from(character: char) -> Self {
        if character == '_'
            || character.is_ascii_alphanumeric()
            || matches!(
                character,
                '\u{00C0}'..='\u{024F}'  // Latin
                    | '\u{0300}'..='\u{036F}' // combining marks
                    | '\u{0400}'..='\u{04FF}' // Cyrillic
                    | '\u{0590}'..='\u{05FF}' // Hebrew
                    | '\u{0600}'..='\u{06FF}' // Arabic
                    | '\u{0700}'..='\u{074F}' // Syriac
                    | '\u{0750}'..='\u{077F}' // Arabic supplement
                    | '\u{0780}'..='\u{07BF}' // Thaana
                    | '\u{08A0}'..='\u{08FF}' // Arabic extended-A
                    | '\u{1E00}'..='\u{1EFF}' // Vietnamese
                    | '\u{FB1D}'..='\u{FDFF}' // Arabic presentation forms
                    | '\u{FE70}'..='\u{FEFF}' // Arabic presentation forms-B
            )
        {
            Self::Word
        } else if matches!(character, '\n' | '\r') {
            Self::Newline
        } else if character.is_whitespace() {
            Self::Whitespace
        } else {
            Self::Other
        }
    }
}

pub(crate) fn word_range_from_chars(
    offset: usize,
    character: char,
    previous: impl Iterator<Item = char>,
    following: impl Iterator<Item = char>,
) -> Range<usize> {
    let kind = CharacterKind::from(character);
    let connects = |next| {
        matches!(
            (kind, CharacterKind::from(next)),
            (CharacterKind::Word, CharacterKind::Word)
                | (CharacterKind::Whitespace, CharacterKind::Whitespace)
        )
    };
    let start = previous
        .take(128)
        .take_while(|character| connects(*character))
        .fold(offset, |offset, character| offset - character.len_utf8());
    let end = following
        .take(128)
        .take_while(|character| connects(*character))
        .fold(offset + character.len_utf8(), |offset, character| {
            offset + character.len_utf8()
        });
    start..end
}

pub(crate) fn word_range_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let mut offset = clip_offset_left(text, offset);
    if offset == text.len() {
        // Click at the line end: select the word before it (the trailing
        // Latin/number run of an RTL line ends here).
        offset = text[..offset]
            .chars()
            .next_back()
            .map_or(0, |char| offset - char.len_utf8());
    }
    let character = text[offset..].chars().next()?;
    let end = offset + character.len_utf8();
    Some(word_range_from_chars(
        offset,
        character,
        text[..offset].chars().rev(),
        text[end..].chars(),
    ))
}

pub(crate) fn line_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clip_offset_left(text, offset);
    let start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[offset..]
        .find('\n')
        .map_or(text.len(), |newline| offset + newline);
    start..end
}

fn clip_offset_left(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_selects_a_whole_arabic_word() {
        let text = "تجربة اللغة";
        // "تجربة" occupies bytes 0..10, the space is at 10, "اللغة" at 11..21.
        assert_eq!(word_range_at(text, 4), Some(0..10));
        assert_eq!(word_range_at(text, 14), Some(11..21));
    }

    #[test]
    fn double_click_still_selects_latin_words() {
        assert_eq!(word_range_at("hello world", 2), Some(0..5));
        assert_eq!(word_range_at("hello world", 8), Some(6..11));
    }

    #[test]
    fn double_click_selects_latin_word_inside_rtl_text() {
        // "تجربة العربية english": the Latin word starts at byte 26.
        let text = "تجربة العربية english";
        assert_eq!(word_range_at(text, 28), Some(26..33));
        assert_eq!(word_range_at(text, 13), Some(11..25));
        // Clicking past the last glyph must still select "english".
        assert_eq!(word_range_at(text, text.len()), Some(26..33));
    }
}
