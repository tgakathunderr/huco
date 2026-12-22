# 2. Grammar

## 2.1 Notation

EBNF: `=` defines a rule, `|` separates choices, `[ x ]` is optional, `{ x }` repeats zero or more times, `"word"` is a literal word or symbol, `UPPER` names a token from [01-lexical.md](01-lexical.md). Articles never appear in the grammar because the lexer has already removed them.

`NAME` is a `WORD` that is not a hard-reserved word ([05-vocabulary.md](05-vocabulary.md) §1).

## 2.2 The stop-word rule

> When a grammar rule is written `expression⟨w₁, w₂, …⟩`, the expression is parsed normally but **ends before the first of the words wᵢ that appears at the top level**, meaning outside parentheses and text literals. The stop word is not consumed by the expression.

Stop words are inherited: an expression nested inside another with stop words also stops at the outer words. A rule written plain `expression` has no stop words of its own but still inherits any from its context.

Examples:

| Sentence | Rule | Result |
|---|---|---|
| `add price plus tax to total` | `"add" expression⟨to⟩ "to" place` | adds `price plus tax` to `total` |
| `repeat n times:` | `"repeat" expression⟨times⟩ "times"` | `times` ends the count, so `repeat n times 2 times:` is an error; write `repeat n * 2 times:` |
| `for each i from 1 to n by 2:` | `from expression⟨to⟩ to expression⟨by⟩ by expression` | 1, n, 2 |

The comma is never an operator, so a top-level comma always ends an expression unless the rule expects a comma-separated list.

## 2.3 Program structure

```
program    = { blank } { sentence } EOF ;
sentence   = definition | statement END ;
block      = ":" NEWLINE INDENT { sentence } DEDENT
           | ":" statement END ;                      (* inline block *)

definition = phrase_def | record_def | choice_def | test_def | use_decl ;
```

Top-level statements in the **main file** run in order when the program starts. Top-level statements in other modules are not allowed (only definitions); this keeps module loading free of side effects.

Definitions may appear in any order. A phrase may be used before its definition.

## 2.4 Statements

```
statement =
      set_stmt | let_stmt
    | add_stmt | subtract_stmt | multiply_stmt | divide_stmt | remove_stmt
    | say_stmt | write_stmt
    | if_stmt | while_stmt | repeat_stmt | for_stmt | depending_stmt
    | try_stmt | fail_stmt | return_stmt | stop_stmt | skip_stmt
    | check_stmt | parallel_stmt | gpu_stmt
    | phrase_stmt ;
```

### Variables

```
set_stmt = "set" place [ "(" type ")" ] "to" expression ;
let_stmt = "let" NAME [ "(" type ")" ] "be" expression ;

place    = NAME
         | "item" unary "of" place
         | NAME "of" place
         | place POSSESSIVE NAME ;
```

- `set x to E`: if no variable `x` is visible, this **creates** `x` in the current block, with the type of `E`. Otherwise it **updates** `x`. The value's type must match the variable's type.
- `let x be E` creates a **fixed** variable. Setting it later is a compile error. `let` must not reuse a visible name.
- `set item 3 of xs to E` updates a list element; `set item "k" of m to E` adds or updates a map entry; `set name of p to E` and `set p's name to E` update a record field.
- The optional `(type)` is a Layer 3 annotation; it is only allowed when the statement creates the variable.

A variable is visible from its creation to the end of the block that created it, including nested blocks. A variable created inside an `if` branch or loop body is not visible after that block ends.

### Updating numbers and lists

```
add_stmt      = "add" expression⟨to⟩ "to" place ;
subtract_stmt = "subtract" expression⟨from⟩ "from" place ;
multiply_stmt = "multiply" place "by" expression ;
divide_stmt   = "divide" place "by" expression ;
remove_stmt   = "remove" ( "item" expression⟨from⟩ | expression⟨from⟩ ) "from" place ;
```

- `add E to P`: if `P` is a `list of T` and `E` is a `T`, appends `E`. If `P` is a `set of T`, inserts `E`. If `P` is a number, `P` becomes `P + E`. Text is not a valid target (use `followed by`).
- `subtract E from P`: numbers only.
- `multiply P by E`, `divide P by E`: numbers only. `divide` on an Integer variable is a compile error (the result would be a Decimal); the message suggests `set P to quotient of P and E`.
- `remove item N from L` removes the element at position N. `remove E from L` removes the **first** element equal to `E` (nothing happens if there is none). `remove E from M` removes key `E` from a map; `remove E from S` removes `E` from a set.

### Output

```
say_stmt   = "say" expression ;
write_stmt = "write" expression ;
```

`say` prints the text form of the value followed by a line break. `write` prints it without a line break. Both write to standard output.

### Choices

```
if_stmt = "if" expression block
          { "otherwise" "if" expression block }
          [ "otherwise" block ] ;
```

The `otherwise` sentences must be at the same indentation as their `if`. The condition must be a `Boolean` (no "truthy" values).

```
depending_stmt = "depending" "on" expression ":" NEWLINE INDENT case { case } DEDENT ;
case           = case_pattern { "or" case_pattern } block
               | "anything" "else" block ;
case_pattern   = NUMBER | "-" NUMBER | TEXT | "true" | "false" | "nothing"
               | NAME                                       (* a choice option *)
               | TYPE_NAME [ "with" binding { ("," | "and") binding } ] ;
binding        = NAME NAME ;                                 (* field name, new variable *)
```

- Cases are checked top to bottom; the first match runs. There is no fall-through.
- When the value is a choice type, the cases must cover every option or end with `anything else`, otherwise it is a compile error that lists the missing options.
- For other types `anything else` is required unless the cases are provably complete (e.g. `true` and `false`).
- `Circle with radius r` matches a `Circle` option and creates the fixed variable `r` holding its `radius` field.

### Loops

```
while_stmt  = "while" expression block ;
repeat_stmt = "repeat" ( expression⟨times⟩ "times" | "forever" ) block ;
for_stmt    = "for" "each" NAME "in" expression [ "," "with" "position" NAME ] block
            | "for" "each" NAME "and" NAME "in" expression block
            | "for" "each" NAME "from" expression⟨to⟩ "to" expression⟨by⟩ [ "by" expression ] block ;
stop_stmt   = "stop" ;
skip_stmt   = "skip" ;
```

- `repeat N times`: `N` must be an Integer; zero or negative means the body does not run.
- `for each x in L`: iterates over a list, set or text (one character at a time, each a Text of length 1). The loop iterates over the value **as it was when the loop started**; changing `L` inside the loop does not affect the iteration (value semantics, 04-types.md §7).
- `, with position p`: `p` is the position of `x`, starting at **1**.
- `for each k and v in M`: iterates over a map's keys and values, in insertion order.
- `for each i from A to B by S`: counts from `A` to `B` **inclusive**. The default step is 1. A step of 0 is a runtime failure. If the step is positive the loop runs while `i ≤ B`; if negative, while `i ≥ B`. All three must be Integers, or all Decimals.
- Loop variables are fixed inside the body.
- `stop` leaves the innermost loop. `skip` jumps to its next iteration. Both are compile errors outside a loop.

### Failures

```
try_stmt  = "try" block "if" "it" "fails" [ "with" NAME ] block ;
fail_stmt = "fail" "with" expression ;
```

`fail with E` stops the current phrase and every caller until a `try` catches it. `E` must be Text in this draft. The `if it fails` sentence must directly follow the `try` block at the same indentation. See [06-errors.md](06-errors.md).

### Phrases, returns and checks

```
return_stmt = "return" [ expression ] ;
check_stmt  = "check" "that" expression ;
phrase_stmt = (* a call to a statement phrase, see 03-phrases.md *) ;
```

- `return E` gives back `E` from a value phrase. `return` alone leaves a statement phrase. `return` at the top level of the main program ends the program.
- `check that C`: if `C` is false, fails with a message that shows the source of `C` and the values in it. Used in tests and as an assertion anywhere.

### Concurrency (Layer 3)

```
parallel_stmt = "do" "these" "at" "same" "time" block ;
```

Each statement directly inside the block runs concurrently; the block finishes when all have finished. A statement in the block must not set a variable that another statement in the same block reads or sets (compile error). Variables created inside the block are visible after it. If any statement fails, the others are allowed to finish and the first failure (in source order) is raised.

### GPU loops (Layer 3)

```
gpu_stmt = "on" "graphics" "card" "," for_stmt ;
```

(`the` is dropped like every article.) The `for_stmt` is `for each x in …` or `for each i from …`; its iterations run at the same time on the GPU. What the loop may do is in 04-types.md §4.10; anything else is error E0218.

## 2.5 Definitions

```
phrase_def = [ "private" ] "to"
             ( "find" pattern [ "," "giving" type ]
             | "decide" "if" predicate_pattern
             | pattern )
             block ;
record_def = [ "private" ] TYPE_NAME [ type_params ] "has" ":"
             NEWLINE INDENT field_def { field_def } DEDENT ;
field_def  = NAME "(" type ")" [ "," "default" expression ] END ;
choice_def = [ "private" ] TYPE_NAME [ type_params ] "is" "one" "of" ":"
             ( option { ("," | "and") option } END
             | NEWLINE INDENT option END { option END } DEDENT ) ;
option     = NAME
           | TYPE_NAME [ "with" field_slot { ("," | "and") field_slot } ] ;
field_slot = NAME "(" type ")" ;
test_def   = "test" TEXT block ;
use_decl   = "use" NAME END ;
type_params = "of" "any" TYPE_NAME { "and" "any" TYPE_NAME } ;   (* Layer 3 *)
```

Patterns are defined in [03-phrases.md](03-phrases.md).

- **Records**: `Person has:` followed by fields. With articles: `a Person has: / a name (Text) / an age (Integer), default 0`.
- **Choices**: lowercase options are plain values (`red`, `amber`, `green`). Capitalised options carry data (`Circle with radius (Decimal)`) and are built with `new` like records. One choice may mix both kinds.
- Option names must be unique within a module and must not clash with variable names.
- **Tests** run only under `huco test`. Each test runs in isolation; a failure inside it fails that test.

## 2.6 Modules

- Each file is a module named after its file name without `.huco` (which must then be a valid `NAME`).
- `use geometry` makes the definitions of `geometry.huco` visible. HUCO looks for it, in order: next to the file that uses it; in the project's fetched packages (`.huco/packages/geometry/`, as `geometry.huco` or `main.huco`); in a folder the project's `huco.toml` names for it; in the standard library (`json`, `web`, see [07-library.md](07-library.md)). A file never finds itself, so `use json` in `json.huco` means the standard library. A missing module is error E0230.
- `use` lines may appear only at the top level. Each module is loaded once, however many files use it, and modules may use each other.
- A module holds only definitions and `use` lines (E0231): using it never runs anything.
- Every definition is visible to other modules unless marked `private`; a private phrase used from another file is error E0232.
- If two used modules define the same type name or the same phrase pattern, using it is an error until one is renamed. (Qualified names are an open question.)

## 2.7 Expressions

Lowest to highest precedence:

```
expression  = else_expr ;
else_expr   = or_expr { "or" "else" or_expr } ;
or_expr     = and_expr { "or" and_expr } ;               (* "or" not followed by "else" *)
and_expr    = not_expr { "and" not_expr } ;
not_expr    = "not" not_expr | comparison ;
comparison  = concat [ comp_tail ] ;
comp_tail   = ( "is" [ "equal" "to" ] | "=" ) concat
            | ( "is" "not" [ "equal" "to" ] | "!=" ) concat
            | ( "is" "less" "than" | "<" ) concat
            | ( "is" ( "more" | "greater" ) "than" | ">" ) concat
            | ( "is" "at" "least" | ">=" ) concat
            | ( "is" "at" "most" | "<=" ) concat
            | "is" [ "not" ] TYPE_NAME
            | "is" [ "not" ] "nothing"
            | "contains" concat
            | "does" "not" "contain" concat
            | predicate_suffix ;                          (* 03-phrases.md *)
concat      = additive { "followed" "by" additive } ;
additive    = multiplicative { ( "plus" | "+" | "minus" | "-" ) multiplicative } ;
multiplicative = conversion { ( "times" | "*" | "divided" "by" | "/" ) conversion } ;
conversion  = unary [ "as" type ] ;
unary       = "-" unary | operand ;
operand     = primary { POSSESSIVE NAME } ;
primary     = NUMBER | TEXT | "true" | "false" | "nothing"
            | NAME
            | "(" expression ")"
            | list_lit | map_lit | set_lit | empty_lit
            | new_expr | item_expr | field_expr
            | value_phrase_call ;                         (* 03-phrases.md *)
```

Collections and records:

```
list_lit  = "list" "of" element { ( "," | "and" ) element } ;
set_lit   = "set" "of" element { ( "," | "and" ) element } ;
element   = expression⟨",", "and"⟩ ;
map_lit   = "map" "of" entry { ( "," | "and" ) entry } ;
entry     = expression⟨to⟩ "to" expression⟨",", "and"⟩ ;
empty_lit = "empty" ( "list" [ "of" type ] | "set" [ "of" type ] | "map" [ "from" type "to" type ] ) ;
new_expr  = "new" TYPE_NAME [ "with" field_init { ( "," | "and" ) field_init } ] ;
field_init = NAME expression⟨",", "and"⟩ ;
item_expr = "item" unary "of" operand ;
field_expr = NAME "of" operand ;
```

### Rules that remove ambiguity

1. **Comparisons do not chain.** `a is b is c` is an error.
2. **`and`/`or` short-circuit**: the right side runs only if needed. So `j is at least 1 and item j of xs is more than 0` is safe.
3. **`or` before `else`.** In `or_expr`, an `or` immediately followed by `else` is not consumed; it belongs to `else_expr`.
4. **Collection literals are greedy.** A `list of`, `set of`, `map of` or `new … with` literal takes every following `,`/`and`-separated item. To end one early, wrap it in parentheses. In `new T with`, the item after a separator is a field only if it is a field name of `T`; otherwise the literal ends there. So `list of new P with x 1 and new P with x 2` is a two-element list.
5. **`and` inside a literal is a separator.** For a Boolean `and` inside an element, use parentheses: `list of (a and b), c`.
6. **`X of Y` is right-associative**: `name of owner of car` is `name of (owner of car)`.
7. **`item N of L`**: `N` is a `unary`, so `item n plus 1 of xs` is an error; write `item (n plus 1) of xs`.
8. **`X is Name`**: if `Name` is a `TYPE_NAME` it is a type test; otherwise it is equality.
9. **`x is 5 or 6`** parses as `(x is 5) or 6` and is a type error; the compiler suggests `x is 5 or x is 6` (06-errors.md).
10. **Phrase arguments**: middle slots end at the pattern's next fixed word; the trailing slot of a value phrase is a `unary` (03-phrases.md §4). So `average of prices plus 1` is `(average of prices) plus 1`.
11. **Unused values.** A value phrase call or expression standing alone as a statement is a compile error ("this works out a value but doesn't use it").

### Operator meaning

| Operator | Operands | Result |
|---|---|---|
| `plus` `+`, `minus` `-`, `times` `*` | two Integers, or two Decimals | same type |
| `divided by` `/` | any mix of Integer and Decimal | Decimal |
| `-` (unary) | Integer or Decimal | same type |
| `followed by` | any two values | Text: the text forms joined |
| `is`, `=`, `is not`, `!=` | two values of the same type | Boolean (structural equality) |
| `is less than` … `is at most`, `< > <= >=` | two Integers, two Decimals, or two Texts | Boolean |
| `contains` | list/set and element, map and key, or two Texts | Boolean |
| `and`, `or`, `not` | Booleans | Boolean |
| `or else` | left `T or nothing` or a failable `T`, right `T` | `T` |
| `as T` | see 04-types.md §5 | `T` |

Whole-number division and remainder are prelude phrases: `quotient of a and b`, `remainder of a and b`.

## Open questions

1. Qualified names for clashing imports (`geometry's area of …`?).
2. Should `for each … , at the same time:` (parallel loop) be added in Layer 3?
3. Is `write` worth a keyword, or should it be a prelude phrase?
