//! Texts whose word diff is costly.

/// `count` one-letter words, from a fixed linear congruential sequence: they read as random, but every run is the
/// same.
pub fn random_words(count: usize) -> Vec<String> {
    let mut state: u32 = 1;
    (0..count)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let letter = u8::try_from((state >> 16) % 26).unwrap_or(0);
            char::from(b'a' + letter).to_string()
        })
        .collect()
}

/// The words, and the same words with the last `reversed` of them in reverse order.
pub fn reordered_pair(words: &[String], reversed: usize) -> (String, String) {
    let (kept, tail) = words.split_at(words.len() - reversed);
    let after: Vec<&str> = kept.iter().chain(tail.iter().rev()).map(String::as_str).collect();
    (words.join(" "), after.join(" "))
}
