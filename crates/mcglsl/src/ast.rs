//! Abstract syntax tree.
//!
//! Design points (see `docs/ARCHITECTURE.md`):
//! * Preprocessor directives are AST nodes at the level where they occur
//!   (external declarations, statements, struct/block members).
//! * Conditional groups (`#if`/`#ifdef`/`#ifndef` ... `#endif`) are *structured*:
//!   a [`Conditional`] holds every branch, active or not. Nothing is evaluated.
//! * Imports (`#moj_import`, `#include`) are kept as directives, never flattened.
//! * The tree encodes expression precedence. Grouping metadata lets the
//!   printer retain explicit parentheses where preprocessing can observe them.
//! * Every [`Ident`] and [`Expr`] carries a [`NodeId`] unique within its
//!   [`crate::Shader`], plus a [`Span`] into the original source, so later
//!   passes (symbol resolution, renaming) can attach side tables.

use crate::diag::Span;
use crate::lexer::Token;
use crate::literal::{FloatLit, IntLit};

/// Identifier of an AST node, unique within one parsed shader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

/// An identifier with its source location and AST identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    /// Identifier spelling.
    pub name: String,
    /// Source span of this node.
    pub span: Span,
    /// Node identity within the shader.
    pub id: NodeId,
}

// ---------------------------------------------------------------------------
// Preprocessor

/// A token inside a directive (macro body, `#if` condition, `#line` ...).
#[derive(Clone, Debug, PartialEq)]
pub struct PpToken {
    /// Lexical class of the preprocessing token.
    pub kind: PpTokenKind,
    /// Original token spelling.
    pub text: String,
    /// Source span of this node.
    pub span: Span,
    /// Whitespace preceded this token in the source.
    pub ws_before: bool,
    /// Node identity within the shader.
    pub id: NodeId,
}

/// Lexical classes used in preprocessing directives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PpTokenKind {
    /// Identifier.
    Ident,
    /// Preprocessing number.
    Number,
    /// Punctuator.
    Punct,
    /// Other token, such as a quoted string.
    Other,
}

/// Directive spelling used for an import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportKind {
    /// Minecraft's `#moj_import`.
    MojImport,
    /// `#include` (used by Minecraft 26.3 and GL_GOOGLE_include_directive).
    Include,
}

/// A preprocessing directive in its surrounding AST.
#[derive(Clone, Debug, PartialEq)]
pub struct Directive {
    /// Parsed form of the directive.
    pub kind: DirectiveKind,
    /// Span of the directive line.
    pub span: Span,
}

/// The supported forms of individual preprocessing directives.
#[derive(Clone, Debug, PartialEq)]
pub enum DirectiveKind {
    /// `#version 150 core`
    Version {
        /// GLSL version number as written.
        number: String,
        /// Profile name when specified.
        profile: Option<String>,
    },
    /// `#extension name : behavior`
    Extension {
        /// Extension name.
        name: String,
        /// Requested behavior, such as require or enable.
        behavior: String,
    },
    /// `#define NAME body` or `#define NAME(a, b) body`.
    Define {
        /// Macro name.
        name: Ident,
        /// Parameter list for a function-like macro, or None for an object-like macro.
        params: Option<Vec<Ident>>,
        /// Replacement tokens.
        body: Vec<PpToken>,
    },
    /// Remove a macro definition.
    Undef {
        /// Macro name.
        name: Ident,
    },
    /// `#moj_import <ns:path>` / `#include "path"`.
    Import {
        /// Kind of import directive.
        kind: ImportKind,
        /// Whether the header name used angle brackets.
        angle: bool,
        /// Header path without its delimiters.
        path: String,
    },
    /// `#include`/`#moj_import` whose operand is not a header name (macro form).
    ImportTokens {
        /// Kind of import directive.
        kind: ImportKind,
        /// Unexpanded operand tokens.
        tokens: Vec<PpToken>,
    },
    /// Set the logical source line and optionally its source identifier.
    Line {
        /// Directive operands.
        tokens: Vec<PpToken>,
    },
    /// `#pragma ...`; text has comments removed and whitespace collapsed.
    Pragma {
        /// Normalized pragma body.
        text: String,
    },
    /// `#error ...`
    Error {
        /// Diagnostic text from the directive.
        text: String,
    },
    /// Any other directive name. Preserved verbatim (normalized whitespace).
    Other {
        /// Directive name without the hash.
        name: String,
        /// Normalized directive body.
        text: String,
    },
}

/// Opening/continuation directive of a conditional branch.
#[derive(Clone, Debug, PartialEq)]
pub enum CondKind {
    /// Expression-based #if opener.
    If(Vec<PpToken>),
    /// Macro-defined #ifdef opener.
    Ifdef(Ident),
    /// Macro-undefined #ifndef opener.
    Ifndef(Ident),
    /// Expression-based #elif continuation.
    Elif(Vec<PpToken>),
    /// Unconditional #else continuation.
    Else,
}

/// One branch of a preprocessing conditional.
#[derive(Clone, Debug, PartialEq)]
pub struct CondBranch<T> {
    /// Kind and operands of the opening directive.
    pub kind: CondKind,
    /// Span of the directive line that opens this branch.
    pub span: Span,
    /// Branch contents.
    pub body: BranchBody<T>,
}

/// Parsed or opaque contents of a preprocessing branch.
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
    /// Branches in their original order.
    pub branches: Vec<CondBranch<T>>,
    /// Span of the `#endif` line.
    pub endif_span: Span,
}

// ---------------------------------------------------------------------------
// Translation unit

/// An item at translation unit scope.
#[derive(Clone, Debug, PartialEq)]
pub enum ExternalItem {
    /// A standalone preprocessing directive.
    Directive(Directive),
    /// A preprocessing conditional over file-scope items.
    Conditional(Conditional<ExternalItem>),
    /// A declaration at file scope.
    Declaration(Declaration),
    /// A function definition with a body.
    Function(FunctionDefinition),
    /// A macro-call-headed block in an include fragment, e.g.
    /// `TEXT_EFFECT(rgb(255, 0, 0)) { apply_shake(); }`.
    MacroBlock(MacroBlock),
    /// A stray `;` at file scope.
    Empty(Span),
}

/// A macro invocation followed by a statement block (used in statement-fragment
/// include files).
#[derive(Clone, Debug, PartialEq)]
pub struct MacroBlock {
    /// Macro name.
    pub name: Ident,
    /// Macro call arguments.
    pub args: Vec<Expr>,
    /// Following block body.
    pub body: Block,
    /// Source span of this node.
    pub span: Span,
}

/// A function signature and its implementation.
#[derive(Clone, Debug, PartialEq)]
pub struct FunctionDefinition {
    /// Return type, name and parameter list.
    pub prototype: FunctionPrototype,
    /// Function body.
    pub body: Block,
    /// Source span of this node.
    pub span: Span,
}

/// A function signature used by a declaration or definition.
#[derive(Clone, Debug, PartialEq)]
pub struct FunctionPrototype {
    /// Qualified function return type.
    pub return_type: FullType,
    /// Function name.
    pub name: Ident,
    /// Parameters in declaration order.
    pub params: Vec<Param>,
    /// Source span of this node.
    pub span: Span,
}

/// One entry in a function's parameter list.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// Parameter qualifiers such as in, out or const.
    pub qualifiers: Vec<Qualifier>,
    /// The underlying type specifier.
    pub ty: TypeSpecifier,
    /// Parameter name when present.
    pub name: Option<Ident>,
    /// Array dimensions following the parameter name.
    pub array: Option<ArraySpec>,
    /// Source span of this node.
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Types and qualifiers

/// Storage, interpolation, precision, layout or other type qualifiers.
#[derive(Clone, Debug, PartialEq)]
pub enum Qualifier {
    /// Any single-keyword qualifier: storage (`const in out inout uniform
    /// buffer shared attribute varying centroid sample patch`), interpolation
    /// (`flat smooth noperspective`), precision (`highp mediump lowp`),
    /// `invariant`, `precise`, memory qualifiers (`coherent volatile restrict
    /// readonly writeonly`).
    Keyword(String),
    /// A layout qualifier list and its source span.
    Layout(Vec<LayoutQualifier>, Span),
    /// `subroutine` or `subroutine(T1, T2)`.
    Subroutine(Option<Vec<Ident>>),
}

/// One entry in a layout qualifier list.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutQualifier {
    /// Layout identifier (`shared` included, as an identifier).
    pub name: Ident,
    /// Value assigned to this layout qualifier, when present.
    pub value: Option<Expr>,
}

/// A type specifier together with its qualifiers.
#[derive(Clone, Debug, PartialEq)]
pub struct FullType {
    /// Type qualifiers in source order.
    pub qualifiers: Vec<Qualifier>,
    /// The underlying type specifier.
    pub ty: TypeSpecifier,
}

/// A type name or struct definition with optional type-level array dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeSpecifier {
    /// Base form of the type.
    pub kind: TypeKind,
    /// Array dimensions following the base type.
    pub array: Option<ArraySpec>,
    /// Source span of this node.
    pub span: Span,
}

/// The base form of a type specifier.
#[derive(Clone, Debug, PartialEq)]
pub enum TypeKind {
    /// A built-in type keyword (`float`, `vec4`, `sampler2D`, `void`, ...).
    Builtin(String),
    /// A user-defined type name (struct name or unexpanded macro).
    Named(Ident),
    /// An inline structure type definition.
    Struct(Box<StructSpecifier>),
}

/// A named or anonymous structure type definition.
#[derive(Clone, Debug, PartialEq)]
pub struct StructSpecifier {
    /// Struct name when explicitly declared.
    pub name: Option<Ident>,
    /// Body items in source order.
    pub members: Vec<MemberItem>,
    /// Source span of this node.
    pub span: Span,
}

/// An entry of a struct or interface block body.
#[derive(Clone, Debug, PartialEq)]
pub enum MemberItem {
    /// A member declaration.
    Member(StructMember),
    /// A standalone preprocessing directive.
    Directive(Directive),
    /// A preprocessing conditional over member items.
    Conditional(Conditional<MemberItem>),
}

/// A member declaration with a shared type and one or more declarators.
#[derive(Clone, Debug, PartialEq)]
pub struct StructMember {
    /// Qualified type shared by the declarators.
    pub ty: FullType,
    /// Members declared by this declaration, in source order.
    pub declarators: Vec<MemberDeclarator>,
    /// Source span of this node.
    pub span: Span,
}

/// One named member within a member declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberDeclarator {
    /// Member name.
    pub name: Ident,
    /// Array dimensions following this member name.
    pub array: Option<ArraySpec>,
}

/// `[N][]...`; `None` for unsized dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct ArraySpec {
    /// Dimensions from left to right, with None for an unsized dimension.
    pub dims: Vec<Option<Expr>>,
    /// Source span of this node.
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Declarations

/// A declaration with its source range.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    /// Syntactic form of the declaration.
    pub kind: DeclKind,
    /// Source span of this node.
    pub span: Span,
}

/// Syntactic forms of GLSL declarations.
#[derive(Clone, Debug, PartialEq)]
pub enum DeclKind {
    /// `T a = x, b[2];` (possibly with zero declarators, e.g. `struct S {...};`).
    Variables {
        /// Qualified type shared by the declarators.
        ty: FullType,
        /// Variables in declaration order.
        declarators: Vec<Declarator>,
    },
    /// `T f(params);`
    Prototype(FunctionPrototype),
    /// `precision highp float;`
    Precision {
        /// Requested default precision.
        precision: String,
        /// Type to which the precision applies.
        ty: TypeSpecifier,
    },
    /// `layout(std140) uniform Name { ... } instance[N];`
    Block {
        /// Storage and layout qualifiers for the block.
        qualifiers: Vec<Qualifier>,
        /// Interface block name.
        name: Ident,
        /// Member declarations and directives in source order.
        members: Vec<MemberItem>,
        /// Optional instance name and any array dimensions following it.
        instance: Option<(Ident, Option<ArraySpec>)>,
    },
    /// `layout(...) in;`
    QualifierOnly(Vec<Qualifier>),
    /// `invariant gl_Position, x;` (qualifiers applied to existing names).
    Redeclare {
        /// Qualifiers applied to the existing declarations.
        qualifiers: Vec<Qualifier>,
        /// Previously declared names in source order.
        names: Vec<Ident>,
    },
}

/// One variable within a declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct Declarator {
    /// Variable name.
    pub name: Ident,
    /// Array dimensions following this variable name.
    pub array: Option<ArraySpec>,
    /// Initial value, when explicitly provided.
    pub init: Option<Initializer>,
}

/// An initial value expressed as GLSL syntax.
#[derive(Clone, Debug, PartialEq)]
pub enum Initializer {
    /// Single expression initializer.
    Expr(Expr),
    /// `{ a, b, }` (trailing comma is not semantically meaningful and not kept).
    List(Vec<Initializer>, Span),
}

// ---------------------------------------------------------------------------
// Statements

/// A brace-delimited sequence of statements.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Statements in source order.
    pub stmts: Vec<Stmt>,
    /// Source span of this node.
    pub span: Span,
}

/// A statement with its source range.
#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    /// Syntactic form of the statement.
    pub kind: StmtKind,
    /// Source span of this node.
    pub span: Span,
}

/// Statement forms, including directives at statement boundaries.
#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    /// A local declaration.
    Declaration(Declaration),
    /// An expression evaluated as a statement.
    Expr(Expr),
    /// `;`
    Empty,
    /// A brace-delimited statement block.
    Block(Block),
    /// Conditional statement.
    If {
        /// Condition expression.
        cond: Expr,
        /// Statement for the true branch.
        then: Box<Stmt>,
        /// Optional statement for the false branch.
        els: Option<Box<Stmt>>,
    },
    /// Switch statement.
    Switch {
        /// Selector expression.
        expr: Expr,
        /// Body containing labels and statements.
        body: Block,
    },
    /// A case label with its value expression.
    Case(Expr),
    /// The default label of a switch.
    Default,
    /// Pre-test loop.
    While {
        /// Condition evaluated before each iteration.
        cond: Box<Condition>,
        /// Loop body.
        body: Box<Stmt>,
    },
    /// Post-test loop.
    DoWhile {
        /// Loop body.
        body: Box<Stmt>,
        /// Condition evaluated after each iteration.
        cond: Expr,
    },
    /// For loop.
    For {
        /// Initialization statement, possibly empty.
        init: Box<Stmt>,
        /// Optional continuation condition.
        cond: Option<Box<Condition>>,
        /// Optional expression evaluated after each iteration.
        step: Option<Box<Expr>>,
        /// Loop body.
        body: Box<Stmt>,
    },
    /// Exit the enclosing loop or switch.
    Break,
    /// Continue the enclosing loop.
    Continue,
    /// Return from the current function with an optional value.
    Return(Option<Expr>),
    /// Discard the current fragment.
    Discard,
    /// A standalone preprocessing directive.
    Directive(Directive),
    /// A preprocessing conditional over statements.
    Conditional(Conditional<Stmt>),
}

/// Loop condition: an expression or `T name = init`.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// Condition evaluated as an expression.
    Expr(Expr),
    /// Condition expressed as a declaration.
    Decl {
        /// Qualified type of the declared variable.
        ty: FullType,
        /// Declared variable name.
        name: Ident,
        /// Initializer that supplies the condition value.
        init: Initializer,
    },
}

// ---------------------------------------------------------------------------
// Expressions

/// An expression with source and preprocessing metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// Explicit parentheses observable by preprocessing, including macro arguments.
    pub grouping: usize,
    /// All explicit pairs in the input, for callers resolving imports after parsing.
    pub source_grouping: usize,
    /// Preserve the original literal spelling in a possible macro argument.
    pub macro_argument: bool,
    /// Syntactic form of the expression.
    pub kind: ExprKind,
    /// Source span of this node.
    pub span: Span,
    /// Node identity within the shader.
    pub id: NodeId,
}

/// Prefix unary operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    /// The `+` operator.
    Plus,
    /// The `-` operator.
    Minus,
    /// The `!` operator.
    Not,
    /// The `~` operator.
    BitNot,
    /// The `++` operator.
    PreInc,
    /// The `--` operator.
    PreDec,
}

/// Postfix update operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PostfixOp {
    /// The `++` operator.
    Inc,
    /// The `--` operator.
    Dec,
}

/// Binary operators, excluding assignments and the comma operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// The `*` operator.
    Mul,
    /// The `/` operator.
    Div,
    /// The `%` operator.
    Mod,
    /// The `+` operator.
    Add,
    /// The `-` operator.
    Sub,
    /// The `<<` operator.
    Shl,
    /// The `>>` operator.
    Shr,
    /// The `<` operator.
    Lt,
    /// The `>` operator.
    Gt,
    /// The `<=` operator.
    Le,
    /// The `>=` operator.
    Ge,
    /// The `==` operator.
    Eq,
    /// The `!=` operator.
    Ne,
    /// The `&` operator.
    BitAnd,
    /// The `^` operator.
    BitXor,
    /// The `|` operator.
    BitOr,
    /// The `&&` operator.
    And,
    /// The `^^` operator.
    Xor,
    /// The `||` operator.
    Or,
}

/// Simple and compound assignment operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AssignOp {
    /// The `=` operator.
    Assign,
    /// The `*=` operator.
    Mul,
    /// The `/=` operator.
    Div,
    /// The `%=` operator.
    Mod,
    /// The `+=` operator.
    Add,
    /// The `-=` operator.
    Sub,
    /// The `<<=` operator.
    Shl,
    /// The `>>=` operator.
    Shr,
    /// The `&=` operator.
    And,
    /// The `^=` operator.
    Xor,
    /// The `|=` operator.
    Or,
}

/// The target of a call expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Callee {
    /// Function name or user type constructor (not distinguished syntactically).
    Name(Ident),
    /// Built-in type constructor or array constructor (`vec4(...)`, `float[2](...)`).
    Type(Box<TypeSpecifier>),
    /// Method call: `expr.length()`.
    Method(Box<Expr>, Ident),
}

/// Expression forms and their operands.
#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    /// An identifier expression.
    Ident(Ident),
    /// An integer literal.
    Int(IntLit),
    /// A floating-point literal.
    Float(FloatLit),
    /// A Boolean literal.
    Bool(bool),
    /// A prefix operation and its operand.
    Unary(UnaryOp, Box<Expr>),
    /// A postfix operation and its operand.
    Postfix(PostfixOp, Box<Expr>),
    /// A binary operation with left and right operands.
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// An assignment with destination and value operands.
    Assign(AssignOp, Box<Expr>, Box<Expr>),
    /// A conditional expression in condition, true-arm, false-arm order.
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `a, b`
    Comma(Box<Expr>, Box<Expr>),
    /// An indexed expression with base and index operands.
    Index(Box<Expr>, Box<Expr>),
    /// Member access or swizzle.
    Field(Box<Expr>, Ident),
    /// Function, constructor or method call.
    Call {
        /// Call target.
        callee: Callee,
        /// Arguments in source order.
        args: Vec<Expr>,
    },
}

impl UnaryOp {
    /// Return the GLSL token spelling for this operator.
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
    /// Return the GLSL token spelling for this operator.
    pub fn as_str(self) -> &'static str {
        match self {
            PostfixOp::Inc => "++",
            PostfixOp::Dec => "--",
        }
    }
}

impl BinaryOp {
    /// Return the GLSL token spelling for this operator.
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

    /// Decode a binary operator from its token spelling.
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
    /// Return the GLSL token spelling for this operator.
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

    /// Decode an assignment operator from its token spelling.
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
    /// Comma operator precedence.
    pub const COMMA: u8 = 1;
    /// Assignment operator precedence.
    pub const ASSIGN: u8 = 2;
    /// Conditional operator precedence.
    pub const TERNARY: u8 = 3;
    /// Logical OR precedence.
    pub const LOGICAL_OR: u8 = 4;
    /// Prefix unary operator precedence.
    pub const UNARY: u8 = 15;
    /// Postfix operator precedence.
    pub const POSTFIX: u8 = 16;
}

impl Expr {
    /// Binding strength of this expression. Higher values bind more tightly.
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
