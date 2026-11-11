//! Bounded syntax only; application types and semantic validation belong to callers.
use super::{Error, Limits, Location};
use std::{borrow::Cow, collections::BTreeSet};

/// One source expression, consumed by the Serde decoder rather than retained in application state.
pub(super) struct Node<'a> {
    /// Concrete syntax value with borrowed unescaped text.
    pub kind: Kind<'a>,
    /// Innermost decode failures attach this source location.
    pub location: Location,
}
/// Closed syntax vocabulary, independent of any UI or JSON representation.
pub(super) enum Kind<'a> {
    /// Explicit `unit`.
    Unit,
    /// Explicit `nil`.
    None,
    /// Explicit presence preserves nested optional values.
    Some(Box<Node<'a>>),
    /// Boolean token.
    Bool(bool),
    /// Full signed integer range.
    Signed(i128),
    /// Full unsigned integer range.
    Unsigned(u128),
    /// Floating-point token, including the three explicit nonfinite spellings.
    Float(f64),
    /// Quoted text or a bare symbol; symbols are not evaluated.
    Text(Cow<'a, str>),
    /// Exactly one Unicode scalar.
    Char(char),
    /// Hexadecimal byte string.
    Bytes(Vec<u8>),
    /// Ordered list/tuple.
    List(Vec<Node<'a>>),
    /// Ordered associations; record fields are unique text keys.
    Map(Vec<(Node<'a>, Node<'a>)>),
    /// Explicit externally tagged variant and optional payload.
    Enum(Cow<'a, str>, Option<Box<Node<'a>>>),
}

/// Checks the source budget and UTF-8 before allocating any syntax values.
pub(super) fn parse(source: &[u8], limits: Limits) -> Result<Node<'_>, Error> {
    if source.len() > limits.max_bytes {
        return Err(Error::new("S-expression byte limit exceeded"));
    }
    let text = std::str::from_utf8(source).map_err(|e| {
        let prefix = &source[..e.valid_up_to()];
        Error::new("invalid UTF-8").at(Location {
            offset: prefix.len(),
            line: prefix.iter().filter(|b| **b == b'\n').count() + 1,
            column: prefix.iter().rposition(|b| *b == b'\n').map_or(prefix.len() + 1, |i| prefix.len() - i),
        })
    })?;
    let mut parser = Parser {
        text,
        offset: 0,
        line: 1,
        column: 1,
        limits,
        nodes: 0,
    };
    let value = parser.node(0)?;
    parser.space();
    if parser.peek().is_some() {
        return Err(parser.error("trailing input after the expression"));
    }
    Ok(value)
}
/// Exclusive cursor and admission counters for one synchronous parse.
struct Parser<'a> {
    /// Already validated UTF-8 source.
    text: &'a str,
    /// Next byte, always a UTF-8 boundary when producing a text slice.
    offset: usize,
    /// One-based source line.
    line: usize,
    /// One-based byte column.
    column: usize,
    /// Caller-owned policy copied for this parse.
    limits: Limits,
    /// Count admitted before allocating each value.
    nodes: usize,
}
impl<'a> Parser<'a> {
    /// Captures the start of the next byte.
    fn location(&self) -> Location {
        Location {
            offset: self.offset,
            line: self.line,
            column: self.column,
        }
    }
    /// Attaches the current cursor to a syntax failure.
    fn error(&self, message: impl Into<String>) -> Error {
        Error::new(message).at(self.location())
    }
    /// Peeks without changing position.
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.offset).copied()
    }
    /// Advances one byte; text slicing occurs only after complete UTF-8 tokens.
    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.offset += 1;
        if byte == b'\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(byte)
    }
    /// Skips ASCII whitespace and semicolon line comments.
    fn space(&mut self) {
        loop {
            while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                self.bump();
            }
            if self.peek() != Some(b';') {
                break;
            }
            while self.peek().is_some_and(|b| b != b'\n') {
                self.bump();
            }
        }
    }
    /// Consumes an exact delimiter after optional whitespace.
    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        self.space();
        self.raw_delimiter(byte)
    }
    /// String escape delimiters cannot consume whitespace inside a quoted value.
    fn raw_delimiter(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() != Some(byte) {
            return Err(self.error(format!("expected '{}'", byte as char)));
        }
        self.bump();
        Ok(())
    }
    /// Admits one value before descending into any recursive payload.
    fn node(&mut self, depth: usize) -> Result<Node<'a>, Error> {
        self.space();
        let location = self.location();
        if depth >= self.limits.max_depth {
            return Err(self.error("S-expression depth limit exceeded"));
        }
        if self.nodes >= self.limits.max_nodes {
            return Err(self.error("S-expression node limit exceeded"));
        }
        self.nodes += 1;
        let kind = match self.peek() {
            Some(b'(') => {
                self.bump();
                self.list(depth)?
            }
            Some(b'"') => Kind::Text(self.string()?),
            Some(b')') => return Err(self.error("unexpected ')'")),
            None => return Err(self.error("expected an expression")),
            _ => self.atom()?,
        };
        Ok(Node { kind, location })
    }
    /// Reads one bare name, excluding delimiters, comments, quotes and control bytes.
    fn token(&mut self) -> Result<&'a str, Error> {
        let start = self.offset;
        while let Some(byte) = self.peek() {
            if byte.is_ascii_whitespace() || b"();\"".contains(&byte) {
                break;
            }
            if byte.is_ascii_control() {
                return Err(self.error("control byte outside a string"));
            }
            self.bump();
        }
        if self.offset == start {
            return Err(self.error("expected an atom"));
        }
        Ok(&self.text[start..self.offset])
    }
    /// Decodes a symbol or scalar without truncating integer widths.
    fn atom(&mut self) -> Result<Kind<'a>, Error> {
        let token = self.token()?;
        Ok(match token {
            "unit" => Kind::Unit,
            "nil" => Kind::None,
            "#t" => Kind::Bool(true),
            "#f" => Kind::Bool(false),
            "+inf.0" => Kind::Float(f64::INFINITY),
            "-inf.0" => Kind::Float(f64::NEG_INFINITY),
            "+nan.0" => Kind::Float(f64::NAN),
            _ if token.starts_with(|c: char| c.is_ascii_digit()) || (token.starts_with('-') && token.as_bytes().get(1).is_some_and(u8::is_ascii_digit)) => {
                if token.contains(['.', 'e', 'E']) {
                    let value: f64 = token.parse().map_err(|_| self.error("invalid floating-point token"))?;
                    if !value.is_finite() {
                        return Err(self.error("floating-point token out of range; use an explicit nonfinite spelling"));
                    }
                    Kind::Float(value)
                } else if token.starts_with('-') {
                    Kind::Signed(token.parse().map_err(|_| self.error("signed integer out of range or malformed"))?)
                } else {
                    Kind::Unsigned(token.parse().map_err(|_| self.error("unsigned integer out of range or malformed"))?)
                }
            }
            _ => Kind::Text(Cow::Borrowed(token)),
        })
    }
    /// Reads a bare or quoted structural name; reserved scalar spellings remain names here.
    fn name(&mut self) -> Result<Cow<'a, str>, Error> {
        self.space();
        if self.peek() == Some(b'"') {
            self.string()
        } else {
            Ok(Cow::Borrowed(self.token()?))
        }
    }
    /// Recognizes only explicit container tags; an ordinary list never guesses a record shape.
    fn list(&mut self, depth: usize) -> Result<Kind<'a>, Error> {
        self.space();
        let checkpoint = (self.offset, self.line, self.column);
        let tag = if self.peek().is_some_and(|b| !b"()\"".contains(&b)) {
            Some(self.token()?)
        } else {
            None
        };
        match tag {
            Some("record") => self.associations(depth, true),
            Some("map") => self.associations(depth, false),
            Some("some") => {
                let value = self.node(depth + 1)?;
                self.expect(b')')?;
                Ok(Kind::Some(Box::new(value)))
            }
            Some("enum") => {
                let name = self.name()?;
                self.space();
                let payload = if self.peek() == Some(b')') {
                    None
                } else {
                    Some(Box::new(self.node(depth + 1)?))
                };
                self.expect(b')')?;
                Ok(Kind::Enum(name, payload))
            }
            Some("char") => {
                self.space();
                let value = self.string()?;
                let mut chars = value.chars();
                let value = chars.next().ok_or_else(|| self.error("character must contain one Unicode scalar"))?;
                if chars.next().is_some() {
                    return Err(self.error("character must contain one Unicode scalar"));
                }
                self.expect(b')')?;
                Ok(Kind::Char(value))
            }
            Some("bytes") => {
                self.space();
                let value = self.string()?;
                if value.len() % 2 != 0 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(self.error("byte string must contain complete hexadecimal pairs"));
                }
                let mut bytes = Vec::new();
                bytes
                    .try_reserve_exact(value.len() / 2)
                    .map_err(|_| self.error("byte string allocation failed"))?;
                for pair in value.as_bytes().chunks_exact(2) {
                    let digit = |b: u8| if b.is_ascii_digit() { b - b'0' } else { b.to_ascii_lowercase() - b'a' + 10 };
                    bytes.push((digit(pair[0]) << 4) | digit(pair[1]));
                }
                self.expect(b')')?;
                Ok(Kind::Bytes(bytes))
            }
            _ => {
                (self.offset, self.line, self.column) = checkpoint;
                let mut values = Vec::new();
                self.space();
                while self.peek() != Some(b')') {
                    let value = self.node(depth + 1)?;
                    values.try_reserve(1).map_err(|_| self.error("list allocation failed"))?;
                    values.push(value);
                    self.space();
                }
                self.bump();
                Ok(Kind::List(values))
            }
        }
    }
    /// Parses exact two-element associations; record names are admitted only once.
    fn associations(&mut self, depth: usize, record: bool) -> Result<Kind<'a>, Error> {
        let mut entries = Vec::new();
        let mut names = BTreeSet::new();
        self.space();
        while self.peek() != Some(b')') {
            self.expect(b'(')?;
            self.space();
            let key = if record {
                let location = self.location();
                let name = self.name()?;
                if !names.insert(name.clone()) {
                    return Err(Error::new(format!("duplicate record field {name:?}")).at(location));
                }
                Node { kind: Kind::Text(name), location }
            } else {
                self.node(depth + 1)?
            };
            let value = self.node(depth + 1)?;
            self.expect(b')')?;
            entries.try_reserve(1).map_err(|_| self.error("association allocation failed"))?;
            entries.push((key, value));
            self.space();
        }
        self.bump();
        Ok(Kind::Map(entries))
    }
    /// Borrows plain text; escaped text is decoded into bounded owned UTF-8 storage.
    fn string(&mut self) -> Result<Cow<'a, str>, Error> {
        self.expect(b'"')?;
        let start = self.offset;
        let mut chunk = start;
        let mut decoded: Option<String> = None;
        loop {
            match self.peek() {
                Some(b'"') => {
                    let end = self.offset;
                    self.bump();
                    return match decoded {
                        None => Ok(Cow::Borrowed(&self.text[start..end])),
                        Some(mut value) => {
                            value.try_reserve(end - chunk).map_err(|_| self.error("string allocation failed"))?;
                            value.push_str(&self.text[chunk..end]);
                            Ok(Cow::Owned(value))
                        }
                    };
                }
                Some(b'\\') => {
                    let end = self.offset;
                    self.bump();
                    let value = decoded.get_or_insert_with(String::new);
                    value.try_reserve(end - chunk + 4).map_err(|_| self.error("string allocation failed"))?;
                    value.push_str(&self.text[chunk..end]);
                    let escaped = match self.bump() {
                        Some(b'"') => '"',
                        Some(b'\\') => '\\',
                        Some(b'n') => '\n',
                        Some(b'r') => '\r',
                        Some(b't') => '\t',
                        Some(b'0') => '\0',
                        Some(b'u') => {
                            self.raw_delimiter(b'{')?;
                            let begin = self.offset;
                            while self.peek().is_some_and(|b| b.is_ascii_hexdigit()) && self.offset - begin < 6 {
                                self.bump();
                            }
                            if self.offset == begin {
                                return Err(self.error("empty Unicode escape"));
                            }
                            let code = u32::from_str_radix(&self.text[begin..self.offset], 16).map_err(|_| self.error("invalid Unicode escape"))?;
                            self.raw_delimiter(b'}')?;
                            char::from_u32(code).ok_or_else(|| self.error("invalid Unicode scalar"))?
                        }
                        _ => return Err(self.error("unknown or incomplete string escape")),
                    };
                    value.push(escaped);
                    chunk = self.offset;
                }
                Some(b) if b.is_ascii_control() => return Err(self.error("control byte must be escaped inside a string")),
                Some(_) => {
                    self.bump();
                }
                None => return Err(self.error("unterminated string")),
            }
        }
    }
}
