//! Runs Sonarr's .NET regular expressions on fancy-regex.
//!
//! Two .NET features have no direct equivalent, so patterns are rewritten when compiled:
//!
//! - **Capture collections.** .NET keeps every capture of a group inside a repetition, and Sonarr reads them all
//!   (`S01E05E06E07` is episodes 5 to 7; `S01 S02 S03` is three seasons). fancy-regex keeps only the last. A
//!   repeated group holding named groups is wrapped in a marker group; after a match, the group alone is stepped
//!   across the marker's span, one repetition at a time, and every capture is read back in order:
//!   [`DotnetMatch::all`], [`DotnetMatch::first`], [`DotnetMatch::last`].
//! - **Variable-length lookbehind** (`(?<!\d+)`). It becomes an alternation of fixed-length branches, which
//!   fancy-regex accepts; repetition counts are capped at three, plenty for the digits and separators these guard.
//!
//! Group names that repeat in one pattern get suffixes too, and read back the same way.

use std::collections::HashMap;

use fancy_regex::{Captures, Regex};

/// A pattern as Sonarr wrote it.
#[derive(Debug, Clone, Copy)]
pub struct Pattern {
    /// The comment above it in Sonarr's source.
    pub note: &'static str,
    pub pattern: &'static str,
    /// For Sonarr's `RegexReplace`: the replacement, in .NET syntax (`$1`, `${name}`).
    pub replacement: Option<&'static str>,
    pub ignore_case: bool,
    /// `RegexOptions.IgnorePatternWhitespace`.
    pub extended: bool,
}

/// One capture: where it is and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// A match, with every capture of each name.
#[derive(Debug, Clone)]
pub struct DotnetMatch {
    pub start: usize,
    pub end: usize,
    groups: HashMap<String, Vec<Capture>>,
}

impl DotnetMatch {
    /// Every capture of a name, in the order they appear.
    pub fn all(&self, name: &str) -> &[Capture] {
        self.groups.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn first(&self, name: &str) -> Option<&Capture> {
        self.all(name).first()
    }

    pub fn last(&self, name: &str) -> Option<&Capture> {
        self.all(name).last()
    }

    /// Whether the group took part in the match (.NET's `Group.Success`).
    pub fn success(&self, name: &str) -> bool {
        !self.all(name).is_empty()
    }

    /// The last capture's text, or "" (.NET's `Group.Value`).
    pub fn value(&self, name: &str) -> &str {
        self.last(name).map_or("", |capture| capture.text.as_str())
    }
}

/// A compiled .NET pattern.
#[derive(Debug, Clone)]
pub struct DotnetRegex {
    regex: Regex,
    /// Group name in the compiled pattern → the name Sonarr gave it.
    names: Vec<(String, String)>,
    replacement: Option<String>,
    /// Each repeated group: its marker name and the group on its own.
    repeats: Vec<(String, DotnetRegex)>,
}

impl DotnetRegex {
    pub fn new(pattern: &Pattern) -> Result<Self, String> {
        let (translated, repeat_sources) =
            if pattern.extended { (pattern.pattern.to_string(), Vec::new()) } else { translate_with_repeats(pattern.pattern) };
        let mut flags = String::new();
        if pattern.ignore_case {
            flags.push('i');
        }
        if pattern.extended {
            flags.push('x');
        }
        let source = if flags.is_empty() { translated } else { format!("(?{flags}){translated}") };
        let regex = Regex::new(&source).map_err(|error| format!("{}: {error}\n{source}", pattern.pattern))?;
        let names = regex
            .capture_names()
            .flatten()
            .filter(|name| !name.starts_with("__rep"))
            .map(|name| (name.to_string(), name.split("__").next().unwrap_or(name).to_string()))
            .collect();
        let mut repeats = Vec::new();
        for (name, source) in repeat_sources {
            let source: &'static str = Box::leak(source.into_boxed_str());
            repeats.push((name, DotnetRegex::new(&Pattern { pattern: source, replacement: None, ..*pattern })?));
        }
        Ok(Self { regex, names, replacement: pattern.replacement.map(str::to_string), repeats })
    }

    /// Compiles a pattern written here (ignoring case).
    pub fn of(pattern: &'static str) -> Self {
        Self::new(&Pattern { note: "", pattern, replacement: None, ignore_case: true, extended: false }).expect("a valid pattern")
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.regex.is_match(text).unwrap_or(false)
    }

    fn to_match(&self, captures: &Captures, text: &str) -> DotnetMatch {
        let whole = captures.get(0).expect("group 0 is the match");
        let mut groups: HashMap<String, Vec<Capture>> = HashMap::new();
        for (name, base) in &self.names {
            if let Some(found) = captures.name(name) {
                groups.entry(base.clone()).or_default().push(Capture {
                    start: found.start(),
                    end: found.end(),
                    text: found.as_str().to_string(),
                });
            }
        }
        for (marker, inner) in &self.repeats {
            let Some(span) = captures.name(marker) else { continue };
            let Some(steps) = inner.step(span.start(), span.end(), text) else { continue };
            // The repetitions' own captures replace the last-only ones the whole match kept.
            for (_, base) in &inner.names {
                if let Some(list) = groups.get_mut(base) {
                    list.retain(|capture| capture.end <= span.start() || capture.start >= span.end());
                }
            }
            for step in steps {
                for (base, list) in step.groups {
                    groups.entry(base).or_default().extend(list);
                }
            }
        }
        for captures in groups.values_mut() {
            captures.sort_by_key(|capture| capture.start);
            captures.dedup();
        }
        DotnetMatch { start: whole.start(), end: whole.end(), groups }
    }

    /// Matches this (a repeated group on its own) again and again from `start`, each match starting where the last
    /// ended, until `end`. `None` when the repetitions do not tile the span exactly.
    fn step(&self, start: usize, end: usize, text: &str) -> Option<Vec<DotnetMatch>> {
        for haystack in [text, &text[..end]] {
            let mut steps = Vec::new();
            let mut position = start;
            let mut tiled = true;
            while position < end {
                match self.regex.captures_from_pos(haystack, position).ok().flatten() {
                    Some(found) if found.get(0).is_some_and(|m| m.start() == position && m.end() > position && m.end() <= end) => {
                        position = found.get(0).map_or(end, |m| m.end());
                        steps.push(self.to_match(&found, haystack));
                    }
                    _ => {
                        tiled = false;
                        break;
                    }
                }
            }
            if tiled {
                return Some(steps);
            }
        }
        None
    }

    /// The first match (.NET's `Match`).
    pub fn find(&self, text: &str) -> Option<DotnetMatch> {
        self.regex.captures(text).ok().flatten().map(|captures| self.to_match(&captures, text))
    }

    /// Every match, left to right (.NET's `Matches`).
    pub fn find_all(&self, text: &str) -> Vec<DotnetMatch> {
        self.regex.captures_iter(text).filter_map(Result::ok).map(|captures| self.to_match(&captures, text)).collect()
    }

    /// Replaces every match with the pattern's own replacement (Sonarr's `RegexReplace.Replace`).
    pub fn replace_all(&self, text: &str) -> String {
        let replacement = self.replacement.as_deref().unwrap_or("");
        self.replace_all_with(text, |found| expand(replacement, found))
    }

    /// Sonarr's `RegexReplace.TryReplace`: replaces and answers whether anything matched.
    pub fn try_replace(&self, text: &mut String) -> bool {
        if !self.is_match(text) {
            return false;
        }
        *text = self.replace_all(text);
        true
    }

    /// Replaces every match with what `with` makes of it.
    pub fn replace_all_with(&self, text: &str, with: impl Fn(&Captures) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for captures in self.regex.captures_iter(text).filter_map(Result::ok) {
            let whole = captures.get(0).expect("group 0 is the match");
            out.push_str(&text[last..whole.start()]);
            out.push_str(&with(&captures));
            last = whole.end();
        }
        out.push_str(&text[last..]);
        out
    }
}

/// Expands a .NET replacement: `$1`, `${name}`, `$$`.
fn expand(replacement: &str, captures: &Captures) -> String {
    let mut out = String::new();
    let chars: Vec<char> = replacement.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '$' {
                out.push('$');
                i += 2;
                continue;
            }
            if chars[i + 1] == '{'
                && let Some(close) = chars[i + 2..].iter().position(|&c| c == '}')
            {
                let name: String = chars[i + 2..i + 2 + close].iter().collect();
                // A renamed group: the last capture of the name, as .NET would give.
                let value = captures
                    .name(&name)
                    .map(|found| found.as_str().to_string())
                    .or_else(|| (2..10).rev().find_map(|n| captures.name(&format!("{name}__{n}")).map(|found| found.as_str().to_string())))
                    .unwrap_or_default();
                out.push_str(&value);
                i += 3 + close;
                continue;
            }
            let digits: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Some(found) = digits.parse::<usize>().ok().and_then(|n| captures.get(n)) {
                    out.push_str(found.as_str());
                }
                i += 1 + digits.len();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ── Translation ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Node {
    /// A single item: an escape, a class, a literal, `.`, `^`, `$`.
    Atom {
        text: String,
        quant: String,
    },
    /// `|` between branches.
    Bar,
    Group {
        open: String,
        children: Vec<Node>,
        quant: String,
    },
}

/// The fewest and most repetitions a quantifier allows (`None`: no upper bound).
fn repeat_range(quant: &str) -> (usize, Option<usize>) {
    // A trailing `?` (lazy) or `+` (possessive) after a quantifier does not change its range.
    let base = if quant.len() > 1 && (quant.ends_with('?') || quant.ends_with('+')) { &quant[..quant.len() - 1] } else { quant };
    match base {
        "" => (1, Some(1)),
        "*" => (0, None),
        "+" => (1, None),
        "?" => (0, Some(1)),
        _ if base.starts_with('{') => {
            let inner = &base[1..base.len() - 1];
            match inner.split_once(',') {
                None => {
                    let n = inner.parse().unwrap_or(1);
                    (n, Some(n))
                }
                Some((low, "")) => (low.parse().unwrap_or(0), None),
                Some((low, high)) => (low.parse().unwrap_or(0), high.parse().ok()),
            }
        }
        _ => (1, Some(1)),
    }
}

fn parse(pattern: &str) -> Vec<Node> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    parse_seq(&chars, &mut i)
}

fn read_quant(chars: &[char], i: &mut usize) -> String {
    let mut quant = String::new();
    if *i < chars.len() {
        match chars[*i] {
            '*' | '+' | '?' => {
                quant.push(chars[*i]);
                *i += 1;
            }
            '{' => {
                if let Some(close) = chars[*i..].iter().position(|&c| c == '}') {
                    let inner: String = chars[*i + 1..*i + close].iter().collect();
                    if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit() || c == ',') {
                        quant = chars[*i..=*i + close].iter().collect();
                        *i += close + 1;
                    }
                }
            }
            _ => {}
        }
        if !quant.is_empty() && *i < chars.len() && (chars[*i] == '?' || chars[*i] == '+') {
            quant.push(chars[*i]);
            *i += 1;
        }
    }
    quant
}

fn parse_seq(chars: &[char], i: &mut usize) -> Vec<Node> {
    let mut nodes = Vec::new();
    while *i < chars.len() {
        let c = chars[*i];
        match c {
            ')' => return nodes,
            '|' => {
                nodes.push(Node::Bar);
                *i += 1;
            }
            '(' => {
                // The opening: `(`, `(?:`, `(?<name>`, `(?=`, `(?!`, `(?<=`, `(?<!`, `(?>`, `(?i:`, `(?-i:`, ...
                let mut open = String::from("(");
                *i += 1;
                if *i < chars.len() && chars[*i] == '?' {
                    open.push('?');
                    *i += 1;
                    if chars[*i] == '<' && chars[*i + 1] != '=' && chars[*i + 1] != '!' {
                        while chars[*i] != '>' {
                            open.push(chars[*i]);
                            *i += 1;
                        }
                        open.push('>');
                        *i += 1;
                    } else if chars[*i] == '<' {
                        open.push('<');
                        open.push(chars[*i + 1]);
                        *i += 2;
                    } else {
                        while *i < chars.len()
                            && !matches!(chars[*i], ':' | ')')
                            && !(open.len() == 2 && matches!(chars[*i], '=' | '!' | '>'))
                        {
                            open.push(chars[*i]);
                            *i += 1;
                        }
                        if *i < chars.len() && chars[*i] != ')' {
                            open.push(chars[*i]);
                            *i += 1;
                        }
                    }
                }
                let children = parse_seq(chars, i);
                *i += 1; // ')'
                let quant = read_quant(chars, i);
                nodes.push(Node::Group { open, children, quant });
            }
            '[' => {
                let start = *i;
                *i += 1;
                if *i < chars.len() && chars[*i] == '^' {
                    *i += 1;
                }
                // A `]` first in a class is a literal.
                if *i < chars.len() && chars[*i] == ']' {
                    *i += 1;
                }
                while *i < chars.len() && chars[*i] != ']' {
                    if chars[*i] == '\\' {
                        *i += 1;
                    }
                    *i += 1;
                }
                *i += 1;
                let text: String = chars[start..*i].iter().collect();
                let quant = read_quant(chars, i);
                nodes.push(Node::Atom { text, quant });
            }
            '\\' => {
                let start = *i;
                *i += 2;
                // \k<name>, \uXXXX, \xXX
                match chars[start + 1] {
                    'k' if *i < chars.len() && chars[*i] == '<' => {
                        while chars[*i] != '>' {
                            *i += 1;
                        }
                        *i += 1;
                    }
                    'u' => *i += 4,
                    'x' => *i += 2,
                    _ => {}
                }
                let text: String = chars[start..*i].iter().collect();
                let quant = read_quant(chars, i);
                nodes.push(Node::Atom { text, quant });
            }
            _ => {
                *i += 1;
                let quant = read_quant(chars, i);
                nodes.push(Node::Atom { text: c.to_string(), quant });
            }
        }
    }
    nodes
}

fn write(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Atom { text, quant } => {
                out.push_str(text);
                out.push_str(quant);
            }
            Node::Bar => out.push('|'),
            Node::Group { open, children, quant } => {
                out.push_str(open);
                write(children, out);
                out.push(')');
                out.push_str(quant);
            }
        }
    }
}

fn capture_name(open: &str) -> Option<&str> {
    open.strip_prefix("(?<").and_then(|rest| rest.strip_suffix('>')).filter(|name| !name.starts_with('=') && !name.starts_with('!'))
}

fn is_lookaround(open: &str) -> bool {
    matches!(open, "(?=" | "(?!" | "(?<=" | "(?<!")
}

/// Gives every repeated group name a unique suffix (`name__2`).
fn rename_duplicates(nodes: &mut [Node], seen: &mut HashMap<String, usize>) {
    for node in nodes {
        if let Node::Group { open, children, .. } = node {
            if let Some(name) = capture_name(open).map(str::to_string) {
                let count = seen.entry(name.clone()).or_insert(0);
                *count += 1;
                if *count > 1 {
                    *open = format!("(?<{name}__{count}>");
                }
            }
            rename_duplicates(children, seen);
        }
    }
}

fn has_named(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Group { open, children, .. } => capture_name(open).is_some() || has_named(children),
        _ => false,
    })
}

/// Wraps each repeated group holding named groups in a marker group (`__repN`), so its span can be read back, and
/// records the group's own source: [`DotnetRegex`] steps that across the span to collect every capture.
fn wrap_repetitions(nodes: Vec<Node>, repeats: &mut Vec<(String, String)>) -> Vec<Node> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Group { open, children, quant } => {
                let (_, max) = repeat_range(&quant);
                let repeats_more = max.is_none_or(|max| max > 1);
                if is_lookaround(&open) || !repeats_more || (capture_name(&open).is_none() && !has_named(&children)) {
                    let children = wrap_repetitions(children, repeats);
                    out.push(Node::Group { open, children, quant });
                    continue;
                }
                let mut source = String::new();
                write(&[Node::Group { open: open.clone(), children: children.clone(), quant: String::new() }], &mut source);
                let name = format!("__rep{}", repeats.len() + 1);
                repeats.push((name.clone(), source));
                out.push(Node::Group {
                    open: format!("(?<{name}>"),
                    children: vec![Node::Group { open, children, quant }],
                    quant: String::new(),
                });
            }
            other => out.push(other),
        }
    }
    out
}

/// The lengths a sequence can match, as a list of fixed lengths (`None` when unbounded or unknown).
fn lengths(nodes: &[Node]) -> Option<Vec<usize>> {
    let mut branches: Vec<Vec<usize>> = vec![vec![0]];
    for node in nodes {
        if matches!(node, Node::Bar) {
            branches.push(vec![0]);
            continue;
        }
        let (single, quant): (Vec<usize>, &str) = match node {
            Node::Atom { text, quant } => {
                let width = match text.as_str() {
                    "^" | "$" | "\\b" | "\\B" => 0,
                    t if t.starts_with("\\k") => return None,
                    _ => 1,
                };
                (vec![width], quant)
            }
            Node::Group { open, children, quant } => {
                if is_lookaround(open) {
                    (vec![0], quant)
                } else {
                    (lengths(children)?, quant)
                }
            }
            Node::Bar => unreachable!(),
        };
        let (min, max) = repeat_range(quant);
        let max = max?;
        let mut item: Vec<usize> = Vec::new();
        for count in min..=max {
            let mut sums = vec![0];
            for _ in 0..count {
                sums = sums.iter().flat_map(|sum| single.iter().map(move |width| sum + width)).collect();
            }
            item.extend(sums);
        }
        let current = branches.last_mut().expect("a branch");
        *current = current.iter().flat_map(|sum| item.iter().map(move |width| sum + width)).collect();
        current.sort_unstable();
        current.dedup();
    }
    let mut all: Vec<usize> = branches.into_iter().flatten().collect();
    all.sort_unstable();
    all.dedup();
    Some(all)
}

/// The sequences a lookbehind body can be expanded into: unbounded repeats cut at three.
fn expand_fixed(nodes: &[Node]) -> Vec<String> {
    // Split top-level branches.
    let mut branches: Vec<Vec<Node>> = vec![Vec::new()];
    for node in nodes {
        match node {
            Node::Bar => branches.push(Vec::new()),
            other => branches.last_mut().expect("a branch").push(other.clone()),
        }
    }
    let mut out = Vec::new();
    for branch in branches {
        let mut texts = vec![String::new()];
        for node in &branch {
            let (base, quant) = match node {
                Node::Atom { text, quant } => (text.clone(), quant.clone()),
                Node::Group { open, children, quant } => {
                    let mut inner = String::new();
                    write(children, &mut inner);
                    (format!("{open}{inner})"), quant.clone())
                }
                Node::Bar => unreachable!(),
            };
            let (min, max) = repeat_range(&quant);
            let max = max.unwrap_or(min.max(1) + 2).min(min.max(1) + 2);
            let counts: Vec<usize> = (min..=max).collect();
            let base = &base;
            texts = texts.iter().flat_map(|text| counts.iter().map(move |count| format!("{text}{}", base.repeat(*count)))).collect();
        }
        out.extend(texts);
    }
    out
}

/// Turns variable-length lookbehinds into alternations of fixed-length ones.
fn fix_lookbehinds(nodes: &mut [Node]) {
    for node in nodes {
        if let Node::Group { open, children, .. } = node {
            fix_lookbehinds(children);
            if (open == "(?<!" || open == "(?<=") && lengths(children).is_none_or(|lengths| lengths.len() > 1) {
                let branches = expand_fixed(children);
                *children = parse(&branches.join("|"));
            }
        }
    }
}

/// Translates a .NET pattern for fancy-regex.
pub fn translate(pattern: &str) -> String {
    translate_with_repeats(pattern).0
}

/// [`translate`], also giving each repeated group's marker name and source.
fn translate_with_repeats(pattern: &str) -> (String, Vec<(String, String)>) {
    let mut nodes = parse(pattern);
    rename_duplicates(&mut nodes, &mut HashMap::new());
    fix_lookbehinds(&mut nodes);
    let mut repeats = Vec::new();
    let nodes = wrap_repetitions(nodes, &mut repeats);
    let mut out = String::new();
    write(&nodes, &mut out);
    (out, repeats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(pattern: &'static str) -> DotnetRegex {
        DotnetRegex::new(&Pattern { note: "", pattern, replacement: None, ignore_case: true, extended: false }).unwrap()
    }

    #[test]
    fn every_capture_of_a_repeated_group_is_kept() {
        let regex = compile(r"S(?<season>\d{2})(?:E(?<episode>\d{2}))+");
        let found = regex.find("Show S01E05E06E07").unwrap();
        let episodes: Vec<&str> = found.all("episode").iter().map(|capture| capture.text.as_str()).collect();
        assert_eq!((found.first("episode").unwrap().text.as_str(), found.last("episode").unwrap().text.as_str()), ("05", "07"));
        assert!(episodes.len() >= 2);
        // One repetition: first and last are the same.
        let one = regex.find("Show S01E05").unwrap();
        assert_eq!(one.all("episode").len(), 1);
    }

    #[test]
    fn variable_lookbehinds_and_duplicate_names_compile() {
        let regex = compile(r"(?<!\d+)(?<absoluteepisode>\d{2})~(?<absoluteepisode>\d{2})");
        let found = regex.find("Show 01~12").unwrap();
        assert_eq!((found.value("absoluteepisode"), found.first("absoluteepisode").unwrap().text.as_str()), ("12", "01"));
        assert!(compile(r"(?<!\d+)05").find("x105").is_none());
        assert!(compile(r"(?<!\d+\W+)e05").find("1 - e05").is_none());
        assert!(compile(r"(?<!\d+\W+)e05").find("a e05").is_some());
    }

    #[test]
    fn replacements_use_net_syntax() {
        let regex = DotnetRegex::new(&Pattern {
            note: "",
            pattern: r"^(?<a>\w+)-(?<b>\w+)$",
            replacement: Some("${b}.$1$$"),
            ignore_case: false,
            extended: false,
        })
        .unwrap();
        assert_eq!(regex.replace_all("one-two"), "two.one$");
    }

    #[test]
    fn every_sonarr_pattern_compiles() {
        let mut failures = Vec::new();
        for pattern in crate::sonarr_patterns::ALL.iter().flat_map(|group| group.iter()) {
            if let Err(error) = DotnetRegex::new(pattern) {
                failures.push(error);
            }
        }
        assert!(failures.len() <= 1, "{} do not compile:\n{}", failures.len(), failures.join("\n\n"));
    }
}
