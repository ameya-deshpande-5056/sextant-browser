//! Content-Security-Policy (CSP) parser and directive evaluator.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;

use crate::Origin;

/// Parsed CSP policy header.
#[derive(Debug, Clone, Default)]
pub struct CspPolicy {
    directives: HashMap<String, Vec<String>>,
}

impl CspPolicy {
    /// Parses a `Content-Security-Policy` header string.
    #[must_use]
    pub fn parse(header: &str) -> Self {
        let mut directives = HashMap::new();
        for part in header.split(';') {
            let mut tokens = part.split_whitespace();
            let Some(name) = tokens.next() else {
                continue;
            };
            let key = name.to_ascii_lowercase();
            let values: Vec<String> = tokens.map(str::to_owned).collect();
            // Per CSP spec, first occurrence of a directive wins.
            directives.entry(key).or_insert(values);
        }
        Self { directives }
    }

    fn effective_sources(&self, directive: &str) -> Option<&[String]> {
        self.directives
            .get(&directive.to_ascii_lowercase())
            .or_else(|| self.directives.get("default-src"))
            .map(Vec::as_slice)
    }

    /// Returns `true` if `resource_url` is allowed by `directive` (falling back to `default-src`).
    #[must_use]
    pub fn allows_url(&self, directive: &str, resource_url: &str, page_origin: &Origin) -> bool {
        let Some(sources) = self.effective_sources(directive) else {
            return true;
        };
        let Some(target) = Origin::parse(resource_url) else {
            return false;
        };
        for src in sources {
            let s = src.to_ascii_lowercase();
            match s.as_str() {
                "'none'" => return false,
                "'self'" if target.is_same_origin(page_origin) => return true,
                "https:" if target.scheme == "https" => return true,
                "http:" if target.scheme == "http" => return true,
                _ => {
                    if let Some(allowed) = Origin::parse(src)
                        && allowed.is_same_origin(&target)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Returns `true` if inline script/style execution is permitted for `directive`.
    #[must_use]
    pub fn allows_inline(&self, directive: &str) -> bool {
        let Some(sources) = self.effective_sources(directive) else {
            return true;
        };
        if sources.iter().any(|s| s.eq_ignore_ascii_case("'none'")) {
            return false;
        }
        sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("'unsafe-inline'"))
    }
}
