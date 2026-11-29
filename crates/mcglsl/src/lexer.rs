//! GLSL lexer.
//!
//! The lexer recovers from unexpected characters within its resource limits. Unknown characters become
//! [`Tok::Invalid`] tokens which the parser reports when (and only when) it has
//! to consume them; this lets inactive preprocessor branches contain text that
//! is not valid GLSL. Unterminated block comments are reported directly.
//!
//! Line continuations (backslash immediately followed by a newline) are spliced
//! out before tokenization, everywhere (including comments), as glslang does.
//! Preprocessor directives (a `#` that is the first token on a line) are lexed
//! into a single [`Tok::Directive`] token holding the directive's own tokens.

use crate::diag::{Category, Diagnostic, Span};

pub(crate) const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOKENS: usize = 100_000;

pub(crate) fn source_limit() -> Diagnostic {
    Diagnostic::error(Category::Lexical, "source-size-limit", "GLSL source exceeds 4 MiB")
        .with_span_placeholder(Span::DUMMY)
}

/// Punctuators, longest first (maximal munch).
pub const PUNCTUATORS: &[&str] = &[
    "<<=", ">>=", "++", "--", "+=", "-=", "*=", "/=", "%=", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||",
    "^^", "&=", "^=", "|=", "##", "+", "-", "*", "/", "%", "<", ">", "=", "!", "&", "^", "|", "~", "?", ":",
    ";", ",", ".", "(", ")", "[", "]", "{", "}", "#",
];

/// Token payload, including directives and recoverable lexical errors.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// Identifier or keyword (keywords are classified by the parser, because
    /// the keyword set depends on the GLSL version).
    Ident(String),
    /// A preprocessing number (validated by [`crate::literal`]).
    Number(String),
    /// Quoted preprocessing token, including its delimiters and escape sequences.
    StringLiteral(String),
    /// Quoted text lacking its closing quote.
    UnterminatedString(String),
    /// A GLSL or preprocessing punctuator.
    Punct(&'static str),
    /// An entire preprocessing directive line.
    Directive(Box<RawDirective>),
    /// Anything else (e.g. `'`, `@`, non-ASCII). Text preserved.
    Invalid(String),
}

/// A token with its source span and leading whitespace flag.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    /// Token payload.
    pub tok: Tok,
    /// Half-open byte range in the input.
    pub span: Span,
    /// Whether whitespace or a comment preceded this token on the same logical line
    /// (needed to distinguish `#define F(x)` from `#define F (x)`).
    pub ws_before: bool,
}

impl Token {
    /// Return the token spelling, using the hash marker for a directive.
    pub fn text(&self) -> &str {
        match &self.tok {
            Tok::Ident(s) | Tok::Number(s) | Tok::StringLiteral(s) | Tok::UnterminatedString(s) | Tok::Invalid(s) => s,
            Tok::Punct(p) => p,
            Tok::Directive(_) => "#",
        }
    }
    /// Return whether this token is the specified punctuator.
    pub fn is_punct(&self, p: &str) -> bool {
        matches!(&self.tok, Tok::Punct(q) if *q == p)
    }
    /// Return the identifier spelling if this token is an identifier.
    pub fn ident(&self) -> Option<&str> {
        match &self.tok {
            Tok::Ident(s) => Some(s),
            _ => None,
        }
    }
}

/// Header name of `#include`/`#moj_import`.
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderName {
    /// `<...>` (true) or `"..."` (false).
    pub angle: bool,
    /// Header path without the surrounding delimiters.
    pub path: String,
    /// Byte span of the header name.
    pub span: Span,
}

/// Lexed directive before its arguments are interpreted.
#[derive(Clone, Debug, PartialEq)]
pub struct RawDirective {
    /// Directive name (`define`, `ifdef`, ...). Empty for the null directive `#`.
    pub name: String,
    /// Byte range of the directive name.
    pub name_span: Span,
    /// Header name for `include`/`moj_import` when written as `<...>`/`"..."`.
    pub header: Option<HeaderName>,
    /// Tokens after the name (after the header name, if any) up to the end of the line.
    pub tokens: Vec<Token>,
    /// Text after the name with comments replaced by a space, whitespace runs
    /// collapsed to one space and trimmed. Used for `#error`/`#pragma`.
    pub rest_text: String,
    /// Span of the whole directive line (from `#` to end of line, excluding the newline).
    pub span: Span,
}

/// Tokens and diagnostics produced by the lexer.
pub struct LexOutput {
    /// Tokens in source order.
    pub tokens: Vec<Token>,
    /// Diagnostics accumulated while scanning the source.
    pub diagnostics: Vec<Diagnostic>,
    /// Number of scanned comments.
    pub comment_count: usize,
    /// Spans of comments whose text contains `moj_import`/`include` after a `#`.
    /// Minecraft's textual import expander may act on such text.
    pub directive_like_comments: Vec<Span>,
}

struct Lexer<'a> {
    /// Logical (continuation-spliced) bytes.
    b: Vec<u8>,
    /// Original byte offset of each logical byte (len = b.len() + 1).
    offs: Vec<u32>,
    pos: usize,
    at_line_start: bool,
    diags: Vec<Diagnostic>,
    comments: usize,
    directive_like_comments: Vec<Span>,
    /// Lex numbers as C-style preprocessing numbers (maximal `[0-9a-zA-Z_.]`
    /// runs) instead of GLSL literals. Only used by [`can_join`], to stay safe
    /// with preprocessors that use pp-numbers (e.g. Mesa's glcpp).
    pp_numbers: bool,
    remaining: usize,
    _src: &'a str,
}

/// Tokenize a GLSL source.
pub fn lex(src: &str) -> LexOutput {
    if src.len() > MAX_SOURCE_BYTES {
        return LexOutput {
            tokens: Vec::new(),
            diagnostics: vec![source_limit()],
            comment_count: 0,
            directive_like_comments: Vec::new(),
        };
    }
    let sb = src.as_bytes();
    let mut b = Vec::with_capacity(sb.len());
    let mut offs = Vec::with_capacity(sb.len() + 1);
    // A leading UTF-8 byte order mark is ignored (reported by the parser).
    let mut i = if sb.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    while i < sb.len() {
        if sb[i] == b'\\' {
            if i + 1 < sb.len() && sb[i + 1] == b'\n' {
                i += 2;
                continue;
            }
            if i + 1 < sb.len() && sb[i + 1] == b'\r' {
                i += if i + 2 < sb.len() && sb[i + 2] == b'\n' { 3 } else { 2 };
                continue;
            }
        }
        b.push(sb[i]);
        offs.push(i as u32);
        i += 1;
    }
    offs.push(sb.len() as u32);
    let mut lx = Lexer {
        b,
        offs,
        pos: 0,
        at_line_start: true,
        diags: Vec::new(),
        comments: 0,
        directive_like_comments: Vec::new(),
        pp_numbers: false,
        remaining: MAX_TOKENS,
        _src: src,
    };
    let mut tokens = Vec::new();
    loop {
        let ws = lx.skip_trivia(false);
        if lx.pos >= lx.b.len() {
            break;
        }
        if !lx.reserve_token() {
            break;
        }
        if lx.at_line_start && lx.b[lx.pos] == b'#' {
            let d = lx.directive();
            tokens.push(Token { tok: Tok::Directive(Box::new(d.0)), span: d.1, ws_before: ws });
            lx.at_line_start = true;
            if lx.diags.last().is_some_and(|d| d.code == "token-count-limit") {
                break;
            }
            continue;
        }
        lx.at_line_start = false;
        let t = lx.token(ws);
        tokens.push(t);
    }
    LexOutput { tokens, diagnostics: lx.diags, comment_count: lx.comments, directive_like_comments: lx.directive_like_comments }
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}
fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> u8 {
        *self.b.get(self.pos + k).unwrap_or(&0)
    }

    fn span(&self, start: usize, end: usize) -> Span {
        Span { start: self.offs[start], end: self.offs[end] }
    }

    fn text(&self, start: usize, end: usize) -> String {
        String::from_utf8_lossy(&self.b[start..end]).into_owned()
    }

    fn is_newline(c: u8) -> bool {
        c == b'\n' || c == b'\r'
    }

    /// Skips whitespace and comments. In directive mode, stops at a newline
    /// (block comments may still span lines). Returns whether anything was skipped.
    fn skip_trivia(&mut self, directive: bool) -> bool {
        let start = self.pos;
        loop {
            let c = self.peek(0);
            if self.pos >= self.b.len() {
                break;
            }
            if Self::is_newline(c) {
                if directive {
                    break;
                }
                self.pos += 1;
                self.at_line_start = true;
            } else if c == b' ' || c == b'\t' || c == 0x0b || c == 0x0c {
                self.pos += 1;
            } else if c == b'/' && self.peek(1) == b'/' {
                self.comments += 1;
                let cstart = self.pos;
                while self.pos < self.b.len() && !Self::is_newline(self.peek(0)) {
                    self.pos += 1;
                }
                self.note_comment(cstart);
            } else if c == b'/' && self.peek(1) == b'*' {
                self.comments += 1;
                let cstart = self.pos;
                self.pos += 2;
                loop {
                    if self.pos >= self.b.len() {
                        let sp = self.span(cstart, cstart + 2);
                        self.diags.push(
                            Diagnostic::error(Category::Lexical, "unterminated-comment", "unterminated block comment")
                                .with_span_placeholder(sp),
                        );
                        break;
                    }
                    if self.peek(0) == b'*' && self.peek(1) == b'/' {
                        self.pos += 2;
                        self.note_comment(cstart);
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        self.pos > start
    }

    fn note_comment(&mut self, start: usize) {
        let text = &self.b[start..self.pos];
        let hit = |kw: &[u8]| {
            text.windows(kw.len()).enumerate().any(|(i, w)| {
                w == kw && text[..i].iter().rev().find(|c| !c.is_ascii_whitespace()) == Some(&b'#')
            })
        };
        if hit(b"moj_import") || hit(b"include") {
            let sp = self.span(start, self.pos);
            self.directive_like_comments.push(sp);
        }
    }

    fn quoted_end(&self, start: usize, end: usize) -> (usize, bool) {
        let mut i = start + 1;
        while i < end && !Self::is_newline(self.b[i]) {
            let c = self.b[i];
            i += 1;
            if c == b'"' { return (i, true); }
            if c == b'\\' && i < end && !Self::is_newline(self.b[i]) { i += 1; }
        }
        (i, false)
    }

    fn reserve_token(&mut self) -> bool {
        if self.remaining > 0 {
            self.remaining -= 1;
            return true;
        }
        let sp = self.span(self.pos, self.pos);
        self.diags.push(Diagnostic::error(
            Category::Lexical, "token-count-limit", "GLSL source exceeds 100,000 tokens",
        ).with_span_placeholder(sp));
        false
    }

    fn token(&mut self, ws_before: bool) -> Token {
        let start = self.pos;
        let c = self.peek(0);
        let tok = if c == b'"' {
            let (end, closed) = self.quoted_end(start, self.b.len());
            self.pos = end;
            let text = self.text(start, end);
            if closed { Tok::StringLiteral(text) } else { Tok::UnterminatedString(text) }
        } else if is_ident_start(c) {
            while is_ident_char(self.peek(0)) {
                self.pos += 1;
            }
            Tok::Ident(self.text(start, self.pos))
        } else if c.is_ascii_digit() || (c == b'.' && self.peek(1).is_ascii_digit()) {
            self.number();
            Tok::Number(self.text(start, self.pos))
        } else if let Some(p) = PUNCTUATORS.iter().find(|p| self.b[self.pos..].starts_with(p.as_bytes())) {
            self.pos += p.len();
            Tok::Punct(p)
        } else {
            self.pos += 1;
            if c >= 0x80 {
                while self.pos < self.b.len() && (self.b[self.pos] & 0xC0) == 0x80 {
                    self.pos += 1;
                }
            }
            Tok::Invalid(self.text(start, self.pos))
        };
        Token { tok, span: self.span(start, self.pos), ws_before }
    }

    /// Numeric literal. GLSL mode: the longest GLSL literal (`1.0`, `.5e-3`,
    /// `0x1F`, `2u`, `1.0lf`), followed by any glued identifier characters
    /// (making it invalid, e.g. `1abc`); a following `.` is not absorbed, so
    /// `1.0.xxx` is `1.0` `.` `xxx`. pp-number mode: C preprocessing number.
    fn number(&mut self) {
        let is_digit = |c: u8| c.is_ascii_digit();
        if self.pp_numbers {
            let hex = self.peek(0) == b'0' && (self.peek(1) | 0x20) == b'x';
            self.pos += 1;
            loop {
                let c = self.peek(0);
                let exp_sign = (c == b'+' || c == b'-') && !hex && (self.b[self.pos - 1] | 0x20) == b'e';
                if is_ident_char(c) || c == b'.' || exp_sign {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            return;
        }
        if self.peek(0) == b'0' && (self.peek(1) | 0x20) == b'x' {
            self.pos += 2;
            while self.peek(0).is_ascii_hexdigit() {
                self.pos += 1;
            }
            if self.peek(0) | 0x20 == b'u' {
                self.pos += 1;
            }
        } else {
            while is_digit(self.peek(0)) {
                self.pos += 1;
            }
            let mut float = false;
            if self.peek(0) == b'.' {
                float = true;
                self.pos += 1;
                while is_digit(self.peek(0)) {
                    self.pos += 1;
                }
            }
            if self.peek(0) | 0x20 == b'e'
                && (is_digit(self.peek(1)) || ((self.peek(1) == b'+' || self.peek(1) == b'-') && is_digit(self.peek(2))))
            {
                float = true;
                self.pos += 2;
                while is_digit(self.peek(0)) {
                    self.pos += 1;
                }
            }
            if float {
                if self.peek(0) | 0x20 == b'l' && self.peek(1) | 0x20 == b'f' {
                    self.pos += 2;
                } else if self.peek(0) | 0x20 == b'f' {
                    self.pos += 1;
                }
            } else if self.peek(0) | 0x20 == b'u' {
                self.pos += 1;
            }
        }
        while is_ident_char(self.peek(0)) {
            self.pos += 1;
        }
    }

    fn directive(&mut self) -> (RawDirective, Span) {
        let hash = self.pos;
        self.pos += 1;
        self.skip_trivia(true);
        let name_start = self.pos;
        let mut name = String::new();
        if is_ident_start(self.peek(0)) {
            while is_ident_char(self.peek(0)) {
                self.pos += 1;
            }
            name = self.text(name_start, self.pos);
        }
        let name_span = self.span(name_start, self.pos);
        let rest_start = self.pos;
        let mut header = None;
        if name == "include" || name == "moj_import" {
            self.skip_trivia(true);
            let c = self.peek(0);
            if c == b'<' || c == b'"' {
                let close = if c == b'<' { b'>' } else { b'"' };
                let hstart = self.pos;
                let mut j = self.pos + 1;
                while j < self.b.len() && self.b[j] != close && !Self::is_newline(self.b[j]) {
                    j += 1;
                }
                if j < self.b.len() && self.b[j] == close {
                    header = Some(HeaderName {
                        angle: c == b'<',
                        path: self.text(hstart + 1, j),
                        span: self.span(hstart, j + 1),
                    });
                    self.pos = j + 1;
                }
            }
        }
        let mut tokens = Vec::new();
        loop {
            let ws = self.skip_trivia(true);
            if self.pos >= self.b.len() || Self::is_newline(self.peek(0)) {
                break;
            }
            if !self.reserve_token() {
                break;
            }
            tokens.push(self.token(ws));
        }
        let end = self.pos;
        let rest_text = self.collapse(rest_start, end);
        let span = self.span(hash, end);
        (RawDirective { name, name_span, header, tokens, rest_text, span }, span)
    }

    /// Text of a logical range with comments replaced by spaces, whitespace collapsed.
    fn collapse(&self, start: usize, end: usize) -> String {
        let mut out = Vec::new();
        let mut i = start;
        let mut pending_space = false;
        while i < end {
            let c = self.b[i];
            if c == b'"' {
                if pending_space && !out.is_empty() { out.push(b' '); }
                pending_space = false;
                let (next, _) = self.quoted_end(i, end);
                out.extend_from_slice(&self.b[i..next]);
                i = next;
                continue;
            }
            if c == b'/' && i + 1 < end && self.b[i + 1] == b'/' {
                break;
            } else if c == b'/' && i + 1 < end && self.b[i + 1] == b'*' {
                i += 2;
                while i < end && !(self.b[i] == b'*' && i + 1 < end && self.b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                pending_space = true;
                continue;
            } else if c.is_ascii_whitespace() || c == 0x0b {
                pending_space = true;
            } else {
                if pending_space && !out.is_empty() {
                    out.push(b' ');
                }
                pending_space = false;
                out.push(c);
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

/// Internal helper: diagnostics produced by the lexer carry only a span; the
/// parser converts them to full locations once the line index is available.
trait SpanPlaceholder {
    fn with_span_placeholder(self, sp: Span) -> Self;
}

impl SpanPlaceholder for Diagnostic {
    fn with_span_placeholder(mut self, sp: Span) -> Self {
        self.location = Some(crate::diag::Location {
            path: None,
            span: sp,
            line: 0,
            column: 0,
            end_line: 0,
            end_column: 0,
        });
        self
    }
}

/// Returns true if printing `a` immediately followed by `b` (no whitespace)
/// would lex as exactly the two tokens `a`, `b` again (and not, e.g., a
/// comment start or a longer operator). Used by the printer to decide where a
/// separator is required.
pub fn can_join(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return true;
    }
    let mut s = String::with_capacity(a.len() + b.len());
    s.push_str(a);
    s.push_str(b);
    // Fast paths for the overwhelmingly common cases.
    let la = *a.as_bytes().last().unwrap();
    let fb = b.as_bytes()[0];
    let word = |c: u8| is_ident_char(c) || c == b'.';
    if !word(la) && !word(fb) && !is_op_char(la) && !is_op_char(fb) {
        return true;
    }
    // Directives are never joined by the printer, so plain lexing suffices.
    // Check with both GLSL literal lexing and pp-number lexing.
    [false, true].iter().all(|&pp| lexes_as_pair(&s, a, b, pp))
}

fn lexes_as_pair(s: &str, a: &str, b: &str, pp_numbers: bool) -> bool {
    let mut lx = Lexer {
        b: s.as_bytes().to_vec(),
        offs: (0..=s.len() as u32).collect(),
        pos: 0,
        at_line_start: false,
        diags: Vec::new(),
        comments: 0,
        directive_like_comments: Vec::new(),
        pp_numbers,
        remaining: usize::MAX,
        _src: "",
    };
    let mut toks = Vec::new();
    loop {
        if lx.skip_trivia(true) {
            return false; // a comment appeared
        }
        if lx.pos >= lx.b.len() {
            break;
        }
        toks.push(lx.token(false));
        if toks.len() > 2 {
            return false;
        }
    }
    toks.len() == 2 && toks[0].text() == a && toks[1].text() == b
}

fn is_op_char(c: u8) -> bool {
    b"+-*/%<>=!&^|#".contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<String> {
        lex(src)
            .tokens
            .iter()
            .map(|t| match &t.tok {
                Tok::Directive(d) => format!("#{}", d.name),
                t2 => format!("{:?}", t2),
            })
            .collect()
    }

    #[test]
    fn basic_tokens() {
        let k = kinds("a+=b<<=2;");
        assert_eq!(
            k,
            vec!["Ident(\"a\")", "Punct(\"+=\")", "Ident(\"b\")", "Punct(\"<<=\")", "Number(\"2\")", "Punct(\";\")"]
        );
    }

    #[test]
    fn pp_numbers() {
        let t = lex("1.5e+3 .5 0x1e+5 1e-2lf 08 1abc");
        let texts: Vec<_> = t.tokens.iter().map(|t| t.text().to_string()).collect();
        assert_eq!(texts, vec!["1.5e+3", ".5", "0x1e", "+", "5", "1e-2lf", "08", "1abc"]);
        let t = lex("1.0.xxx 1.e5 1e 2u 1.0ff 0x1Fu 1.5.");
        let texts: Vec<_> = t.tokens.iter().map(|t| t.text().to_string()).collect();
        assert_eq!(texts, vec!["1.0", ".", "xxx", "1.e5", "1e", "2u", "1.0ff", "0x1Fu", "1.5", "."]);
    }

    #[test]
    fn comments_and_continuations() {
        let t = lex("a /* x\n y */ b // c \\\n d\ne\\\nf");
        let texts: Vec<_> = t.tokens.iter().map(|t| t.text().to_string()).collect();
        assert_eq!(texts, vec!["a", "b", "ef"]);
        // span of "ef" covers the continuation
        let ef = &t.tokens[2];
        assert_eq!(ef.span.end - ef.span.start, 4);
    }

    #[test]
    fn directives() {
        let t = lex("  /* c */ #  define X(a) a+1 // c\n#moj_import <minecraft:fog.glsl>\nx #y\n#\n");
        assert_eq!(t.tokens.len(), 6);
        match &t.tokens[0].tok {
            Tok::Directive(d) => {
                assert_eq!(d.name, "define");
                assert_eq!(d.tokens.len(), 7);
                assert!(!d.tokens[1].ws_before);
                assert_eq!(d.rest_text, "X(a) a+1");
            }
            _ => panic!(),
        }
        match &t.tokens[1].tok {
            Tok::Directive(d) => assert_eq!(d.header.as_ref().unwrap().path, "minecraft:fog.glsl"),
            _ => panic!(),
        }
        assert_eq!(t.tokens[3].text(), "#"); // not at line start: punct
        match &t.tokens[5].tok {
            Tok::Directive(d) => assert_eq!(d.name, ""),
            _ => panic!(),
        }
    }

    #[test]
    fn directive_block_comment_spans_lines() {
        let t = lex("#define X 1 /* a\n b */ 2\nY");
        assert_eq!(t.tokens.len(), 2);
        match &t.tokens[0].tok {
            Tok::Directive(d) => assert_eq!(d.tokens.len(), 3),
            _ => panic!(),
        }
    }

    #[test]
    fn unterminated_comment() {
        let t = lex("a /* b");
        assert_eq!(t.diagnostics.len(), 1);
    }

    #[test]
    fn join_rules() {
        assert!(!can_join("+", "+"));
        assert!(!can_join("-", "-"));
        assert!(!can_join("-", "--"));
        assert!(!can_join("/", "*"));
        assert!(!can_join("/", "/"));
        assert!(!can_join("a", "b"));
        assert!(!can_join("1", "u"));
        assert!(!can_join("1.", "e5"));
        assert!(!can_join("1.", ".x"));
        assert!(!can_join("<", "<="));
        assert!(!can_join("&", "&"));
        assert!(!can_join("return", "a"));
        assert!(can_join("return", ".5"));
        assert!(can_join("return", "-"));
        assert!(can_join("a", "+"));
        assert!(can_join("+", "a"));
        assert!(can_join(")", "{"));
        assert!(can_join("x", "."));
        assert!(can_join(".", "y"));
        assert!(!can_join("1e", "+"));
        assert!(can_join("0x1e", "+"));
    }
}
