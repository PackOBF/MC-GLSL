//! Abstract syntax tree.
//!
//! Design points (see `docs/ARCHITECTURE.md`):
//! * Preprocessor directives are AST nodes at the level where they occur
//!   (external declarations, statements, struct/block members).
//! * Conditional groups (`#if`/`#ifdef`/`#ifndef` ... `#endif`) are *structured*:
//!   a [`Conditional`] holds every branch, active or not. Nothing is evaluated.
//! * Imports (`#moj_import`, `#include`) are kept as directives, never flattened.
//! * Parentheses are not represented: the tree encodes precedence and the
//!   printer re-inserts the minimal parentheses.
//! * Every [`Ident`] and [`Expr`] carries a [`NodeId`] unique within its
//!   [`crate::Shader`], plus a [`Span`] into the original source, so later
//!   passes (symbol resolution, renaming) can attach side tables.

use crate::diag::Span;
use crate::lexer::Token;
use crate::literal::{FloatLit, IntLit};

/// Identifier of an AST node, unique within one parsed shader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
    pub id: NodeId,
}

// ---------------------------------------------------------------------------
// Preprocessor

/// A token inside a directive (macro body, `#if` condition, `#line` ...).
#[derive(Clone, Debug, PartialEq)]
pub struct PpToken {
    pub kind: PpTokenKind,
    pub text: String,
    pub span: Span,
    /// Whitespace preceded this token in the source.
    pub ws_before: bool,
    pub id: NodeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PpTokenKind {
    Ident,
    Number,
    Punct,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// Minecraft's `#moj_import`.
    MojImport,
    /// `#include` (Minecraft 1.21.11+/26.x, and GL_GOOGLE_include_directive).
    Include,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Directive {
    pub kind: DirectiveKind,
    /// Span of the directive line.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DirectiveKind {
    /// `#version 150 core`
    Version { number: String, profile: Option<String> },
    /// `#extension name : behavior`
    Extension { name: String, behavior: String },
    /// `#define NAME body` or `#define NAME(a, b) body`.
    Define { name: Ident, params: Option<Vec<Ident>>, body: Vec<PpToken> },
    Undef { name: Ident },
    /// `#moj_import <ns:path>` / `#include "path"`.
    Import { kind: ImportKind, angle: bool, path: String },
    /// `#include`/`#moj_import` whose operand is not a header name (macro form).
    ImportTokens { kind: ImportKind, tokens: Vec<PpToken> },
    Line { tokens: Vec<PpToken> },
    /// `#pragma ...`; text has comments removed and whitespace collapsed.
    Pragma { text: String },
    /// `#error ...`
    Error { text: String },
    /// Any other directive name. Preserved verbatim (normalized whitespace).
    Other { name: String, text: String },
}

/// Opening/continuation directive of a conditional branch.
#[derive(Clone, Debug, PartialEq)]
pub enum CondKind {
    If(Vec<PpToken>),
    Ifdef(Ident),
    Ifndef(Ident),
    Elif(Vec<PpToken>),
    Else,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CondBranch<T> {
    pub kind: CondKind,
    /// Span of the directive line that opens this branch.
    pub span: Span,
    pub body: BranchBody<T>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BranchBody<T> {
    /// The branch contains complete items of the surrounding context.
    Items(Vec<T>),
    /// The branch could not be parsed as items (e.g. `#if 0` with prose);
    /// its tokens are preserved verbatim. Analyses must treat identifiers
    /// in raw branches as opaque references.
    Raw(Vec<Token>),
}

/// A complete `#if ... #elif ... #else ... #endif` group.
#[derive(Clone, Debug, PartialEq)]
pub struct Conditional<T> {
    pub branches: Vec<CondBranch<T>>,
    /// Span of the `#endif` line.
    pub endif_span: Span,
}

// ---------------------------------------------------------------------------
// Translation unit

#[derive(Clone, Debug, PartialEq)]
pub enum ExternalItem {
    Directive(Directive),
    Conditional(Conditional<ExternalItem>),
    Declaration(Declaration),
    Function(FunctionDefinition),
    /// A stray `;` at file scope.
    Empty(Span),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionDefinition {
    pub prototype: FunctionPrototype,
    pub body: Block,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionPrototype {
    pub return_type: FullType,
    pub name: Ident,
    pub params: Vec<Param>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub qualifiers: Vec<Qualifier>,
    pub ty: TypeSpecifier,
    pub name: Option<Ident>,
    pub array: Option<ArraySpec>,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Types and qualifiers

#[derive(Clone, Debug, PartialEq)]
pub enum Qualifier {
    /// Any single-keyword qualifier: storage (`const in out inout uniform
    /// buffer shared attribute varying centroid sample patch`), interpolation
    /// (`flat smooth noperspective`), precision (`highp mediump lowp`),
    /// `invariant`, `precise`, memory qualifiers (`coherent volatile restrict
    /// readonly writeonly`).
    Keyword(String),
    Layout(Vec<LayoutQualifier>, Span),
    /// `subroutine` or `subroutine(T1, T2)`.
    Subroutine(Option<Vec<Ident>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutQualifier {
    /// Layout identifier (`shared` included, as an identifier).
    pub name: Ident,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FullType {
    pub qualifiers: Vec<Qualifier>,
    pub ty: TypeSpecifier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeSpecifier {
    pub kind: TypeKind,
    pub array: Option<ArraySpec>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeKind {
    /// A built-in type keyword (`float`, `vec4`, `sampler2D`, `void`, ...).
    Builtin(String),
    /// A user-defined type name (struct name or unexpanded macro).
    Named(Ident),
    Struct(Box<StructSpecifier>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructSpecifier {
    pub name: Option<Ident>,
    pub members: Vec<MemberItem>,
    pub span: Span,
}

/// An entry of a struct or interface block body.
#[derive(Clone, Debug, PartialEq)]
pub enum MemberItem {
    Member(StructMember),
    Directive(Directive),
    Conditional(Conditional<MemberItem>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructMember {
    pub ty: FullType,
    pub declarators: Vec<MemberDeclarator>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemberDeclarator {
    pub name: Ident,
    pub array: Option<ArraySpec>,
}

/// `[N][]...`; `None` for unsized dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct ArraySpec {
    pub dims: Vec<Option<Expr>>,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Declarations

#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub kind: DeclKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeclKind {
    /// `T a = x, b[2];` (possibly with zero declarators, e.g. `struct S {...};`).
    Variables { ty: FullType, declarators: Vec<Declarator> },
    /// `T f(params);`
    Prototype(FunctionPrototype),
    /// `precision highp float;`
    Precision { precision: String, ty: TypeSpecifier },
    /// `layout(std140) uniform Name { ... } instance[N];`
    Block {
        qualifiers: Vec<Qualifier>,
        name: Ident,
        members: Vec<MemberItem>,
        instance: Option<(Ident, Option<ArraySpec>)>,
    },
    /// `layout(...) in;`
    QualifierOnly(Vec<Qualifier>),
    /// `invariant gl_Position, x;` (qualifiers applied to existing names).
    Redeclare { qualifiers: Vec<Qualifier>, names: Vec<Ident> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Declarator {
    pub name: Ident,
    pub array: Option<ArraySpec>,
    pub init: Option<Initializer>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Initializer {
    Expr(Expr),
    /// `{ a, b, }` (trailing comma is not semantically meaningful and not kept).
    List(Vec<Initializer>, Span),
}

// ---------------------------------------------------------------------------
// Statements

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    Declaration(Declaration),
    Expr(Expr),
    /// `;`
    Empty,
    Block(Block),
    If { cond: Expr, then: Box<Stmt>, els: Option<Box<Stmt>> },
    Switch { expr: Expr, body: Block },
    Case(Expr),
    Default,
    While { cond: Box<Condition>, body: Box<Stmt> },
    DoWhile { body: Box<Stmt>, cond: Expr },
    For { init: Box<Stmt>, cond: Option<Box<Condition>>, step: Option<Box<Expr>>, body: Box<Stmt> },
    Break,
    Continue,
    Return(Option<Expr>),
    Discard,
    Directive(Directive),
    Conditional(Conditional<Stmt>),
}

/// Loop condition: an expression or `T name = init`.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    Expr(Expr),
    Decl { ty: FullType, name: Ident, init: Initializer },
}

// ---------------------------------------------------------------------------
// Expressions

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// Explicit parentheses observable by preprocessing, including macro arguments.
    pub grouping: usize,
    /// All explicit pairs in the input, for callers resolving imports after parsing.
    pub source_grouping: usize,
    /// Preserve the original literal spelling in a possible macro argument.
    pub macro_argument: bool,
    pub kind: ExprKind,
    pub span: Span,
    pub id: NodeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Plus,
    Minus,
    Not,
    BitNot,
    PreInc,
    PreDec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PostfixOp {
    Inc,
    Dec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Mul,
    Div,
    Mod,
    Add,
    Sub,
    Shl,
    Shr,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    BitAnd,
    BitXor,
    BitOr,
    And,
    Xor,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssignOp {
    Assign,
    Mul,
    Div,
    Mod,
    Add,
    Sub,
    Shl,
    Shr,
    And,
    Xor,
    Or,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Callee {
    /// Function name or user type constructor (not distinguished syntactically).
    Name(Ident),
    /// Built-in type constructor or array constructor (`vec4(...)`, `float[2](...)`).
    Type(Box<TypeSpecifier>),
    /// Method call: `expr.length()`.
    Method(Box<Expr>, Ident),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Ident(Ident),
    Int(IntLit),
    Float(FloatLit),
    Bool(bool),
    Unary(UnaryOp, Box<Expr>),
    Postfix(PostfixOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Assign(AssignOp, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `a, b`
    Comma(Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    /// Member access or swizzle.
    Field(Box<Expr>, Ident),
    Call { callee: Callee, args: Vec<Expr> },
}

impl UnaryOp {
    pub fn as_str(self) -> &'static str {
        match self {
            UnaryOp::Plus => "+",
            UnaryOp::Minus => "-",
            UnaryOp::Not => "!",
            UnaryOp::BitNot => "~",
            UnaryOp::PreInc => "++",
            UnaryOp::PreDec => "--",
        }
    }
}

impl PostfixOp {
    pub fn as_str(self) -> &'static str {
        match self {
            PostfixOp::Inc => "++",
            PostfixOp::Dec => "--",
        }
    }
}

impl BinaryOp {
    pub fn as_str(self) -> &'static str {
        use BinaryOp::*;
        match self {
            Mul => "*",
            Div => "/",
            Mod => "%",
            Add => "+",
            Sub => "-",
            Shl => "<<",
            Shr => ">>",
            Lt => "<",
            Gt => ">",
            Le => "<=",
            Ge => ">=",
            Eq => "==",
            Ne => "!=",
            BitAnd => "&",
            BitXor => "^",
            BitOr => "|",
            And => "&&",
            Xor => "^^",
            Or => "||",
        }
    }

    /// Binding strength (higher binds tighter). All binary operators are left-associative.
    pub fn precedence(self) -> u8 {
        use BinaryOp::*;
        match self {
            Mul | Div | Mod => 14,
            Add | Sub => 13,
            Shl | Shr => 12,
            Lt | Gt | Le | Ge => 11,
            Eq | Ne => 10,
            BitAnd => 9,
            BitXor => 8,
            BitOr => 7,
            And => 6,
            Xor => 5,
            Or => 4,
        }
    }

    pub fn from_token(s: &str) -> Option<BinaryOp> {
        use BinaryOp::*;
        Some(match s {
            "*" => Mul,
            "/" => Div,
            "%" => Mod,
            "+" => Add,
            "-" => Sub,
            "<<" => Shl,
            ">>" => Shr,
            "<" => Lt,
            ">" => Gt,
            "<=" => Le,
            ">=" => Ge,
            "==" => Eq,
            "!=" => Ne,
            "&" => BitAnd,
            "^" => BitXor,
            "|" => BitOr,
            "&&" => And,
            "^^" => Xor,
            "||" => Or,
            _ => return None,
        })
    }
}

impl AssignOp {
    pub fn as_str(self) -> &'static str {
        use AssignOp::*;
        match self {
            Assign => "=",
            Mul => "*=",
            Div => "/=",
            Mod => "%=",
            Add => "+=",
            Sub => "-=",
            Shl => "<<=",
            Shr => ">>=",
            And => "&=",
            Xor => "^=",
            Or => "|=",
        }
    }

    pub fn from_token(s: &str) -> Option<AssignOp> {
        use AssignOp::*;
        Some(match s {
            "=" => Assign,
            "*=" => Mul,
            "/=" => Div,
            "%=" => Mod,
            "+=" => Add,
            "-=" => Sub,
            "<<=" => Shl,
            ">>=" => Shr,
            "&=" => And,
            "^=" => Xor,
            "|=" => Or,
            _ => return None,
        })
    }
}

/// Precedence levels used by the printer.
pub mod prec {
    pub const COMMA: u8 = 1;
    pub const ASSIGN: u8 = 2;
    pub const TERNARY: u8 = 3;
    pub const LOGICAL_OR: u8 = 4;
    pub const UNARY: u8 = 15;
    pub const POSTFIX: u8 = 16;
}

impl Expr {
    pub fn precedence(&self) -> u8 {
        match &self.kind {
            ExprKind::Comma(..) => prec::COMMA,
            ExprKind::Assign(..) => prec::ASSIGN,
            ExprKind::Ternary(..) => prec::TERNARY,
            ExprKind::Binary(op, ..) => op.precedence(),
            ExprKind::Unary(..) => prec::UNARY,
            _ => prec::POSTFIX,
        }
    }
}
