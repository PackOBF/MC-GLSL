//! Structured diagnostics.

use std::fmt;

/// A byte range in the original source text of one file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    /// Inclusive start byte offset.
    pub start: u32,
    /// Exclusive end byte offset.
    pub end: u32,
}

impl Span {
    /// Zero-length span at the start of the source, used for synthetic nodes.
    pub const DUMMY: Span = Span { start: 0, end: 0 };

    /// Create a half-open span from two byte offsets.
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32 }
    }

    /// Smallest span covering both.
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }

    /// Length in bytes.
    pub fn len(self) -> usize {
        (self.end - self.start) as usize
    }

    /// Return whether the span contains no bytes.
    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }
}

/// Maps byte offsets to 1-based line/column numbers.
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    line_starts: Vec<u32>,
    len: u32,
}

impl LineIndex {
    /// Index line starts in the supplied source.
    pub fn new(src: &str) -> LineIndex {
        let mut line_starts = vec![0u32];
        let b = src.as_bytes();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'\n' => line_starts.push(i as u32 + 1),
                b'\r' => {
                    if i + 1 < b.len() && b[i + 1] == b'\n' {
                        i += 1;
                    }
                    line_starts.push(i as u32 + 1);
                }
                _ => {}
            }
            i += 1;
        }
        LineIndex { line_starts, len: b.len() as u32 }
    }

    /// 1-based (line, column). Columns count bytes.
    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let offset = offset.min(self.len);
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        (line as u32 + 1, offset - self.line_starts[line] + 1)
    }

    /// Number of indexed source lines.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }
}

/// Importance of a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// An error reported by a processing stage.
    Error,
    /// A non-fatal problem.
    Warning,
    /// Supplemental information.
    Note,
}

impl Severity {
    /// Lowercase severity name for display and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// What kind of problem a diagnostic describes.
///
/// Parsing can report lexical, syntactic, preprocessing, unsupported and
/// Minecraft diagnostics. Semantic and linking diagnostics come from
/// explicit validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    /// Tokenization and literal spelling errors.
    Lexical,
    /// GLSL grammar errors.
    Syntactic,
    /// Preprocessor syntax or expansion errors.
    Preprocessing,
    /// Semantic errors within a shader stage.
    Semantic,
    /// Interface errors across linked stages.
    Linking,
    /// Minecraft-specific compatibility or configuration issues.
    Minecraft,
    /// A valid construct this implementation does not (yet) handle.
    Unsupported,
    /// Include resolution / IO problems.
    Io,
}

impl Category {
    /// Lowercase category name for display and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Lexical => "lexical",
            Category::Syntactic => "syntactic",
            Category::Preprocessing => "preprocessing",
            Category::Semantic => "semantic",
            Category::Linking => "linking",
            Category::Minecraft => "minecraft",
            Category::Unsupported => "unsupported",
            Category::Io => "io",
        }
    }
}

/// Resolved location of a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// Source path or resource id, when known.
    pub path: Option<String>,
    /// Half-open byte range in the original source.
    pub span: Span,
    /// 1-based.
    pub line: u32,
    /// 1-based, in bytes.
    pub column: u32,
    /// One-based line of the exclusive end position.
    pub end_line: u32,
    /// One-based byte column of the exclusive end position.
    pub end_column: u32,
}

/// Where a diagnostic was reached through (include chain or macro expansion).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextFrame {
    /// e.g. "included from", "imported from", "in expansion of macro".
    pub kind: String,
    /// Source location where this expansion originated.
    pub location: Location,
}

/// One error, warning or note with optional source and expansion context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Importance of the diagnostic.
    pub severity: Severity,
    /// Processing phase or subsystem that reported the issue.
    pub category: Category,
    /// Stable machine-readable code, e.g. `unexpected-token`.
    pub code: &'static str,
    /// Human-readable description.
    pub message: String,
    /// Primary source location, when known.
    pub location: Option<Location>,
    /// Additional diagnostics that explain the primary issue.
    pub related: Vec<Diagnostic>,
    /// Include or macro expansion frames associated with the issue.
    pub context: Vec<ContextFrame>,
}

impl Diagnostic {
    /// Create a diagnostic without source or expansion context.
    pub fn new(severity: Severity, category: Category, code: &'static str, message: impl Into<String>) -> Self {
        Diagnostic {
            severity,
            category,
            code,
            message: message.into(),
            location: None,
            related: Vec::new(),
            context: Vec::new(),
        }
    }

    /// Create an error diagnostic.
    pub fn error(category: Category, code: &'static str, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, category, code, message)
    }

    /// Create a warning diagnostic.
    pub fn warning(category: Category, code: &'static str, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, category, code, message)
    }

    /// Set the primary source location.
    pub fn with_location(mut self, loc: Location) -> Self {
        self.location = Some(loc);
        self
    }

    /// Append a related diagnostic.
    pub fn with_related(mut self, d: Diagnostic) -> Self {
        self.related.push(d);
        self
    }

    /// Return whether this diagnostic is an error.
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(loc) = &self.location {
            write!(f, "{}:{}:{}: ", loc.path.as_deref().unwrap_or("<input>"), loc.line, loc.column)?;
        }
        write!(f, "{} [{}/{}]: {}", self.severity.as_str(), self.category.as_str(), self.code, self.message)?;
        for c in &self.context {
            write!(
                f,
                "\n  {} {}:{}:{}",
                c.kind,
                c.location.path.as_deref().unwrap_or("<input>"),
                c.location.line,
                c.location.column
            )?;
        }
        for r in &self.related {
            write!(f, "\n  {r}")?;
        }
        Ok(())
    }
}

/// Helper that turns spans into [`Location`]s for one file.
#[derive(Clone, Debug)]
pub struct Locator<'a> {
    /// Source path or resource id to attach to locations.
    pub path: Option<&'a str>,
    /// Line index for the same source text as the spans.
    pub index: &'a LineIndex,
}

impl Locator<'_> {
    /// Convert a byte span into a source location.
    pub fn locate(&self, span: Span) -> Location {
        let (line, column) = self.index.line_col(span.start);
        let (end_line, end_column) = self.index.line_col(span.end);
        Location { path: self.path.map(str::to_owned), span, line, column, end_line, end_column }
    }
}

/// A list of diagnostics, returned when parsing fails.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics(pub Vec<Diagnostic>);

impl Diagnostics {
    /// Return whether any diagnostic is an error.
    pub fn has_errors(&self) -> bool {
        self.0.iter().any(Diagnostic::is_error)
    }
    /// Iterate through the stored diagnostics in order.
    pub fn iter(&self) -> std::slice::Iter<'_, Diagnostic> {
        self.0.iter()
    }
}

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{d}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}
