//! Name matching between leftovers and a program, modeled on BCU's heuristics.

/// Lowercase product and publisher names with version, architecture and
/// company-suffix noise removed.
pub(crate) struct ProductNames {
    pub(crate) product: String,
    pub(crate) publisher: Option<String>,
}

impl ProductNames {
    pub(crate) fn new(display_name: &str, publisher: Option<&str>) -> Self {
        Self {
            product: trim_display_name(display_name),
            publisher: publisher.map(trim_publisher).filter(|p| !p.is_empty()),
        }
    }
}

/// How well an item name matches the product name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameMatch {
    /// Same name, or one edit away.
    Exact,
    /// Contains or is contained in the product name, or close to it.
    Similar,
}

/// Normalizes an item (folder, key or file stem) name for comparison.
pub(crate) fn normalize_item(name: &str) -> String {
    collapse(&name.replace('_', " ").to_lowercase())
}

pub(crate) fn match_name(names: &ProductNames, item: &str) -> Option<NameMatch> {
    let product = names.product.as_str();
    let item = normalize_item(item);
    // Short names match too much by accident.
    if product.chars().count().min(item.chars().count()) <= 4 {
        return None;
    }
    let distance = strsim::levenshtein(product, &item);
    if distance <= 1 {
        return Some(NameMatch::Exact);
    }
    if let Some(publisher) = names
        .publisher
        .as_deref()
        .filter(|p| p.chars().count() > 4 && product.contains(*p))
    {
        let without_publisher = collapse(&product.replace(publisher, ""));
        if without_publisher.chars().count() <= 4 {
            // "Adobe AIR" must not claim the "Adobe" folder.
            return None;
        }
        if strsim::levenshtein(&without_publisher, &item) <= 1 {
            return Some(NameMatch::Exact);
        }
    }
    if product.contains(item.as_str()) || item.contains(product) {
        return Some(NameMatch::Similar);
    }
    let shortest = product.chars().count().min(item.chars().count());
    (distance < shortest / 3).then_some(NameMatch::Similar)
}

/// Whether the item is named after the publisher rather than the product.
pub(crate) fn is_publisher_name(names: &ProductNames, item: &str) -> bool {
    let item = normalize_item(item);
    names
        .publisher
        .as_deref()
        .is_some_and(|publisher| publisher != names.product && publisher.contains(item.as_str()))
}

fn trim_display_name(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    let mut depth = 0usize;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => text.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = text
        .split_whitespace()
        .filter(|word| !is_version(word) && !is_architecture(word))
        .collect();
    normalize_item(&words.join(" "))
}

fn trim_publisher(publisher: &str) -> String {
    const SUFFIXES: [&str; 9] = [
        "inc",
        "llc",
        "ltd",
        "limited",
        "corporation",
        "corp",
        "gmbh",
        "co",
        "s.a",
    ];
    let cleaned = publisher.to_lowercase().replace([',', '.'], " ");
    let words: Vec<&str> = cleaned
        .split_whitespace()
        .filter(|word| !SUFFIXES.contains(word))
        .collect();
    words.join(" ")
}

fn is_version(word: &str) -> bool {
    let digits = word.strip_prefix(['v', 'V']).unwrap_or(word);
    !digits.is_empty()
        && digits.chars().next().is_some_and(|c| c.is_ascii_digit())
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+')
}

fn is_architecture(word: &str) -> bool {
    ["x64", "x86", "64-bit", "32-bit", "amd64", "arm64"].contains(&word.to_lowercase().as_str())
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
