//! What can go wrong, said so that a person or an AI agent can put it right.

use std::fmt;

/// One thing that is wrong with the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The line in the Mermaid text, counted from 1. Zero if not known.
    pub line: usize,
    /// The column in that line, counted from 1 in characters. Zero if not known.
    pub column: usize,
    /// Where the value is in JSON input, as a JSON Pointer such as
    /// `/nodes/3/shape`. Empty for Mermaid text.
    pub path: String,
    /// What is wrong.
    pub message: String,
    /// How to put it right, if Iteru can tell.
    pub hint: Option<String>,
}

impl Problem {
    /// A problem at a place in Mermaid text.
    pub fn at(line: usize, column: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            path: String::new(),
            message: message.into(),
            hint: None,
        }
    }

    /// A problem at a place in JSON.
    pub fn at_path(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            line: 0,
            column: 0,
            path: path.into(),
            message: message.into(),
            hint: None,
        }
    }

    /// A problem with no place.
    pub fn general(message: impl Into<String>) -> Self {
        Self::at(0, 0, message)
    }

    /// Adds how to put it right.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Adds a hint if there is one.
    #[must_use]
    pub fn hint_opt(mut self, hint: Option<String>) -> Self {
        self.hint = hint;
        self
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}, column {}: ", self.line, self.column)?;
        } else if !self.path.is_empty() {
            write!(f, "{}: ", self.path)?;
        }
        f.write_str(&self.message)?;
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

/// Why Iteru could not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The input is not a diagram Iteru can read.
    Input(Vec<Problem>),
    /// A limit was reached. The text names the limit and its value.
    Limit(String),
    /// The picture could not be written.
    Output(String),
}

impl Error {
    /// An input error with a single problem.
    pub fn input(p: Problem) -> Self {
        Self::Input(vec![p])
    }

    /// A limit that was reached.
    pub fn limit(what: &str, max: impl fmt::Display) -> Self {
        Self::Limit(format!("{what} is limited to {max}"))
    }

    /// The problems, if this is an input error.
    pub fn problems(&self) -> &[Problem] {
        match self {
            Self::Input(p) => p,
            _ => &[],
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(problems) => {
                for (i, p) in problems.iter().enumerate() {
                    if i > 0 {
                        f.write_str("\n")?;
                    }
                    write!(f, "{p}")?;
                }
                Ok(())
            }
            Self::Limit(m) => write!(f, "limit reached: {m}"),
            Self::Output(m) => write!(f, "cannot write the picture: {m}"),
        }
    }
}

impl std::error::Error for Error {}

/// The result of an Iteru operation.
pub type Result<T> = std::result::Result<T, Error>;

/// The closest of `candidates` to `word`, if one is close enough to be meant.
pub fn suggest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    closest(word, candidates).map(|c| format!("did you mean \"{c}\"?"))
}

/// The name that is close enough to `word` to be meant.
pub fn closest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word_l = word.to_lowercase();
    if word_l.chars().count() > 64 {
        return None;
    }
    let len = word_l.chars().count();
    let allowed = len.div_ceil(3).max(1);
    let mut best: Option<(usize, &str)> = None;
    for c in candidates {
        // A name whose length alone is too far off cannot be close enough.
        if c.len() > 4 * (len + allowed) || c.chars().count().abs_diff(len) > allowed {
            continue;
        }
        let d = distance(&word_l, &c.to_lowercase());
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    let (d, c) = best?;
    (d <= allowed).then_some(c)
}

/// The edit distance of two short words.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().take(64).collect();
    let b: Vec<char> = b.chars().take(64).collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_close_words() {
        assert_eq!(
            suggest("flowchrat", ["flowchart", "sequenceDiagram"]),
            Some("did you mean \"flowchart\"?".into())
        );
        assert_eq!(suggest("zzz", ["flowchart"]), None);
    }
}
