# 3. Phrases

A **phrase** is HUCO's function. Its name is a pattern of words with gaps (slots) for the arguments, so a call reads as a sentence:

```huco
to greet someone (Text):
    say "Hello, {someone}!"

greet "world"
```

## 3.1 Three kinds

| Kind | Defined with | Called as | Example definition | Example call |
|---|---|---|---|---|
| **Statement phrase** | `to <pattern>:` | a statement | `to greet someone (Text):` | `greet "Ada"` |
| **Value phrase** | `to find <pattern>, giving T:` | an expression | `to find average of xs (list of Decimal), giving Decimal:` | `set m to average of prices` |
| **Predicate phrase** | `to decide if <pattern>:` | a condition | `to decide if n (Integer) is even:` | `if count is even:` |

- In a value phrase, the word `find` is **not** part of the call pattern. `to find square root of x (Decimal)` is called as `square root of 2.0`.
- In a predicate phrase, `decide if` is not part of the call pattern. Predicate phrases return a `Boolean` with `return true` / `return false` / `return <condition>`.
- `, giving T` is optional: if omitted, the return type is inferred from the `return` statements. It is required for recursive phrases.
- A statement phrase must not `return` a value.

## 3.2 Patterns

```
pattern           = pattern_word { pattern_word | slot } ;
predicate_pattern = slot pattern_word { pattern_word | slot }      (* suffix predicate *)
                  | pattern ;
pattern_word      = WORD ;            (* any word except articles *)
slot              = NAME "(" [ "changing" ] type ")" ;
```

- A **slot** is a name followed by its type in parentheses. Inside the body the slot name is a fixed variable holding the argument (or a changeable one, see §3.7).
- Slot types are required. They may be generic in Layer 3 (§3.8).
- A pattern (other than a suffix predicate, below) must **start with a pattern word**, and that first word must not be hard-reserved.
- Two slots must not be adjacent: `to join x (Text) y (Text)` is an error, because nothing marks where `x` ends. Write `to join x (Text) with y (Text)`.
- Other pattern words may be any word, including reserved words like `to`, `of`, `and`, `from`, `with`, `by`, `times`.

**Suffix predicates.** A predicate pattern may instead start with a slot followed by a pattern word: `n (Integer) is even`, `t (Text) starts with p (Text)`, `xs (list of Integer) has duplicates`. It is called after an expression, in the place of a comparison: `if n is even`, `if name starts with "A"`.

- The word after the leading slot must not be a binary operator word or a word that can follow an expression (`plus`, `minus`, `times`, `divided`, `followed`, `and`, `or`, `as`, `contains`, `does`). This keeps detection unambiguous: after a `concat`, the parser only has to check whether the next word begins a suffix predicate.
- If the word is `is`, `has` or `can`, the predicate can be negated by writing `not` after it: `if n is not even`, `if xs has not duplicates`. For other verbs, negate the whole condition: `if not (name starts with "A")`.
- A suffix predicate is tried **before** the built-in `is` comparison (fixed words beat slots). So if `even` is also a variable, `n is even` calls the predicate; write `n = even` for the comparison.

A predicate pattern that starts with a word is a Boolean value phrase: `to decide if file path (Text) exists:` is called as `if file "notes.txt" exists`.

## 3.3 The phrase table

Before parsing any statement, the compiler scans every file of the program and every used module for definition headers and builds the **phrase table**: every pattern with its kind, slot types and module. Parsing of statements happens only after this pass, so phrases may be used before they are defined, and the parser always knows every pattern in scope.

## 3.4 Matching a call

The parser recognises a phrase call when the current word is the first word of some pattern in scope (value phrases where an expression is expected, statement phrases at the start of a sentence, suffix predicates after a `concat` in a comparison). It then matches token by token:

1. **Fixed words first.** At each pattern position, if the pattern has a fixed word there and the next token is that word, it is consumed.
2. **Slots.** A slot followed by a fixed word `w` (a **middle slot**) parses `expression⟨w⟩`, plus any stop words inherited from the context.
3. **Trailing slot.** The last slot of a pattern:
   - in a **statement phrase**: a full `expression` (it runs to the end of the sentence);
   - in a **value phrase or predicate**: a `unary` only (an operand with possessives, optionally negated: `double of -3`). Binary operators after it belong to the surrounding expression.
4. **Several candidates.** All patterns starting with the same word are tried. The **longest successful match wins** (most tokens consumed). At equal length, the candidate with **more fixed words** wins. If still tied, the call is ambiguous and is a compile error at the call site naming both definitions.
5. At any position where one candidate expects a fixed word and another a slot, the fixed word is tried first (specific beats general).
6. **No match.** If no candidate matches, the word is read as an ordinary name. So a variable may share its name with a phrase's first word: in `set light to next light after light`, the last `light` is not followed by `after`, so it is the variable.

Examples (definitions on the left, calls on the right):

| Definitions | Call | Parsed as |
|---|---|---|
| `greet someone (Text)`<br>`greet someone (Text) times n (Integer)` | `greet "Ada" times 3` | the second phrase (longest match) |
| `sum of x (Integer) and y (Integer)` | `sum of a plus 1 and b` | `x = a plus 1`, `y = b` |
| `average of xs (list of Decimal)` | `average of prices plus 1` | `(average of prices) plus 1` |
| `average of xs (list of Decimal)` | `average of (prices) plus 1` | same |
| `distance from p (Point) to q (Point)` | `add distance from a to b to total` | `add (distance from a to b) to total` |

Arguments are checked against slot types after parsing, during type checking. Overloads (§3.6) are resolved then.

## 3.5 Capitalised first words

At the start of a sentence a phrase may be written with a capital, as in English: `Greet "Ada".` If the first word is a `TYPE_NAME` whose lowercase form is the first word of a statement phrase in scope, and no type with that name exists, it is read as the phrase.

## 3.6 Overloading

Several phrases may share **exactly the same word pattern** (same fixed words in the same positions) if their slot types differ. The type checker picks the one whose slot types match the arguments. If more than one matches, or none, it is a compile error listing the candidates.

Phrases whose patterns differ only by slot position (one has a fixed word where the other has a slot) are allowed; rule 5 in §3.4 decides.

## 3.7 Changing arguments (Layer 3)

Arguments are passed by value: a phrase cannot change the caller's variables. A slot marked `changing` receives the caller's **place** instead:

```huco
to double every number in numbers (changing list of Integer):
    for each n in numbers, with position p:
        set item p of numbers to n times 2

double every number in scores        -- scores is changed
```

The argument for a `changing` slot must be a place (a variable, `item … of …`, or field), and it must not be a fixed (`let`) variable. Two `changing` arguments in one call must not be the same place or overlap.

## 3.8 Generic phrases (Layer 3)

A slot type may introduce a type variable with `any`:

```huco
to find last-or-default of items (list of any T) with fallback (T), giving T:
    if length of items is 0: return fallback
    return item (length of items) of items
```

`any T` introduces `T`; later uses in the same pattern or the `giving` type refer to it. Each call is type-checked with `T` replaced by the argument's type and compiled separately (monomorphisation), so generic phrases run at full speed.

## 3.9 Field access versus value phrases

`X of Y` is both field access (`name of person`) and the start of many value phrases (`length of xs`). The rule:

> In `WORD of …`, if a value phrase in scope has a pattern starting with `WORD of`, it is a phrase call. Otherwise it is field access.

To force field access when a phrase exists, use the possessive: `xs's length` reads the field `length`. The compiler warns when a record field name equals the first word of a visible `… of …` phrase.

## 3.10 Abilities (Layer 3 sketch — not final)

Abilities group phrases that several types provide, like interfaces:

```huco
anything Describable can:
    describe x (Self), giving Text

Person can be Describable:
    to find describe x (Person), giving Text:
        return "{name of x}, aged {age of x}"
```

Open: syntax, whether dispatch is static only, and how abilities appear in generic slots (`(any T that is Describable)`).

## Open questions

1. Negation of non-`is/has/can` suffix predicates: is `not (x starts with y)` good enough, or should `x does not start with y` be supported (needs a small verb table)?
2. Should a statement phrase's trailing slot also be operand-level, for consistency?
