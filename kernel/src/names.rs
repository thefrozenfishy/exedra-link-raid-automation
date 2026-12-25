//! Player-name normalisation and fuzzy matching (v1 `normalize_list_name`, `is_close_name`).

/// Strip in-game colour tags like `<#0FA>`, lowercase, keep only ASCII alphanumerics.
pub fn normalize_list_name(name: &str) -> String {
    // Same as re.sub(r"<[^>]*>", "", name): a '<' only starts a tag if a '>' follows.
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            if let Some(off) = chars[i + 1..].iter().position(|&c| c == '>') {
                i += off + 2;
                continue;
            }
        }
        if chars[i].is_ascii_alphanumeric() {
            out.push(chars[i].to_ascii_lowercase());
        }
        i += 1;
    }
    out
}

/// Parse a friends/hates/community list: one name per line, names shorter than 3 dropped.
pub fn parse_name_list(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text.lines().map(normalize_list_name).filter(|n| n.len() > 2).collect();
    v.sort();
    v.dedup();
    v
}

/// v1 `is_close_name`: Levenshtein <= 1 (<= 2 for names over 7 chars) and difflib ratio >= 0.85.
pub fn is_close_name(name: &str, candidates: &[String]) -> bool {
    if name.chars().count() < 3 {
        return false;
    }
    candidates.iter().any(|cand| {
        let max_dist = if cand.chars().count() <= 7 { 1 } else { 2 };
        levenshtein(name, cand) <= max_dist && sequence_ratio(name, cand) >= 0.85
    })
}

pub fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Python `difflib.SequenceMatcher(None, a, b).ratio()` (no junk; autojunk only
/// applies to sequences of 200+ items, which names never reach).
pub fn sequence_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    2.0 * matching_chars(&a, &b, 0, a.len(), 0, b.len()) as f64 / total as f64
}

fn matching_chars(a: &[char], b: &[char], alo: usize, ahi: usize, blo: usize, bhi: usize) -> usize {
    // difflib find_longest_match: longest block, earliest in a, then earliest in b.
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    let mut j2len = vec![0usize; b.len() + 1];
    for i in alo..ahi {
        let mut new = vec![0usize; b.len() + 1];
        for j in blo..bhi {
            if a[i] == b[j] {
                let k = if j > 0 { j2len[j] } else { 0 } + 1;
                new[j + 1] = k;
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len = new;
    }
    if bestsize == 0 {
        return 0;
    }
    bestsize
        + matching_chars(a, b, alo, besti, blo, bestj)
        + matching_chars(a, b, besti + bestsize, ahi, bestj + bestsize, bhi)
}

/// v1 `normalize_1_and_0`: common OCR confusions in digit fields.
/// Also "rn" -> "m", the other way round too: Windows OCR reads either for the other
/// ("Retuming", 2026-12-25), so both sides of a comparison end up with "m" (keys that contain
/// "rn", like "return", are written "retum").
pub fn normalize_1_and_0(s: &str) -> String {
    s.replace("rn", "m")
        .chars()
        .map(|c| match c {
            'i' | 'I' | 'l' | ']' | '[' => '1',
            'O' | 'o' => '0',
            c => c,
        })
        .collect()
}
