// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Every kind of token and node in a Dovy syntax tree.
//!
//! Tokens come first, then nodes. A few punctuation tokens (`>=`, `>>`,
//! `>>=`, `?.`, `?[`, `??`, `??=`) are never produced by the lexer: the
//! parser glues them from adjacent single-character tokens, because their
//! meaning depends on context (`List<List<Int>>`, `String?.trim()`).

macro_rules! syntax_kinds {
    (
        tokens { $($tok:ident),* $(,)? }
        keywords { $($kw:ident = $kw_text:literal),* $(,)? }
        contextual { $($ckw:ident = $ckw_text:literal),* $(,)? }
        nodes { $($node:ident),* $(,)? }
    ) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        #[repr(u16)]
        pub enum SyntaxKind {
            $($tok,)*
            $($kw,)*
            $($ckw,)*
            $($node,)*
            #[doc(hidden)]
            __LAST,
        }

        impl SyntaxKind {
            /// The reserved word spelled `text`, if there is one.
            pub fn from_keyword(text: &str) -> Option<SyntaxKind> {
                match text {
                    $($kw_text => Some(SyntaxKind::$kw),)*
                    _ => None,
                }
            }

            /// The contextual word spelled `text`, if there is one. The lexer
            /// produces `IDENT` for these; the parser remaps the token where
            /// the word acts as a keyword.
            pub fn from_contextual_keyword(text: &str) -> Option<SyntaxKind> {
                match text {
                    $($ckw_text => Some(SyntaxKind::$ckw),)*
                    _ => None,
                }
            }

            pub fn is_keyword(self) -> bool {
                matches!(self, $(SyntaxKind::$kw)|*)
            }

            pub fn is_contextual_keyword(self) -> bool {
                matches!(self, $(SyntaxKind::$ckw)|*)
            }

            pub fn is_node(self) -> bool {
                matches!(self, $(SyntaxKind::$node)|*)
            }
        }
    };
}

syntax_kinds! {
    tokens {
        // Trivia
        WHITESPACE, NEWLINE, COMMENT, DOC_COMMENT,
        // Names and literals
        IDENT, INT_NUMBER, FLOAT_NUMBER, DURATION, CHAR, RAW_STRING,
        // String pieces: `"` text `$` ident `${` tokens `:` spec `}` `"`
        STR_OPEN, STR_TEXT, STR_CLOSE, STR_DOLLAR, INTERP_OPEN, INTERP_CLOSE, FORMAT_SPEC,
        // Brackets and separators
        L_PAREN, R_PAREN, L_BRACK, R_BRACK, L_BRACE, R_BRACE,
        COMMA, DOT, DOT2, DOT2_LT, DOT3, COLON, ARROW, AT, QUESTION, DOLLAR,
        // Operators
        PLUS, MINUS, STAR, STAR2, SLASH, PERCENT, AMP, PIPE, CARET, TILDE,
        LT, GT, LTEQ, SHL, EQ, EQ2, EQ3, NEQ, NEQ2,
        PLUS_EQ, MINUS_EQ, STAR_EQ, STAR2_EQ, SLASH_EQ, PERCENT_EQ, AT_EQ,
        AMP_EQ, PIPE_EQ, CARET_EQ, SHL_EQ,
        // Glued by the parser
        GTEQ, SHR, SHR_EQ, QUESTION_DOT, QUESTION_BRACK, QUESTION2, QUESTION2_EQ,
        // Anything the lexer could not make sense of
        ERROR,
        EOF,
    }
    keywords {
        AND_KW = "and", AS_KW = "as", ASSERT_KW = "assert", ASYNC_KW = "async",
        AWAIT_KW = "await", BREAK_KW = "break", CLASS_KW = "class", CONST_KW = "const",
        CONTINUE_KW = "continue", ELSE_KW = "else", ENUM_KW = "enum", EXTEND_KW = "extend",
        FALSE_KW = "false", FOR_KW = "for", FUN_KW = "fun", IF_KW = "if",
        IMPORT_KW = "import", IN_KW = "in", INOUT_KW = "inout", IS_KW = "is",
        LET_KW = "let", MATCH_KW = "match", MUT_KW = "mut", NOT_KW = "not",
        NULL_KW = "null", OR_KW = "or", OVERRIDE_KW = "override", INTERNAL_KW = "internal",
        PROTECTED_KW = "protected", PUB_KW = "pub", RETURN_KW = "return", SELF_KW = "self",
        SELF_TYPE_KW = "Self", STATIC_KW = "static", SUPER_KW = "super", THEN_KW = "then",
        TRAIT_KW = "trait", TRUE_KW = "true", UNSAFE_KW = "unsafe", VAR_KW = "var",
        WEAK_KW = "weak", WHERE_KW = "where", WHILE_KW = "while",
    }
    contextual {
        VALUE_KW = "value", TYPE_KW = "type", SHARED_KW = "shared", OPEN_KW = "open",
        BY_KW = "by", USE_KW = "use", GET_KW = "get", SET_KW = "set", INIT_KW = "init",
        LAZY_KW = "lazy", TEST_KW = "test", BENCH_KW = "bench", COMPTIME_KW = "comptime",
        ANNOTATION_KW = "annotation", ON_KW = "on", SELECT_KW = "select", AFTER_KW = "after",
        FROM_KW = "from", SEQ_KW = "seq", BLOCKING_KW = "blocking", DYN_KW = "dyn",
        READ_KW = "read", ANY_KW = "any", SOME_KW = "some",
        REQUIRES_KW = "requires", ENSURES_KW = "ensures",
        FACT_KW = "fact", DEPENDS_KW = "depends",
    }
    nodes {
        SOURCE_FILE,
        // Files and declarations
        IMPORT, IMPORT_NAMES, IMPORT_ALIAS, PATH, NAME, NAME_REF, ANNOTATION, VISIBILITY,
        FUN_DECL, MODIFIERS, RECEIVER, PARAM_LIST, PARAM, RET_TYPE, FUN_BODY,
        VALUE_DECL, CLASS_DECL, TRAIT_DECL, ENUM_DECL, EXTEND_DECL, TYPE_ALIAS,
        ANNOTATION_DECL, ANNOTATION_TARGETS, CONST_DECL, LET_DECL, TEST_DECL, BENCH_DECL,
        HEADER, FIELD, PARENTS, PARENT, DELEGATE, VARIANT_LIST, VARIANT, VARIANT_FIELD,
        BODY, BODY_FIELD, PROPERTY, SETTER, INIT_BLOCK,
        TYPE_PARAMS, TYPE_PARAM, BOUND, WHERE_CLAUSE, WHERE_PRED,
        CONTRACT,
        // Types
        PATH_TYPE, TYPE_ARGS, CONST_ARG, NULLABLE_TYPE, TUPLE_TYPE, FUN_TYPE, DYN_TYPE, ANY_TYPE, SOME_TYPE,
        SELF_TYPE,
        // Statements
        BLOCK, LOCAL_DECL, USE_STMT, ASSIGN_STMT, FOR_STMT, WHILE_STMT, ASSERT_STMT,
        EXPR_STMT, LABEL,
        // Expressions
        LITERAL, STRING_LIT, INTERP, FORMAT, PATH_EXPR, SELF_EXPR, SUPER_EXPR, PAREN_EXPR,
        TUPLE_EXPR, LIST_EXPR, MAP_EXPR, MAP_ENTRY, BLOCK_EXPR, LAMBDA, LAMBDA_PARAMS,
        LAMBDA_PARAM, IF_EXPR, ELSE_BRANCH, MATCH_EXPR, MATCH_ARM_LIST, MATCH_ARM, MATCH_GUARD,
        ASYNC_EXPR, AWAIT_EXPR, SELECT_EXPR, SELECT_ARM, RETURN_EXPR, BREAK_EXPR,
        CONTINUE_EXPR, UNSAFE_EXPR, COMPTIME_EXPR, SEQ_EXPR, BLOCKING_EXPR,
        BIN_EXPR, PREFIX_EXPR, CAST_EXPR, IS_EXPR, RANGE_EXPR,
        FIELD_EXPR, CALL_EXPR, GENERIC_EXPR, ARG_LIST, ARG, INDEX_EXPR, TRY_EXPR,
        // Patterns
        WILDCARD_PAT, LITERAL_PAT, RANGE_PAT, BIND_PAT, TYPE_PAT, PATH_PAT, CTOR_PAT,
        FIELD_PAT, TUPLE_PAT, LIST_PAT, REST_PAT, OR_PAT, EXPR_PAT,
        // `quote { ... }`: code an annotation generates (13.9), its tokens
        // kept as written
        QUOTE_EXPR,
        // `fact Loaded(path: String) depends path`, and the facts of a type,
        // `Customer[Loaded("orders")]` (13.6)
        FACT_DECL, FACT_DEPENDS, FACT_LIST, FACT_USE,
    }
}

use SyntaxKind::*;

impl SyntaxKind {
    pub fn is_trivia(self) -> bool {
        matches!(self, WHITESPACE | NEWLINE | COMMENT | DOC_COMMENT)
    }

    /// Tokens that may begin a line and still continue the statement of the
    /// line before ([chapter 1.7](../../../../spec/01-lexical.md)): member
    /// access, a binary operator, or a closing bracket. Operators that can
    /// also begin an expression or a pattern are excluded: `-`, `..`, `..<`
    /// and `is`. `@` is excluded too: at the start of a line it is always an
    /// annotation.
    pub fn continues_previous_line(self) -> bool {
        matches!(
            self,
            DOT | QUESTION
                | R_PAREN
                | R_BRACK
                | R_BRACE
                | PLUS
                | STAR
                | STAR2
                | SLASH
                | PERCENT
                | AMP
                | PIPE
                | CARET
                | LT
                | GT
                | LTEQ
                | SHL
                | EQ2
                | EQ3
                | NEQ
                | NEQ2
                | AND_KW
                | OR_KW
                | IN_KW
                | AS_KW
        )
    }
}

impl From<u16> for SyntaxKind {
    fn from(raw: u16) -> SyntaxKind {
        assert!(raw < SyntaxKind::__LAST as u16);
        // SAFETY: `SyntaxKind` is `repr(u16)` and `raw` is in range.
        unsafe { std::mem::transmute::<u16, SyntaxKind>(raw) }
    }
}

impl From<SyntaxKind> for rowan::SyntaxKind {
    fn from(kind: SyntaxKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

/// The rowan language tag for Dovy trees.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DovyLanguage {}

impl rowan::Language for DovyLanguage {
    type Kind = SyntaxKind;
    fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
        SyntaxKind::from(raw.0)
    }
    fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
        kind.into()
    }
}

pub type SyntaxNode = rowan::SyntaxNode<DovyLanguage>;
pub type SyntaxToken = rowan::SyntaxToken<DovyLanguage>;
pub type SyntaxElement = rowan::SyntaxElement<DovyLanguage>;
