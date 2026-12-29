# 22. Grammar

[Back to the index](../SPEC.md)

This grammar is **Locked** and **normative** for syntax ([chapter 25](25-semantics.md#251-normative-sources)). The parser is tested against it through the conformance suite, and a difference between the two is a defect to be fixed in whichever one is wrong, recorded in the decision log.

Notation: `[ x ]` optional, `{ x }` zero or more, `( a | b )` choice, `"x"` a token. `Sep` is a line break or a comma, as the context allows.

## 22.1 Files

```ebnf
File          = { Import } { TopDecl } ;
Script        = [ Shebang ] { Import } { TopDecl | Statement } ;     (* only the file given to `dovy run`; 18.7 *)
Shebang       = "#!" { any character except a line break } ;
Import        = { Annotation } [ "pub" ] "import"
                ( Path [ "." ( "{" Ident { "," Ident } "}" | "*" ) ] | Foreign StringLit )
                [ "as" Ident ] ;
Foreign       = "c" | "cpp" | "py" | "rust" | "java" | "js" | "wit" | "proto" | "openapi" | "sql" ;
Path          = Ident { "." Ident } ;

TopDecl       = { Annotation } [ Visibility ]
                ( FunDecl | ValueDecl | ClassDecl | TraitDecl | EnumDecl | ExtendDecl
                | ConstDecl | LetDecl | TypeAlias | AnnotationDecl | FactDecl | TestDecl | BenchDecl
                | Property ) ;     (* at the top level, only an extension property: get String.isBlank = ... *)
Annotation    = "@" Path [ "(" [ Args ] ")" ] ;
Visibility    = "pub" [ "(" "read" ")" ] | "internal" | "protected" ;
```

## 22.2 Types

```ebnf
ValueDecl     = "value" Ident [ TypeParams ] Header
                [ Parents ] [ Where ] [ Body ] ;
ClassDecl     = [ "shared" ] [ "open" ] "class" Ident [ TypeParams ] [ Header ]
                [ Parents ] [ Where ] [ Body ] ;
TraitDecl     = "trait" Ident [ TypeParams ] [ Header ] [ Parents ] [ Where ] [ Body ] ;
EnumDecl      = "enum" Ident [ TypeParams ] [ Parents ] "{" { Variant Sep } { Member } "}" ;
ExtendDecl    = "extend" [ TypeParams ] Type [ Parents ] [ Where ] Body ;
TypeAlias     = "type" Ident [ TypeParams ] "=" Type [ "where" Expr ] ;   (* 32.2; `it` names the value *)
AnnotationDecl= "annotation" Ident [ Header ] [ "on" Ident { "," Ident } ] [ Body ] ;
FactDecl      = "fact" Ident [ Header ] [ "on" Type ] [ "depends" Ident { "," Ident } ] ;   (* 13.6 *)

Header        = "(" [ Field { "," Field } [ "," ] ] ")" ;
Field         = { Annotation } [ Visibility ] [ "var" ] Ident ":" Type [ "=" Expr ] ;
Parents       = ":" Parent { "," Parent } ;
Parent        = Type [ "(" [ Args ] ")" ] [ "by" Expr ] ;
Variant       = { Annotation } Ident [ "(" VariantField { "," VariantField } ")" ] [ "=" Expr ] ;
VariantField  = [ Ident ":" ] Type ;

Body          = "{" { Member } "}" ;
Member        = { Annotation } [ Visibility ]
                ( FunDecl | Property | BodyField | ConstDecl | InitBlock
                | ValueDecl | ClassDecl | TraitDecl | EnumDecl | TypeAlias ) ;
BodyField     = [ "static" ] [ "lazy" | "weak" ] ( "let" | "var" ) Ident [ ":" Type ] "=" Expr ;
Property      = [ "static" ] [ "open" | "override" ] "get" [ Type "." ] Ident [ ":" Type ]
                [ "=" Expr | Block ]
              | "set" Ident "(" Ident ")" Block ;     (* on a stored field, a guard; "field" names the storage *)
InitBlock     = "init" Block ;
```

## 22.3 Functions

```ebnf
FunDecl       = { FunModifier } "fun" [ Type "." ] Ident [ TypeParams ]
                "(" [ Param { "," Param } [ "," ] ] ")" [ ":" Type ] [ Where ]
                { Contract } [ "=" Expr | Block ] ;
Contract      = ( "requires" | "ensures" ) Expr ;            (* 32.6 *)
FunModifier   = "static" | "open" | "override" | "mut" | "unsafe" | "comptime" ;
Param         = { Annotation } Ident ":" [ "inout" | "lazy" ] Type [ "..." ] [ "=" Expr ] ;

TypeParams    = "<" TypeParam { "," TypeParam } ">" ;
TypeParam     = [ "in" | "out" ] Ident [ ":" Bound ] [ "=" Type ] ;
Bound         = Type { "+" Type } ;
Where         = "where" Ident ":" Bound { "," Ident ":" Bound } ;

ConstDecl     = [ "static" ] "const" Ident [ ":" Type ] "=" Expr ;
LetDecl       = ( "comptime" | "lazy" ) "let" Pattern [ ":" Type ] "=" Expr ;   (* top level: no plain `let` *)
TestDecl      = "test" StringLit [ "for" Pattern "in" Expr ] Block ;
BenchDecl     = "bench" StringLit ( Block | "{" LambdaParam { "," LambdaParam } "->" { Statement } "}" ) ;
```

Type parameters always follow the function's name, in an extension function too: `fun max<T: Ord>(...)`, `fun List<T>.second<T>()`.

## 22.4 Type expressions

```ebnf
Type          = TypeAtom { "?" } ;
TypeAtom      = Path [ "<" TypeArg { "," TypeArg } ">" ] [ "[" Fact { "," Fact } "]" ]
              | "(" [ Type { "," Type } ] ")" [ "->" Type ]
              | Annotation { Annotation } [ "shared" ] "(" [ Type { "," Type } ] ")" "->" Type
                                       (* @Convention(C) (A) -> R, @NoSuspend (A) -> R *)
              | ( "any" | "some" ) Path [ "<" TypeArg { "," TypeArg } ">" ]
              | "dyn" | "Self" ;
TypeArg       = Type | Expr ;
Fact          = Path [ "(" [ Args ] ")" ] ;                  (* Order[Paid], 13.6 *)
```

`(A, B)` is a tuple type; followed by `->` it is a function type. Parentheses around one type only group it, as in `((Int) -> Int)?`. An annotation may precede a function type, and only a function type. `any R` is a boxed value of some type implementing the trait `R`; `some R` is allowed only in a parameter type and stands for an anonymous type parameter bounded by `R` ([2.14](02-types.md#214-traits)). `any R?` is `(any R)?`. An expression is allowed as a type argument only where a compile-time integer or shape is expected.

## 22.5 Statements

```ebnf
Block         = "{" { Statement } "}" ;
Statement     = LocalDecl | Assignment | [ "comptime" ] For | While | UseStmt | Assert | Expr | FunDecl ;
LocalDecl     = ( "let" | "var" ) Pattern [ ":" Type ] [ "=" Expr ] ;
UseStmt       = "use" Ident [ ":" Type ] "=" Expr ;
Assignment    = Target AssignOp Expr ;
Target        = Postfix | "(" Target { "," Target } ")" ;
AssignOp      = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "@=" | "??="
              | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
For           = [ Ident ":" ] "for" Pattern "in" Expr Block ;
While         = [ Ident ":" ] "while" Expr Block ;
Assert        = "assert" Expr [ "," Expr ] ;
```

## 22.6 Expressions

Levels are listed loosest first; each refers to the next tighter one.

```ebnf
Expr          = OrExpr ;
OrExpr        = AndExpr { "or" AndExpr } ;
AndExpr       = NotExpr { "and" NotExpr } ;
NotExpr       = "not" NotExpr | Equality ;
Equality      = Comparison [ ( "==" | "!=" | "===" | "!==" ) Comparison ] ;
Comparison    = RangeExpr [ ( "<" | "<=" | ">" | ">=" | "in" | "not" "in" ) RangeExpr
                          | ( "is" | "is" "not" ) Pattern ] ;
RangeExpr     = Additive [ ( ".." | "..<" ) [ Additive ] ]
              | ( ".." | "..<" ) [ Additive ] ;
Additive      = Multiplicative { ( "+" | "-" | "|" | "^" ) Multiplicative } ;
Multiplicative= Cast { ( "*" | "/" | "%" | "@" | "<<" | ">>" | "&" ) Cast } ;
Cast          = Unary { ( "as" | "as?" ) Type } ;
Unary         = ( "-" | "~" ) Unary | Power ;
Power         = Coalesce [ "**" Unary ] ;
Coalesce      = Postfix [ "??" CoalesceRhs ] ;   (* tightest binary level *)
CoalesceRhs   = ( "-" | "~" ) CoalesceRhs | Coalesce ;   (* `a ?? -1` *)

Postfix       = Primary { ( "." | "?." ) ( Ident | IntLit ) | TypeArgs | Call
                        | "[" Args "]" | "?[" Args "]" | "?" } ;   (* `pair.0`; TypeArgs per 22.8 *)
TypeArgs      = "<" Type { "," Type } ">" ;
Call          = "(" [ Args ] ")" [ Lambda ] | Lambda ;
Args          = Arg { "," Arg } [ "," ] ;
Arg           = [ Ident "=" ] [ "..." | "&" ] Expr ;

Primary       = Literal | Ident | "self" | "super" [ "<" Type ">" ]
              | "(" ")" | "(" Expr { "," Expr } [ "," ] ")"      (* `()` is the Unit value *)
              | "[" [ Expr { "," Expr } ] "]"
              | "[" ( ":" | Expr ":" Expr { "," Expr ":" Expr } ) "]"
              | Block | Lambda | If | Match | Async | Await | Select
              | "return" [ Expr ] | "break" [ Ident ] | "continue" [ Ident ]
              | "unsafe" Block | "comptime" ( Block | If ) | "seq" Block | "blocking" Block ;

Lambda        = "{" [ [ LambdaParam { "," LambdaParam } ] "->" ] { Statement } "}" ;   (* `{ -> body }` has no parameters *)
LambdaParam   = Pattern [ ":" Type ] ;
If            = "if" Expr ( Block [ "else" ( If | Block ) ] | "then" Expr [ "else" Expr ] ) ;
Match         = "match" Expr "{" { Arm } "}"
              | "match" "{" { CondArm } "}" ;              (* without a subject, each arm is a condition *)
Arm           = ( Pattern { "|" Pattern } [ "if" Expr ] | "else" ) "->" ( Expr | Block ) ;
CondArm       = ( Expr | "else" ) "->" ( Expr | Block ) ;
Async         = "async" Block ;
Await         = "await" Unary ;
Select        = "select" "{" { ( Pattern "from" Expr | "after" Expr ) "->" ( Expr | Block ) } "}" ;
```

## 22.7 Patterns

```ebnf
Pattern       = "_"
              | PatLiteral
              | PatBound ( ".." | "..<" ) [ PatBound ]                     (* 1..9, 0..<LIMIT, 2.. *)
              | ( ".." | "..<" ) PatBound                                  (* ..<0 *)
              | Ident [ "is" Type ]
              | "is" Type
              | Path [ "(" [ FieldPattern { "," FieldPattern } ] ")" ]     (* Shape.Circle, pkg.Type.Variant, Rect(w, h) *)
              | "(" Pattern { "," Pattern } ")"
              | "[" [ ListPattern { "," ListPattern } ] "]" ;
PatLiteral    = [ "-" ] Literal ;               (* the sign only before a number *)
PatBound      = PatLiteral | Path ;             (* a Path here names a const *)
FieldPattern  = [ Ident "=" ] Pattern ;
ListPattern   = Pattern | "..." [ Ident ] ;
```

## 22.8 Disambiguation rules

| Situation | Rule |
|---|---|
| `{` after an expression | A trailing lambda when it is on the same line, except in the head of `if`, `while`, `for` and `match` and in a `requires` or `ensures` clause, where it starts the body |
| `{ ... }` without `->` | A lambda where a function type is expected (an argument, a trailing lambda, a typed binding, the default of a parameter, a `return`); a block evaluated on the spot elsewhere. `{ -> body }` is always a lambda ([3.6](03-bindings-and-functions.md#36-lambdas)) |
| `(`, `[` or `?` at the start of a line | Begins a new statement: a call, an index and postfix `?` stay on the line of their operand |
| `<` after an identifier | Type arguments if the matching `>` is followed by `(`, `.`, `{`, `)` or `,`; otherwise a comparison. So `pipe(json.decodeEach<Event>)` passes a generic function with its type argument |
| `@` | An annotation at the start of a declaration; a binary operator after an operand on the same line |
| `?` after an expression | `?.` and `?[` are single tokens; `??` is a single token; a lone `?` is propagation |
| A line break | Ends the statement unless the rules of [chapter 1](01-lexical.md#17-statement-termination) continue it |
| A name in a pattern | A new binding if it starts with a lowercase letter or `_`; otherwise a variant, constant or type, which must resolve |
| `value`, `type`, `get`, `set` and other contextual words | Keywords only where a declaration of that kind can start |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
