//! The scan that finds what `planner.js`, the templates and the code behind the templates compare,
//! choose, order or calculate ([`super`]).
//!
//! A source becomes tokens, so a comment or the content of a string is never taken for code. A
//! token that compares, chooses or calculates (a **mark**) is reported with the whole expression
//! around it, written again from its tokens: the line, the indentation and the line breaks do not
//! count. An expression inside another one that is reported is part of it, and is not reported twice.

use std::collections::BTreeMap;
use std::ops::Range;

/// The two grammars read. A template is read as Rust, tag by tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grammar {
    Script,
    Rust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    /// A string, a character or a template literal of the script, with its quotes.
    Text,
    /// A regular expression of the script.
    Pattern,
    /// A lifetime or a label of Rust.
    Lifetime,
    Sign,
}

#[derive(Debug, Clone)]
struct Tok {
    kind: Kind,
    text: String,
    /// Whether a space comes before it: `a < b` compares, and `Vec<T>` does not.
    spaced: bool,
}

impl Tok {
    fn is(&self, sign: &str) -> bool {
        self.kind == Kind::Sign && self.text == sign
    }

    fn is_word(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text == word
    }

    fn one_of(&self, kind: Kind, texts: &[&str]) -> bool {
        self.kind == kind && texts.contains(&self.text.as_str())
    }
}

/// The signs of more than one character, the longest first.
const SCRIPT_SIGNS: [&str; 34] = [
    ">>>=", "...", "===", "!==", "**=", "<<=", ">>=", ">>>", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "<<", ">>", "**", "::",
];
const RUST_SIGNS: [&str; 20] = [
    "..=", "...", "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=", "..",
];

/// Words that no value ends with: what follows starts a new expression.
const SCRIPT_STOPS: [&str; 16] = [
    "return", "var", "let", "const", "if", "else", "for", "while", "do", "case", "throw", "of",
    "try", "finally", "switch", "function",
];
const RUST_STOPS: [&str; 19] = [
    "return", "if", "else", "let", "match", "in", "while", "for", "mut", "ref", "const", "static",
    "fn", "pub", "impl", "where", "move", "break", "use",
];
/// Words between or before two values, which start no new expression.
const WORD_SIGNS: [&str; 8] = [
    "new",
    "typeof",
    "void",
    "delete",
    "in",
    "instanceof",
    "as",
    "await",
];
/// Words with a parenthesis of their own, which is no value.
const HEADS: [&str; 6] = ["if", "for", "while", "switch", "catch", "with"];

const ASSIGNS: [&str; 6] = ["=", "+=", "-=", "*=", "/=", "%="];
const EQUALS: [&str; 4] = ["===", "!==", "==", "!="];

fn stops(grammar: Grammar) -> &'static [&'static str] {
    match grammar {
        Grammar::Script => &SCRIPT_STOPS,
        Grammar::Rust => &RUST_STOPS,
    }
}

/// Whether a value can end with `tok`.
fn ends_value(tok: &Tok, grammar: Grammar) -> bool {
    match tok.kind {
        Kind::Word => {
            let is_sign = grammar == Grammar::Script && WORD_SIGNS.contains(&tok.text.as_str());
            !is_sign && !stops(grammar).contains(&tok.text.as_str())
        }
        Kind::Number | Kind::Text | Kind::Pattern => true,
        Kind::Lifetime => false,
        Kind::Sign => {
            matches!(tok.text.as_str(), ")" | "]") || (grammar == Grammar::Rust && tok.is("?"))
        }
    }
}

const fn is_word_start(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '_' | '$')
}

const fn is_word_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '$')
}

/// The end of the text between `quote`s that starts at `i`, escapes skipped.
fn quoted_end(chars: &[char], i: usize, quote: char) -> usize {
    let mut j = i + 1;
    while j < chars.len() && chars[j] != quote {
        j += if chars[j] == '\\' { 2 } else { 1 };
    }
    (j + 1).min(chars.len())
}

/// The end of the regular expression that starts at `i`, its class `[…]` and its flags included.
fn pattern_end(chars: &[char], i: usize) -> usize {
    let mut j = i + 1;
    let mut in_class = false;
    while j < chars.len() && (in_class || chars[j] != '/') {
        match chars[j] {
            '\\' => j += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            _ => {}
        }
        j += 1;
    }
    j += 1;
    while j < chars.len() && is_word_part(chars[j]) {
        j += 1;
    }
    j.min(chars.len())
}

/// The end of the comment that starts at `i`; none when none does.
fn comment_end(chars: &[char], i: usize, grammar: Grammar) -> Option<usize> {
    let pair = |at: usize| Some((*chars.get(at)?, *chars.get(at + 1)?));
    match pair(i) {
        Some(('/', '/')) => Some(
            chars[i..]
                .iter()
                .position(|c| *c == '\n')
                .map_or(chars.len(), |length| i + length),
        ),
        Some(('/', '*')) => {
            let (mut j, mut depth) = (i + 2, 1);
            while depth > 0 {
                match pair(j) {
                    None => return Some(chars.len()),
                    Some(('*', '/')) => (j, depth) = (j + 2, depth - 1),
                    Some(('/', '*')) if grammar == Grammar::Rust => (j, depth) = (j + 2, depth + 1),
                    Some(_) => j += 1,
                }
            }
            Some(j)
        }
        _ => None,
    }
}

/// The literal that starts at `i`: its kind and its end; none when none does.
fn literal_end(
    chars: &[char],
    i: usize,
    grammar: Grammar,
    toks: &[Tok],
    after_head: bool,
) -> Option<(Kind, usize)> {
    let value_before = !after_head && toks.last().is_some_and(|tok| ends_value(tok, grammar));
    match (chars[i], grammar) {
        ('"', _) => Some((Kind::Text, quoted_end(chars, i, '"'))),
        (quote @ ('\'' | '`'), Grammar::Script) => Some((Kind::Text, quoted_end(chars, i, quote))),
        ('/', Grammar::Script) if !value_before => Some((Kind::Pattern, pattern_end(chars, i))),
        ('\'', Grammar::Rust) => {
            if chars.get(i + 1) == Some(&'\\') || chars.get(i + 2) == Some(&'\'') {
                return Some((Kind::Text, quoted_end(chars, i, '\'')));
            }
            let name = chars[i + 1..].iter().take_while(|c| is_word_part(**c));
            Some((Kind::Lifetime, i + 1 + name.count()))
        }
        ('r' | 'b', Grammar::Rust) => {
            let start = i + usize::from(chars[i] == 'b');
            if chars.get(start) == Some(&'r') {
                super::super::raw_string_end(chars, start).map(|end| (Kind::Text, end))
            } else {
                // `b"…"` and `b'…'`.
                let quote = *chars.get(start)?;
                (start > i && matches!(quote, '"' | '\''))
                    .then(|| (Kind::Text, quoted_end(chars, start, quote)))
            }
        }
        (c, _) if c.is_ascii_digit() => {
            let mut j = i + 1;
            while chars.get(j).is_some_and(|c| is_word_part(*c))
                || (chars.get(j) == Some(&'.')
                    && chars.get(j + 1).is_some_and(char::is_ascii_digit))
            {
                j += 1;
            }
            Some((Kind::Number, j))
        }
        _ => None,
    }
}

fn lex(text: &str, grammar: Grammar) -> Vec<Tok> {
    let chars: Vec<char> = text.chars().collect();
    let signs: &[&str] = match grammar {
        Grammar::Script => &SCRIPT_SIGNS,
        Grammar::Rust => &RUST_SIGNS,
    };
    let mut toks: Vec<Tok> = Vec::new();
    // Of each open parenthesis, whether it is that of an `if` or the like: a regular expression, not
    // a division, comes after it.
    let mut heads: Vec<bool> = Vec::new();
    let mut after_head = false;
    let mut spaced = false;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            (i, spaced) = (i + 1, true);
            continue;
        }
        if let Some(end) = comment_end(&chars, i, grammar) {
            (i, spaced) = (end, true);
            continue;
        }
        let (kind, end) = literal_end(&chars, i, grammar, &toks, after_head).unwrap_or_else(|| {
            if is_word_start(chars[i]) {
                let word = chars[i..].iter().take_while(|c| is_word_part(**c));
                return (Kind::Word, i + word.count());
            }
            // A shift, and not the end of two types.
            let shifts = grammar == Grammar::Rust
                && spaced
                && [['<', '<', ' '], ['>', '>', ' ']]
                    .iter()
                    .any(|sign| chars[i..].starts_with(sign));
            if shifts {
                return (Kind::Sign, i + 2);
            }
            let long = signs.iter().find(|sign| {
                let length = sign.len();
                chars.len() >= i + length && chars[i..i + length].iter().copied().eq(sign.chars())
            });
            (Kind::Sign, i + long.map_or(1, |sign| sign.len()))
        });
        let tok = Tok {
            kind,
            text: chars[i..end].iter().collect(),
            spaced,
        };
        after_head = false;
        if tok.is("(") {
            heads.push(
                toks.last()
                    .is_some_and(|tok| tok.one_of(Kind::Word, &HEADS)),
            );
        } else if tok.is(")") {
            after_head = heads.pop().unwrap_or(false);
        }
        toks.push(tok);
        (i, spaced) = (end, false);
    }
    toks
}

/// A source as tokens, with the other end of each bracket and the function each token is in.
struct Source {
    grammar: Grammar,
    toks: Vec<Tok>,
    pairs: BTreeMap<usize, usize>,
    places: Vec<String>,
}

impl Source {
    fn new(text: &str, grammar: Grammar) -> Self {
        let toks = lex(text, grammar);
        let mut pairs = BTreeMap::new();
        let mut open = Vec::new();
        for (i, tok) in toks.iter().enumerate() {
            if tok.one_of(Kind::Sign, &["(", "[", "{"]) {
                open.push(i);
            } else if tok.one_of(Kind::Sign, &[")", "]", "}"])
                && let Some(start) = open.pop()
            {
                pairs.insert(start, i);
                pairs.insert(i, start);
            }
        }
        assert!(open.is_empty(), "every bracket of the source is closed");
        let mut source = Self {
            grammar,
            places: vec![String::new(); toks.len()],
            toks,
            pairs,
        };
        source.name_the_places();
        source
    }

    fn sign(&self, at: usize, sign: &str) -> bool {
        self.toks.get(at).is_some_and(|tok| tok.is(sign))
    }

    /// Gives each token the names of the functions it is in, `outer/inner`. A function of the script
    /// without a name that handles an event is `on <event>`; any other one belongs to the function
    /// around it.
    fn name_the_places(&mut self) {
        let mut open: Vec<(usize, String)> = Vec::new();
        for i in 0..self.toks.len() {
            while open.last().is_some_and(|(end, _)| *end < i) {
                open.pop();
            }
            let names: Vec<&str> = open.iter().map(|(_, name)| name.as_str()).collect();
            self.places[i] = names.join("/");
            let Some(name) = self.function_at(i) else {
                continue;
            };
            let mut head = self.level(i..self.toks.len());
            let body = head.find(|at| self.sign(*at, "{") || self.sign(*at, ";"));
            if let Some(end) = body.and_then(|at| self.pairs.get(&at)) {
                open.push((*end, name));
            }
        }
    }

    /// The name of the function whose keyword is at `i`.
    fn function_at(&self, i: usize) -> Option<String> {
        let keyword = match self.grammar {
            Grammar::Script => "function",
            Grammar::Rust => "fn",
        };
        if !self.toks[i].is_word(keyword) {
            return None;
        }
        let next = self.toks.get(i + 1)?;
        if next.kind == Kind::Word {
            return Some(next.text.clone());
        }
        let listens = i >= 4 && self.toks[i - 4].is_word("addEventListener");
        (listens && self.toks[i - 2].kind == Kind::Text)
            .then(|| format!("on {}", self.toks[i - 2].text.trim_matches(['"', '\''])))
    }

    /// Whether an expression ends before or after `tok`, but for the signs in `through`.
    fn stops_at(&self, tok: &Tok, through: &[&str]) -> bool {
        if tok.kind == Kind::Word {
            return stops(self.grammar).contains(&tok.text.as_str());
        }
        if tok.kind != Kind::Sign || through.contains(&tok.text.as_str()) {
            return false;
        }
        let shared = [";", ",", "{", "}", "&&", "||", "=>", ":"];
        let own: &[&str] = match self.grammar {
            Grammar::Script => &["?", "??"],
            Grammar::Rust => &["|", "..", "..=", "->", "#"],
        };
        shared.contains(&tok.text.as_str())
            || own.contains(&tok.text.as_str())
            || ASSIGNS.contains(&tok.text.as_str())
    }

    /// Whether `left` and `right`, side by side, are two expressions: `if (a) b`, `else b`.
    fn apart(&self, left: usize, right: usize) -> bool {
        let starts = matches!(
            self.toks[right].kind,
            Kind::Word | Kind::Number | Kind::Text
        );
        starts
            && ends_value(&self.toks[left], self.grammar)
            && !self.toks[right].one_of(Kind::Word, &WORD_SIGNS)
            && !self.toks[left].one_of(Kind::Word, &WORD_SIGNS)
    }

    /// The whole expression around the token at `at`.
    fn around(&self, at: usize, through: &[&str]) -> Range<usize> {
        let mut start = at;
        while start > 0 {
            let before = start - 1;
            let tok = &self.toks[before];
            // `||` before a value alone is a closure.
            if self.stops_at(tok, through)
                || (tok.is("||") && !self.joins(before))
                || tok.one_of(Kind::Sign, &["(", "["])
                || self.apart(before, start)
            {
                break;
            }
            start = if tok.one_of(Kind::Sign, &[")", "]"]) {
                let open = self.pairs[&before];
                if open > 0 && self.toks[open - 1].one_of(Kind::Word, &HEADS) {
                    break;
                }
                open
            } else {
                before
            };
        }
        let mut end = at;
        loop {
            if self.toks[end].one_of(Kind::Sign, &["(", "["]) {
                end = self.pairs[&end];
            }
            let Some(tok) = self.toks.get(end + 1) else {
                break;
            };
            // What is done with each entry, or with an answer, is read by itself.
            let is_done = tok.is(".")
                && self.toks[end + 2].one_of(Kind::Word, &["forEach", "then"])
                && self.grammar == Grammar::Script;
            if self.stops_at(tok, through)
                || tok.one_of(Kind::Sign, &[")", "]"])
                || self.apart(end, end + 1)
                || is_done
            {
                break;
            }
            end += 1;
        }
        start..end + 1
    }

    /// Whether the `<` or `>` at `at` compares, and is no bracket of a type of Rust.
    fn compares(&self, at: usize) -> bool {
        self.grammar == Grammar::Script
            || (self.toks[at].spaced && self.toks.get(at + 1).is_some_and(|next| next.spaced))
    }

    /// Whether the sign at `at` stands between two values.
    fn joins(&self, at: usize) -> bool {
        at > 0 && ends_value(&self.toks[at - 1], self.grammar) && at + 1 < self.toks.len()
    }

    /// The tokens of `range` that are inside none of its brackets.
    fn level(&self, range: Range<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(range.start), |i| {
            Some(match self.pairs.get(i) {
                Some(close) if close > i => *close,
                _ => i + 1,
            })
        })
        .take_while(move |i| *i < range.end)
    }

    /// The text of `range`, written the same way whatever its layout.
    fn write(&self, range: &Range<usize>) -> String {
        let mut text = String::new();
        for i in range.clone() {
            let tok = &self.toks[i];
            if i > range.start && self.is_spaced(i) {
                text.push(' ');
            }
            text.push_str(&tok.text);
        }
        text
    }

    /// Whether [`Self::write`] puts a space before the token at `i`.
    fn is_spaced(&self, i: usize) -> bool {
        let (left, right) = (&self.toks[i - 1], &self.toks[i]);
        let is_open = |at: usize| {
            let tok = &self.toks[at];
            // `!`, `&` and a sign before a value belong to it.
            tok.is("!") || (tok.one_of(Kind::Sign, &["-", "+", "*", "&"]) && !self.joins(at))
        };
        let between = [
            "&&", "||", "??", "=>", "->", "<", ">", "<<", ">>", "<=", ">=", "+", "-", "*", "/",
            "%", "**",
        ];
        let is_between = |at: usize| {
            let tok = &self.toks[at];
            // The brackets of a type.
            let is_type = tok.one_of(Kind::Sign, &["<", ">"]) && !self.compares(at);
            !is_open(at)
                && !is_type
                && tok.kind == Kind::Sign
                && (between.contains(&tok.text.as_str())
                    || EQUALS.contains(&tok.text.as_str())
                    || ASSIGNS.contains(&tok.text.as_str())
                    || (self.grammar == Grammar::Script && tok.is("?")))
        };
        let is_name = |tok: &Tok| tok.kind != Kind::Sign;
        if left.one_of(Kind::Sign, &[",", ";", ":", "{"]) || right.is("}") {
            return true;
        }
        is_between(i - 1)
            || is_between(i)
            || (is_name(left) && is_name(right))
            || right.is("{")
            || (left.one_of(Kind::Sign, &[")", "}"]) && is_name(right))
            || (left.one_of(Kind::Word, stops(self.grammar)) && !right.is(";") && !right.is("("))
    }
}

/// An expression that compares, chooses, orders or calculates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The functions it is in, or nothing at the top of the file.
    pub place: String,
    pub text: String,
}

/// The expressions of `ranges` without those that are inside another one.
fn findings(source: &Source, mut ranges: Vec<Range<usize>>) -> Vec<Finding> {
    ranges.sort_by_key(|range| (range.start, std::cmp::Reverse(range.end)));
    let mut found = Vec::new();
    let mut last = 0;
    for range in ranges {
        if range.end <= last {
            continue;
        }
        last = range.end;
        found.push(Finding {
            place: source.places[range.start].clone(),
            text: source.write(&range),
        });
    }
    found
}

/// The methods of the script that compare a text, choose or order the entries of a list, or give the
/// place of one.
const SCRIPT_METHODS: [&str; 43] = [
    "toLowerCase",
    "toUpperCase",
    "toLocaleLowerCase",
    "toLocaleUpperCase",
    "localeCompare",
    "normalize",
    "indexOf",
    "lastIndexOf",
    "includes",
    "startsWith",
    "endsWith",
    "search",
    "test",
    "match",
    "matchAll",
    "exec",
    "replace",
    "replaceAll",
    "trim",
    "trimStart",
    "trimEnd",
    "split",
    "charAt",
    "charCodeAt",
    "codePointAt",
    "substring",
    "substr",
    "toFixed",
    "filter",
    "sort",
    "toSorted",
    "reverse",
    "toReversed",
    "slice",
    "splice",
    "find",
    "findIndex",
    "findLast",
    "some",
    "every",
    "reduce",
    "reduceRight",
    "at",
];
/// What the script calculates or reads a number or a date with.
const SCRIPT_VALUES: [&str; 9] = [
    "Math",
    "Number",
    "parseInt",
    "parseFloat",
    "BigInt",
    "Date",
    "Intl",
    "isNaN",
    "isFinite",
];
/// What an element of the page or of an answer says about the data.
const DATA: [&str; 7] = [
    "dataset",
    "value",
    "textContent",
    "innerText",
    "getAttribute",
    "defaultValue",
    "innerHTML",
];
/// What the user sees of an element.
const SHOWN: [&str; 5] = [
    "textContent",
    "innerText",
    "innerHTML",
    "outerHTML",
    "nodeValue",
];

/// The keys of the keyboard that the script compares.
const KEYS: [&str; 12] = [
    "Enter",
    "Escape",
    "Tab",
    "Backspace",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    " ",
    "Delete",
];

/// The findings of the script `text`, but those of [`is_plumbing`].
pub fn script(text: &str) -> Vec<Finding> {
    let source = Source::new(text, Grammar::Script);
    let ranges = (0..source.toks.len())
        .filter_map(|at| script_mark(&source, at))
        .filter(|range| !is_plumbing(&source, range))
        .collect();
    findings(&source, ranges)
}

/// The expression that the token at `at` marks.
fn script_mark(source: &Source, at: usize) -> Option<Range<usize>> {
    let tok = &source.toks[at];
    let around = || source.around(at, &[]);
    let before = at.checked_sub(1).map(|i| &source.toks[i]);
    let reads = |range: &Range<usize>, words: &[&str]| {
        source.toks[range.clone()]
            .iter()
            .any(|tok| tok.one_of(Kind::Word, words))
    };
    match tok.kind {
        Kind::Word => {
            let is_member = before.is_some_and(|tok| tok.one_of(Kind::Sign, &[".", "?."]));
            let is_called = source.sign(at + 1, "(")
                || (source.sign(at + 1, ".")
                    && source.toks[at + 2].one_of(Kind::Word, &["call", "apply", "bind"]));
            if is_member && is_called && SCRIPT_METHODS.contains(&tok.text.as_str()) {
                return Some(around());
            }
            if !is_member && SCRIPT_VALUES.contains(&tok.text.as_str()) {
                return Some(around());
            }
            if is_member && is_called && tok.text == "has" {
                let given = at + 1..source.pairs[&(at + 1)];
                return reads(&given, &DATA).then(around);
            }
            if is_member && SHOWN.contains(&tok.text.as_str()) {
                let writes = source.toks.get(at + 1)?.one_of(Kind::Sign, &ASSIGNS);
                return writes.then(|| source.around(at, &["=", "+=", "?", ":", "&&", "||", "??"]));
            }
            // `case "x":` of a `switch`.
            (tok.text == "case").then(|| at..source.around(at + 1, &[]).end)
        }
        Kind::Text => selects_a_value(&tok.text).then_some(at..at + 1),
        Kind::Sign => match tok.text.as_str() {
            "<" | ">" | "<=" | ">=" | "-=" | "*=" | "/=" | "%=" | "**=" => Some(around()),
            "-" | "*" | "/" | "%" | "**" if source.joins(at) => Some(around()),
            "+" | "+=" => adds(source, at).then(around),
            sign if EQUALS.contains(&sign) => {
                let is_literal = |tok: &Tok| matches!(tok.kind, Kind::Number | Kind::Text);
                let compares = is_literal(&source.toks[at - 1])
                    || is_literal(&source.toks[at + 1])
                    || (source.sign(at + 1, "-") && is_literal(&source.toks[at + 2]));
                let range = around();
                let is_absence =
                    source.toks[at + 1].one_of(Kind::Word, &["null", "undefined", "true", "false"]);
                (compares || (!is_absence && reads(&range, &DATA))).then_some(range)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether the selector `text` asks for elements by a value of theirs: `[data-x="value"]`. The
/// attributes `data-bs-…` are Bootstrap's.
fn selects_a_value(text: &str) -> bool {
    text.split("[data-").skip(1).any(|rest| {
        rest.split_once(']')
            .and_then(|(attribute, _)| attribute.split_once('='))
            .is_some_and(|(name, value)| {
                !name.starts_with("bs-") && !value.trim_matches(['"', '\'']).is_empty()
            })
    })
}

/// Whether the `+` or `+=` at `at` adds numbers: it does when nothing it joins is a text, and also
/// when one of the parts is a number or a length, which is then a number shown.
fn adds(source: &Source, at: usize) -> bool {
    if !source.joins(at) {
        // `+x` reads a number.
        return source.toks[at].is("+");
    }
    let range = source.around(at, &[]);
    let has = |found: fn(&Tok) -> bool| source.level(range.clone()).any(|i| found(&source.toks[i]));
    !has(|tok| tok.kind == Kind::Text)
        || has(|tok| tok.kind == Kind::Number || tok.one_of(Kind::Word, &["length", "size"]))
}

/// The forms that hold no rule whatever they are used for, so that the list keeps what is worth a
/// reading. Each one is a whole expression: anything added to it takes it out of here.
fn is_plumbing(source: &Source, range: &Range<usize>) -> bool {
    let toks = &source.toks[range.clone()];
    let level: Vec<&Tok> = source
        .level(range.clone())
        .map(|i| &source.toks[i])
        .collect();
    // `[].slice.call(x)`: the elements of the page as a list, all of them.
    if let [open, close, dot, slice, ..] = toks
        && open.is("[")
        && close.is("]")
        && dot.is(".")
        && slice.is_word("slice")
        && let Some(start) = toks.iter().position(|tok| tok.is("("))
    {
        let given = range.start + start..source.pairs[&(range.start + start)];
        let inside = given.start + 1..given.end;
        let is_one = !source.level(inside).any(|i| source.sign(i, ","));
        // What comes after it is judged by itself.
        return is_one && given.end + 1 == range.end;
    }
    if is_measure(toks) {
        return true;
    }
    if let Some(at) = level
        .iter()
        .position(|tok| tok.one_of(Kind::Sign, &SHOWN_ASSIGNS))
        && level[..at]
            .last()
            .is_some_and(|tok| tok.one_of(Kind::Word, &SHOWN))
    {
        return shows_no_result(&level[at + 1..]);
    }
    // The entry before, after or at the end of a list: `i + 1`, `l.length - 1`.
    if let [path @ .., sign, one] = level.as_slice()
        && one.text == "1"
        && let Some(name) = path.last()
        && path.iter().all(|tok| tok.kind == Kind::Word || tok.is("."))
        && ((sign.one_of(Kind::Sign, &["+", "-"]) && path.len() == 1 && name.text == "i")
            || (sign.is("-") && name.text == "length"))
    {
        return true;
    }
    let Some(at) = level.iter().position(|tok| {
        tok.one_of(Kind::Sign, &EQUALS) || tok.one_of(Kind::Sign, &["<", ">", "<=", ">="])
    }) else {
        return false;
    };
    let (left, sign, right) = (&level[..at], level[at], &level[at + 1..]);
    let [literal] = right else { return false };
    let Some(name) = left.last().filter(|tok| tok.kind == Kind::Word) else {
        // `String(method).toUpperCase() === "GET"`.
        return false;
    };
    let is_path = left.iter().all(|tok| tok.kind == Kind::Word || tok.is("."));
    let value = literal.text.trim_matches(['"', '\'']);
    if !is_path {
        return false;
    }
    let is_equal = sign.one_of(Kind::Sign, &EQUALS);
    match literal.kind {
        // Whether a place was found, or is in the list.
        Kind::Number if name.text == "i" || name.text == "j" => left.len() == 1 && value == "0",
        // The status of an answer: 204, 404, 409, from 400.
        Kind::Number if name.text == "status" => {
            value.parse::<u16>().is_ok_and(|n| (100..600).contains(&n))
        }
        Kind::Number => ["button", "nodeType"].contains(&name.text.as_str()) && is_equal,
        Kind::Text if is_equal => match name.text.as_str() {
            "key" | "k" => KEYS.contains(&value),
            "method" => ["GET", "POST"].contains(&value),
            "tagName" => value == "FORM",
            // An element of the page by its own name.
            "id" => true,
            "type" => ["checkbox", "radio", "submit", "hidden", "main", "oob"].contains(&value),
            // `typeof x === "string"`.
            _ => left[0].is_word("typeof"),
        },
        _ => false,
    }
}

/// Pixels: the places and the sizes of the window and of its elements.
const MEASURES: [&str; 11] = [
    "top",
    "bottom",
    "left",
    "right",
    "width",
    "height",
    "scrollTop",
    "scrollLeft",
    "scrollY",
    "scrollHeight",
    "innerHeight",
];

/// Whether every value of `toks` is a measure of the page or a number, with a measure at least.
fn is_measure(toks: &[Tok]) -> bool {
    let calls = ["getBoundingClientRect", "min", "max", "round", "ceil"];
    let mut measures = 0;
    for (i, tok) in toks.iter().enumerate() {
        let next = toks.get(i + 1);
        let is_known = match tok.kind {
            Kind::Number => true,
            Kind::Text => tok.text == "\"px\"",
            // The object that has the measure.
            Kind::Word if next.is_some_and(|next| next.is(".")) => true,
            Kind::Word if next.is_some_and(|next| next.is("(")) => {
                calls.contains(&tok.text.as_str())
            }
            Kind::Word => {
                measures += 1;
                MEASURES.contains(&tok.text.as_str())
            }
            _ => !tok.one_of(Kind::Sign, &["[", "?", "{"]),
        };
        if !is_known {
            return false;
        }
    }
    measures > 0
}

const SHOWN_ASSIGNS: [&str; 2] = ["=", "+="];

/// Whether the value `level` given to the text of an element is a text of the script, chosen by a
/// condition or not.
fn shows_no_result(level: &[&Tok]) -> bool {
    let mut values: Vec<Vec<&Tok>> = vec![Vec::new()];
    for tok in level {
        if tok.is("?") {
            // What came before it is a condition.
            values.pop();
            values.push(Vec::new());
        } else if tok.is(":") {
            values.push(Vec::new());
        } else {
            values.last_mut().expect("a value").push(tok);
        }
    }
    values
        .iter()
        .all(|value| matches!(value.as_slice(), [tok] if tok.kind == Kind::Text))
}

/// The methods of Rust that count, choose, order, compare or calculate.
const RUST_METHODS: [&str; 52] = [
    "len",
    "count",
    "sum",
    "product",
    "filter",
    "filter_map",
    "sort",
    "sort_by",
    "sort_by_key",
    "sort_unstable",
    "sort_unstable_by",
    "sort_unstable_by_key",
    "rev",
    "take",
    "skip",
    "take_while",
    "skip_while",
    "step_by",
    "min",
    "max",
    "min_by_key",
    "max_by_key",
    "any",
    "all",
    "find",
    "position",
    "fold",
    "retain",
    "dedup",
    "partition",
    "contains",
    "starts_with",
    "ends_with",
    "eq_ignore_ascii_case",
    "to_lowercase",
    "to_uppercase",
    "to_ascii_lowercase",
    "to_ascii_uppercase",
    "trim",
    "parse",
    "split",
    "split_once",
    "cmp",
    "partial_cmp",
    "is_some_and",
    "is_none_or",
    "abs_diff",
    "div_ceil",
    "is_multiple_of",
    "rem_euclid",
    "pow",
    "powf",
];

/// The findings of the Rust source `text`, or of one tag of a template.
pub fn rust(text: &str) -> Vec<Finding> {
    let source = Source::new(text, Grammar::Rust);
    let ranges = (0..source.toks.len())
        .filter_map(|at| rust_mark(&source, at))
        // Which of its own forms a type of the templates has: `matches!(self, Self::Drawer)`.
        .filter(|range| !source.write(range).starts_with("matches!(self, "))
        .collect();
    findings(&source, ranges)
}

fn rust_mark(source: &Source, at: usize) -> Option<Range<usize>> {
    let tok = &source.toks[at];
    let around = || source.around(at, &["&&", "||"]);
    match tok.kind {
        Kind::Word => {
            // A method of these names without an argument is another one: `activity.all()`.
            let asks = !["any", "all", "take", "filter", "find"].contains(&tok.text.as_str())
                || !source.sign(at + 2, ")");
            let is_method = asks
                && source.sign(at + 1, "(")
                && at > 0
                && (source.sign(at - 1, ".") || source.sign(at - 1, "::"));
            let calculates = ["saturating_", "checked_", "wrapping_", "overflowing_"]
                .iter()
                .any(|kind| tok.text.starts_with(kind));
            let is_macro = tok.text == "matches" && source.sign(at + 1, "!");
            // The filters of a template: `x|length`.
            let is_filter = tok.text == "length" && at > 0 && source.sign(at - 1, "|");
            ((is_method && (calculates || RUST_METHODS.contains(&tok.text.as_str())))
                || is_macro
                || is_filter)
                .then(around)
        }
        Kind::Sign => {
            let next = source.toks.get(at + 1);
            let marks = match tok.text.as_str() {
                "==" | "!=" | "<=" | ">=" | "-=" | "*=" | "/=" | "%=" | "+=" => true,
                "<" | ">" => source.compares(at),
                "&&" | "||" | "-" | "*" | "/" | "%" => source.joins(at),
                // `T: A + B` and `impl A + '_` are no sum.
                "+" => {
                    let is_bound = next.is_some_and(|next| {
                        next.kind == Kind::Lifetime
                            || next.is("?")
                            || (next.kind == Kind::Word
                                && next.text.starts_with(char::is_uppercase)
                                && next.text.contains(char::is_lowercase)
                                && !source.sign(at + 2, "::"))
                    });
                    source.joins(at) && !is_bound
                }
                _ => false,
            };
            marks.then(around)
        }
        _ => None,
    }
}
