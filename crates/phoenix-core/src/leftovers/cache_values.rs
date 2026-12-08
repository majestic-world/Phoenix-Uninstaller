use super::{Confidence, Leftover, LeftoverKind, Location, Reason, Scan};
use crate::inventory::is_shared_folder;
use crate::{paths, registry, registry_cache};

impl Scan<'_> {
    pub(super) fn cache_values(&self, found: &mut Vec<Leftover>) {
        let owned: Vec<_> = self
            .snapshot
            .install_location
            .iter()
            .chain(&self.owned_related)
            .filter(|folder| !is_shared_folder(folder, self.env))
            .map(|folder| paths::normalize(folder))
            .collect();
        let display = self.snapshot.name.to_lowercase();
        let product = installer_product(&display);
        let distinct_product = product_words(product).next().is_some()
            && !self
                .other_names
                .iter()
                .any(|other| product_words(other).eq(product_words(&self.names.product)));
        let downloads = paths::normalize(&self.env.folders.downloads);

        for key in registry_cache::locations(self.env) {
            let Some(opened) = registry::open(&key) else {
                continue;
            };
            let Ok(values) = opened.values() else {
                continue;
            };
            for (name, _) in values {
                let Some(exe) = registry_cache::executable(&key, &name, &self.env.software_roots)
                else {
                    continue;
                };
                let path = paths::normalize(&exe);
                let Some((parent, filename)) = path.rsplit_once('\\') else {
                    continue;
                };
                let confidence = if owned.iter().any(|folder| paths::is_within(parent, folder)) {
                    Confidence::High
                } else if distinct_product
                    && parent == downloads
                    && is_product_installer(filename, product)
                {
                    Confidence::Low
                } else {
                    continue;
                };
                found.push(self.leftover(
                    LeftoverKind::Registry,
                    Location::RegistryValue {
                        key: key.clone(),
                        name,
                    },
                    confidence,
                    Reason::ExecutableReference,
                ));
            }
        }
    }
}

fn product_words(name: &str) -> impl Iterator<Item = &str> {
    name.split([' ', '-', '_']).filter(|word| !word.is_empty())
}

/// Unlike a fuzzy folder match, an installer match must retain edition names
/// (including parenthesized ones). Only trailing release metadata is optional.
fn installer_product(display: &str) -> &str {
    let mut product = display.trim();
    while let Some((prefix, tag)) = product.rsplit_once(char::is_whitespace) {
        let tag = tag
            .strip_prefix('(')
            .and_then(|tag| tag.strip_suffix(')'))
            .or_else(|| tag.strip_prefix('[').and_then(|tag| tag.strip_suffix(']')))
            .unwrap_or(tag);
        if !is_version(tag) && !is_architecture(tag) {
            break;
        }
        product = prefix.trim_end();
    }
    product
}

/// A downloaded installer must name the whole product, followed by `setup` or
/// `installer` and at most a numeric version and an architecture, in that order.
/// The version need not be current: Windows can retain an earlier installer.
fn is_product_installer(filename: &str, product: &str) -> bool {
    let Some(stem) = filename.strip_suffix(".exe") else {
        return false;
    };
    let mut words = stem.split([' ', '-', '_']);
    if !product_words(product).all(|word| words.next() == Some(word))
        || !matches!(words.next(), Some("setup" | "installer"))
    {
        return false;
    }
    let mut suffix = words.next();
    if suffix.is_some_and(is_version) {
        suffix = words.next();
    }
    if suffix.is_some_and(is_architecture) {
        suffix = words.next();
    }
    suffix.is_none()
}

fn is_architecture(word: &str) -> bool {
    matches!(word, "x86" | "x64" | "amd64" | "arm64")
}

fn is_version(word: &str) -> bool {
    let mut parts = word.strip_prefix('v').unwrap_or(word).split('.');
    parts
        .by_ref()
        .take(4)
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        && parts.next().is_none()
}
