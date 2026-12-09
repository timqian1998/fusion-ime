/// If needed, replace the head with an ellipsis and return the new text and width.
/// `grapheme_breaks` supplies the interior grapheme boundaries as increasing UTF-16 offsets.
pub(crate) fn ellipsize_head(
    text: &[u16],
    width: i32,
    available: i32,
    grapheme_breaks: impl FnOnce(&[u16]) -> Vec<usize>,
    mut measure: impl FnMut(&[u16]) -> i32,
) -> Option<(Vec<u16>, i32)> {
    if width <= available {
        return None;
    }

    let mut display = vec![0x2026];
    let mut fitted_width = measure(&display);
    if fitted_width > available {
        return Some((Vec::new(), 0));
    }

    let breaks = grapheme_breaks(text);
    // Search for the earliest fitting cut. The last slot represents the ellipsis alone.
    let (mut low, mut high) = (0, breaks.len());
    while low < high {
        let middle = low + (high - low) / 2;
        display.truncate(1);
        display.extend_from_slice(&text[breaks[middle]..]);
        let width = measure(&display);
        if width <= available {
            high = middle;
            fitted_width = width;
        } else {
            low = middle + 1;
        }
    }
    display.truncate(1);
    if let Some(&cut) = breaks.get(low) {
        display.extend_from_slice(&text[cut..]);
    }
    Some((display, fitted_width))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn truncate(text: &str, available: i32, breaks: Vec<usize>) -> String {
        let text: Vec<_> = text.encode_utf16().collect();
        let (display, width) = ellipsize_head(
            &text,
            text.len() as i32,
            available,
            |_| breaks,
            |text| text.len() as i32,
        )
        .unwrap();
        assert_eq!(width, display.len() as i32);
        String::from_utf16(&display).unwrap()
    }

    #[test]
    fn short_reading_keeps_its_text_without_remeasuring() {
        let text: Vec<_> = "zhong guo".encode_utf16().collect();
        assert_eq!(
            ellipsize_head(&text, 9, 9, |_| unreachable!(), |_| unreachable!()),
            None
        );
    }

    #[test]
    fn long_reading_keeps_the_latest_syllables() {
        let text = "ni hao zhong guo";
        assert_eq!(truncate(text, 10, (1..text.len()).collect()), "…zhong guo");
    }

    #[test]
    fn mixed_reading_keeps_surrogate_pairs_and_combining_marks_whole() {
        let text = "中Ab😀か\u{3099}語";
        let breaks = vec![1, 2, 3, 5, 7];
        assert_eq!(truncate(text, 7, breaks.clone()), "…b😀か\u{3099}語");
        assert_eq!(truncate(text, 5, breaks.clone()), "…か\u{3099}語");
        assert_eq!(truncate(text, 3, breaks), "…語");
    }

    #[test]
    fn very_narrow_reading_uses_only_the_ellipsis_when_it_fits() {
        assert_eq!(truncate("か\u{3099}", 1, vec![]), "…");
        assert_eq!(truncate("か\u{3099}", 0, vec![]), "");
    }

    #[test]
    fn long_reading_uses_logarithmically_many_measurements() {
        let text = [u16::from(b'a'); 128];
        let mut measurements = 0;
        let (_, width) = ellipsize_head(
            &text,
            128,
            25,
            |text| (1..text.len()).collect(),
            |text| {
                measurements += 1;
                text.len() as i32
            },
        )
        .unwrap();
        assert_eq!(width, 25);
        assert!(measurements <= 8);
    }
}
