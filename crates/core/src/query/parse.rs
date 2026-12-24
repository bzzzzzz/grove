//! Tokens, and the parser of a query into a tree of its own. References in `from` and `under` are resolved here.

use crate::graph::{Graph, Ref, Refusal};
use crate::key::key_of;
use crate::search::words;
use jiff::{Span, ZonedDateTime};
use std::cell::OnceCell;

/// A query parsed and its references resolved.
pub(super) struct Parsed {
    pub from: Vec<usize>,
    pub condition: Option<Condition>,
    pub order: Vec<OrderBy>,
    pub limit: Option<usize>,
}

pub(super) enum Condition {
    Or(Vec<Condition>),
    And(Vec<Condition>),
    Not(Box<Condition>),
    Test(Test),
}

pub(super) enum Test {
    Compare {
        field: Field,
        op: Op,
        value: Value,
    },
    IsSet(Field),
    Missing(Option<Field>),
    /// Some record the field links to matches.
    Link(Field, Box<Condition>),
    Under(usize),
    /// A level (`error`, `warning`) or a code.
    Problem(Option<String>),
    /// The words of the text asked for.
    Text(Vec<String>),
}

/// The keys of a field's segments.
pub(super) struct Field(pub Vec<String>);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `~`: the text holds the value, ignoring case.
    Contains,
}

/// A value as written, to be read in the kind of what it is compared with.
pub(super) struct Value {
    /// `None` for a time with an offset, which is nothing but a time.
    pub text: Option<String>,
    /// A bare `today`, as the start of its day, or `now`, with its offset applied.
    pub when: Option<ZonedDateTime>,
    /// The record the text leads to as a reference, resolved at the first comparison with a link.
    pub record: OnceCell<Option<usize>>,
}

impl Value {
    fn new(text: Option<String>, when: Option<ZonedDateTime>) -> Value {
        Value {
            text,
            when,
            record: OnceCell::new(),
        }
    }
}

pub(super) struct OrderBy {
    pub field: Field,
    pub descending: bool,
}

const KEYWORDS: [&str; 16] = [
    "from", "where", "order", "by", "limit", "and", "or", "not", "is", "set", "missing", "under", "problem", "text",
    "asc", "desc",
];

fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Symbol {
    Open,
    Close,
    Comma,
    Op(Op),
    Arrow,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Quoted(String),
    Symbol(Symbol),
    End,
}

impl Op {
    fn text(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Contains => "~",
        }
    }
}

/// A token and the position of its first character, counted in characters from 1.
#[derive(Debug, Clone)]
struct Spanned {
    token: Token,
    at: usize,
}

fn invalid(at: usize, message: impl std::fmt::Display) -> Refusal {
    Refusal::InvalidQuery {
        message: format!("at character {at}: {message}"),
    }
}

/// The symbol that starts at `chars[0]`, and how many characters it takes.
fn symbol_at(chars: &[char]) -> Option<(Symbol, usize)> {
    let next = chars.get(1).copied();
    Some(match (chars[0], next) {
        ('(', _) => (Symbol::Open, 1),
        (')', _) => (Symbol::Close, 1),
        (',', _) => (Symbol::Comma, 1),
        ('=', _) => (Symbol::Op(Op::Eq), 1),
        ('!', Some('=')) => (Symbol::Op(Op::Ne), 2),
        ('<', Some('=')) => (Symbol::Op(Op::Le), 2),
        ('<', _) => (Symbol::Op(Op::Lt), 1),
        ('>', Some('=')) => (Symbol::Op(Op::Ge), 2),
        ('>', _) => (Symbol::Op(Op::Gt), 1),
        ('~', _) => (Symbol::Op(Op::Contains), 1),
        ('-', Some('>')) => (Symbol::Arrow, 2),
        _ => return None,
    })
}

fn tokenize(query: &str) -> Result<Vec<Spanned>, Refusal> {
    let chars: Vec<char> = query.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        if chars[at].is_whitespace() {
            at += 1;
            continue;
        }
        let token = if let Some((symbol, len)) = symbol_at(&chars[at..]) {
            at += len;
            Token::Symbol(symbol)
        } else if chars[at] == '"' {
            let (text, end) = quoted(&chars, at)?;
            at = end;
            Token::Quoted(text)
        } else {
            while at < chars.len()
                && !chars[at].is_whitespace()
                && chars[at] != '"'
                && symbol_at(&chars[at..]).is_none()
            {
                at += 1;
            }
            Token::Word(chars[start..at].iter().collect())
        };
        tokens.push(Spanned { token, at: start + 1 });
    }
    tokens.push(Spanned {
        token: Token::End,
        at: chars.len() + 1,
    });
    Ok(tokens)
}

/// The text of the quoted string that opens at `chars[open]`, and where it ends. `\"` is a quote and `\\` a
/// backslash; any other backslash is itself.
fn quoted(chars: &[char], open: usize) -> Result<(String, usize), Refusal> {
    let mut text = String::new();
    let mut at = open + 1;
    while at < chars.len() {
        match (chars[at], chars.get(at + 1)) {
            ('\\', Some(&escaped @ ('"' | '\\'))) => {
                text.push(escaped);
                at += 2;
            }
            ('"', _) => return Ok((text, at + 1)),
            (other, _) => {
                text.push(other);
                at += 1;
            }
        }
    }
    Err(invalid(open + 1, "this quote is never closed"))
}

/// Parses a query. `now` is where `today` and `now` start from.
pub(super) fn parse(graph: &Graph, query: &str, now: &ZonedDateTime) -> Result<Parsed, Refusal> {
    let mut parser = Parser {
        graph,
        now,
        tokens: tokenize(query)?,
        position: 0,
    };
    parser.query()
}

struct Parser<'a> {
    graph: &'a Graph,
    now: &'a ZonedDateTime,
    tokens: Vec<Spanned>,
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> &Spanned {
        &self.tokens[self.position]
    }

    fn advance(&mut self) -> Spanned {
        let taken = self.peek().clone();
        if taken.token != Token::End {
            self.position += 1;
        }
        taken
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        matches!(&self.peek().token, Token::Word(word) if word == keyword)
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        let found = self.at_keyword(keyword);
        if found {
            self.advance();
        }
        found
    }

    fn expect_keyword(&mut self, keyword: &str) -> Result<(), Refusal> {
        if self.eat_keyword(keyword) {
            return Ok(());
        }
        Err(self.expected(&format!("`{keyword}`")))
    }

    fn expect_symbol(&mut self, symbol: Symbol, shown: &str) -> Result<(), Refusal> {
        if self.peek().token == Token::Symbol(symbol) {
            self.advance();
            return Ok(());
        }
        Err(self.expected(&format!("`{shown}`")))
    }

    fn expected(&self, what: &str) -> Refusal {
        let found = self.peek();
        invalid(found.at, format!("expected {what}, found {}", describe(&found.token)))
    }

    fn query(&mut self) -> Result<Parsed, Refusal> {
        let mut from = Vec::new();
        if self.eat_keyword("from") {
            from.push(self.reference()?);
            while self.peek().token == Token::Symbol(Symbol::Comma) {
                self.advance();
                from.push(self.reference()?);
            }
        }
        let condition = if self.eat_keyword("where") {
            Some(self.condition()?)
        } else {
            None
        };
        let mut order = Vec::new();
        if self.eat_keyword("order") {
            self.expect_keyword("by")?;
            order.push(self.order_by()?);
            while self.peek().token == Token::Symbol(Symbol::Comma) {
                self.advance();
                order.push(self.order_by()?);
            }
        }
        let limit = if self.eat_keyword("limit") {
            Some(self.limit()?)
        } else {
            None
        };
        if self.peek().token != Token::End {
            return Err(self.expected("the end of the query"));
        }
        Ok(Parsed {
            from,
            condition,
            order,
            limit,
        })
    }

    /// A word that is no keyword, or a quoted string, as a reference to one record.
    fn reference(&mut self) -> Result<usize, Refusal> {
        let at = self.peek().at;
        let text = self.name("a reference")?;
        self.graph.resolve(&Ref::parse(&text)).map_err(|refusal| match refusal {
            Refusal::Ambiguous { count, .. } => invalid(at, format!("{text:?} leads to {count} records")),
            _ => invalid(at, format!("{text:?} leads nowhere")),
        })
    }

    /// A word that is no keyword, or a quoted string.
    fn name(&mut self, what: &str) -> Result<String, Refusal> {
        match self.optional_name() {
            Some(name) => Ok(name),
            None => Err(self.expected(what)),
        }
    }

    fn optional_name(&mut self) -> Option<String> {
        let name = match &self.peek().token {
            Token::Word(word) if !is_keyword(word) => word.clone(),
            Token::Quoted(text) => text.clone(),
            _ => return None,
        };
        self.advance();
        Some(name)
    }

    fn field(&mut self) -> Result<Field, Refusal> {
        let text = self.name("a field")?;
        let keys: Vec<String> = text
            .split('.')
            .map(|segment| key_of(segment.trim_matches('`')))
            .collect();
        Ok(Field(keys))
    }

    fn order_by(&mut self) -> Result<OrderBy, Refusal> {
        let field = self.field()?;
        let descending = if self.eat_keyword("desc") {
            true
        } else {
            self.eat_keyword("asc");
            false
        };
        Ok(OrderBy { field, descending })
    }

    fn limit(&mut self) -> Result<usize, Refusal> {
        let at = self.peek().at;
        match &self.peek().token {
            Token::Word(word) => {
                let limit = word
                    .parse::<usize>()
                    .map_err(|_| invalid(at, format!("expected a whole number after `limit`, found {word:?}")))?;
                self.advance();
                Ok(limit)
            }
            _ => Err(self.expected("a whole number after `limit`")),
        }
    }

    fn condition(&mut self) -> Result<Condition, Refusal> {
        let mut terms = vec![self.term()?];
        while self.eat_keyword("or") {
            terms.push(self.term()?);
        }
        Ok(one_or(terms, Condition::Or))
    }

    fn term(&mut self) -> Result<Condition, Refusal> {
        let mut factors = vec![self.factor()?];
        while self.eat_keyword("and") {
            factors.push(self.factor()?);
        }
        Ok(one_or(factors, Condition::And))
    }

    fn factor(&mut self) -> Result<Condition, Refusal> {
        if self.eat_keyword("not") {
            return Ok(Condition::Not(Box::new(self.factor()?)));
        }
        if self.peek().token == Token::Symbol(Symbol::Open) {
            self.advance();
            let inner = self.condition()?;
            self.expect_symbol(Symbol::Close, ")")?;
            return Ok(inner);
        }
        self.test().map(Condition::Test)
    }

    fn test(&mut self) -> Result<Test, Refusal> {
        let at = self.peek().at;
        if self.eat_keyword("missing") {
            let field = if self.starts_name() { Some(self.field()?) } else { None };
            return Ok(Test::Missing(field));
        }
        if self.eat_keyword("under") {
            return Ok(Test::Under(self.reference()?));
        }
        if self.eat_keyword("is") {
            self.name("a trait name")?;
            return Err(unsupported(format!(
                "at character {at}: the test `is <trait>` isn't supported, as traits aren't read yet"
            )));
        }
        if self.eat_keyword("problem") {
            return Ok(Test::Problem(self.optional_name()));
        }
        if self.eat_keyword("text") {
            return match self.peek().token.clone() {
                Token::Quoted(text) => {
                    self.advance();
                    Ok(Test::Text(words(&text)))
                }
                _ => Err(self.expected("a quoted text after `text`")),
            };
        }
        let field = self.field()?;
        self.after_field(field)
    }

    /// Whether the next token is a word that is no keyword, or a quoted string.
    fn starts_name(&self) -> bool {
        match &self.peek().token {
            Token::Word(word) => !is_keyword(word),
            Token::Quoted(_) => true,
            _ => false,
        }
    }

    fn after_field(&mut self, field: Field) -> Result<Test, Refusal> {
        if self.eat_keyword("is") {
            self.expect_keyword("set")?;
            return Ok(Test::IsSet(field));
        }
        match self.peek().token {
            Token::Symbol(Symbol::Arrow) => {
                self.advance();
                self.expect_symbol(Symbol::Open, "(")?;
                let inner = self.condition()?;
                self.expect_symbol(Symbol::Close, ")")?;
                Ok(Test::Link(field, Box::new(inner)))
            }
            Token::Symbol(Symbol::Op(op)) => {
                self.advance();
                let value = self.value()?;
                Ok(Test::Compare { field, op, value })
            }
            _ => Err(self.expected("an operator, `is set` or `->` after the field")),
        }
    }

    /// A word, any word, or a quoted string; a bare `today` or `now` with its offset.
    fn value(&mut self) -> Result<Value, Refusal> {
        let at = self.peek().at;
        let word = match self.peek().token.clone() {
            Token::Quoted(text) => {
                self.advance();
                return Ok(Value::new(Some(text), None));
            }
            Token::Word(word) => {
                self.advance();
                word
            }
            _ => return Err(self.expected("a value")),
        };
        let (base, attached) = match word.find(['+', '-']) {
            // `now-playing` is a word like any other.
            Some(sign) if word[sign + 1..].starts_with(|c: char| c.is_ascii_digit()) => word.split_at(sign),
            _ => (word.as_str(), ""),
        };
        if base != "today" && base != "now" {
            return Ok(Value::new(Some(word), None));
        }
        let offset = if attached.is_empty() {
            self.apart_offset()
        } else {
            attached.to_owned()
        };
        let when = self.when(base == "today", &offset, at)?;
        Ok(Value::new(offset.is_empty().then_some(word), Some(when)))
    }

    /// An offset written after `today` or `now` as a word of its own, `+7d`, or as a sign and a word, `+ 7d`.
    fn apart_offset(&mut self) -> String {
        let Token::Word(next) = self.peek().token.clone() else {
            return String::new();
        };
        if !next.starts_with(['+', '-']) {
            return String::new();
        }
        self.advance();
        if next.len() > 1 {
            return next;
        }
        match self.peek().token.clone() {
            Token::Word(number) => {
                self.advance();
                format!("{next}{number}")
            }
            _ => next,
        }
    }

    /// `today` or `now` moved by an offset such as `+7d`, `-2w`, `+1mo` or `+1y`, which may be empty.
    fn when(&self, whole_day: bool, offset: &str, at: usize) -> Result<ZonedDateTime, Refusal> {
        let start = |zoned: ZonedDateTime| if whole_day { zoned.start_of_day() } else { Ok(zoned) };
        let bad = |why: &dyn std::fmt::Display| invalid(at, format!("the offset {offset:?} {why}"));
        let moved = if offset.is_empty() {
            self.now.clone()
        } else {
            let (sign, rest) = offset.split_at(1);
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            let (count, unit) = rest.split_at(digits);
            let count: i64 = count
                .parse()
                .map_err(|_| bad(&"is not a whole number and a unit: d, w, mo or y"))?;
            let count = if sign == "-" { -count } else { count };
            let span = match unit {
                "d" => Span::new().try_days(count),
                "w" => Span::new().try_weeks(count),
                "mo" => Span::new().try_months(count),
                "y" => Span::new().try_years(count),
                _ => return Err(bad(&"has no unit: d, w, mo or y")),
            }
            .map_err(|error| bad(&format!("is out of range: {error}")))?;
            self.now
                .checked_add(span)
                .map_err(|error| bad(&format!("is out of range: {error}")))?
        };
        start(moved).map_err(|error| bad(&format!("is out of range: {error}")))
    }
}

fn one_or(mut items: Vec<Condition>, join: fn(Vec<Condition>) -> Condition) -> Condition {
    match items.len() {
        1 => items.remove(0),
        _ => join(items),
    }
}

fn unsupported(message: String) -> Refusal {
    Refusal::Unsupported { message }
}

fn describe(token: &Token) -> String {
    match token {
        Token::Word(word) if is_keyword(word) => format!("the keyword `{word}`"),
        Token::Word(word) => format!("`{word}`"),
        Token::Quoted(text) => format!("the string {text:?}"),
        Token::Symbol(Symbol::Open) => "`(`".to_owned(),
        Token::Symbol(Symbol::Close) => "`)`".to_owned(),
        Token::Symbol(Symbol::Comma) => "`,`".to_owned(),
        Token::Symbol(Symbol::Arrow) => "`->`".to_owned(),
        Token::Symbol(Symbol::Op(op)) => format!("`{}`", op.text()),
        Token::End => "the end of the query".to_owned(),
    }
}
