//! GitHub Actions filter syntax, not shell globs. See docs/compatibility.md.
use regex::{RegexSet, RegexSetBuilder};

#[derive(Debug, Default)]
pub(crate) enum Filter {
    #[default]
    Absent,
    Unsupported {
        key: &'static str,
        pattern: String,
    },
    Rules(Rules),
}

#[derive(Debug)]
pub(crate) struct Rules {
    pub key: &'static str,
    pub patterns: Vec<String>,
    pub ignore: bool,
    compiled: RegexSet,
}

impl Rules {
    /// Last matching rule wins for this single candidate. Ignore lists
    /// select by default and remove every matching candidate.
    pub fn select(&self, value: &str) -> (bool, Option<&str>) {
        let index = self.compiled.matches(value).iter().next_back();
        match index {
            None => (self.ignore, None),
            Some(i) => {
                let rule = self.patterns[i].as_str();
                (!self.ignore && !rule.starts_with('!'), Some(rule))
            }
        }
    }
}

impl Filter {
    pub fn compile(key: &'static str, patterns: Vec<String>) -> Result<Self, &'static str> {
        let ignore = key.ends_with("-ignore");
        let mut expressions = Vec::new();
        let mut unsupported = None;
        for pattern in &patterns {
            let negative = pattern.starts_with('!');
            if negative && ignore {
                return Err("use an inclusion list for ordered exclusions");
            }
            let body = pattern.strip_prefix('!').unwrap_or(pattern);
            if body.is_empty() || body.contains('\0') {
                return Err("empty or invalid pattern");
            }
            match translate(body)? {
                Some(expression) => expressions.push(expression),
                None => unsupported = Some(pattern.clone()),
            }
        }
        if patterns.iter().all(|p| p.starts_with('!')) {
            return Err("include at least one positive pattern");
        }
        if let Some(pattern) = unsupported {
            return Ok(Self::Unsupported { key, pattern });
        }
        let compiled = RegexSetBuilder::new(expressions)
            .dot_matches_new_line(true)
            .size_limit(2 * 1024 * 1024)
            .build()
            .map_err(|_| "filter exceeds matcher complexity limit")?;
        Ok(Self::Rules(Rules {
            key,
            patterns,
            ignore,
            compiled,
        }))
    }
}

// Only emit regex operators we construct. A globstar directory at a
// component boundary can consume zero entire directories.
fn translate(body: &str) -> Result<Option<String>, &'static str> {
    let mut out = String::from(r"\A");
    let mut chars = body.chars().peekable();
    let mut atom = false;
    let mut boundary = true;
    let mut supported = !body.contains("${{") && !body.starts_with('!');
    while let Some(ch) = chars.next() {
        let previous_atom = atom;
        atom = false;
        match ch {
            '*' if chars.next_if_eq(&'*').is_some() => {
                if chars.peek() == Some(&'*') {
                    supported = false;
                }
                if boundary && chars.next_if_eq(&'/').is_some() {
                    out.push_str("(?:.*/)?");
                    continue;
                }
                out.push_str(".*");
            }
            '*' => out.push_str("[^/]*"),
            '?' | '+' => {
                if !previous_atom {
                    return Err("expected a character or class before ? or +");
                }
                out.push(ch);
            }
            '[' => {
                let mut count = 0;
                out.push('[');
                loop {
                    let first = chars.next().ok_or("unclosed character class")?;
                    if first == ']' {
                        break;
                    }
                    if !first.is_ascii_alphanumeric() {
                        return Err("expected alphanumeric class");
                    }
                    out.push(first);
                    if chars.next_if_eq(&'-').is_some() {
                        let last = chars.next().ok_or("missing range endpoint")?;
                        if last < first
                            || !(first.is_ascii_digit() && last.is_ascii_digit()
                                || first.is_ascii_lowercase() && last.is_ascii_lowercase()
                                || first.is_ascii_uppercase() && last.is_ascii_uppercase())
                        {
                            return Err("invalid alphanumeric range");
                        }
                        out.extend(['-', last]);
                    }
                    count += 1;
                }
                if count == 0 {
                    return Err("empty character class");
                }
                out.push(']');
                atom = true;
            }
            ']' => return Err("unmatched ]"),
            _ => {
                let literal = if ch == '\\' {
                    let next = chars.next().ok_or("trailing escape")?;
                    if !"*?+[]!\\".contains(next) {
                        supported = false;
                    }
                    next
                } else {
                    ch
                };
                out.push_str(&regex::escape(&literal.to_string()));
                atom = true;
            }
        }
        boundary = ch == '/';
    }
    out.push_str(r"\z");
    Ok(supported.then_some(out))
}
