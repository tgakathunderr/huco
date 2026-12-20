# 4. Types

HUCO is statically typed: every value's type is known when the program is compiled. In Layers 1 and 2 the programmer never writes a type except in phrase slots and record fields; the compiler infers the rest.

## 4.1 Built-in types

| Type | Values | Representation |
|---|---|---|
| `Integer` | whole numbers | 64-bit signed two's complement |
| `Decimal` | numbers with a fractional part | IEEE 754 binary64 |
| `Boolean` | `true`, `false` | 1 byte |
| `Text` | Unicode text | immutable UTF-8, length counted in characters (Unicode scalar values) |
| `Nothing` | the single value `nothing` | zero-size |
| `list of T` | ordered, positions start at 1 | contiguous growable array |
| `set of T` | unordered unique values; iterates in insertion order | hash set |
| `map from K to V` | keys to values; iterates in insertion order | ordered hash map |
| `T or nothing` | a `T` or `nothing` | tagged; no extra space for list, text, map, set and record pointers |

`Decimal` is binary floating point, not decimal arithmetic: `0.1 plus 0.2` is `0.30000000000000004`. An exact decimal `Money` type is planned for the standard library.

## 4.2 Type syntax

```
type      = base_type [ "or" "nothing" ] ;
base_type = "Integer" | "Decimal" | "Boolean" | "Text" | "Nothing"
          | TYPE_NAME [ "of" type { "and" type } ]       (* user types, with type arguments *)
          | "list" "of" type
          | "set" "of" type
          | "map" "from" type⟨to⟩ "to" type
          | "any" TYPE_NAME                              (* Layer 3, in phrase slots only *)
          | "(" type ")" ;
```

`or nothing` applies to everything on its left: `list of Integer or nothing` is `(list of Integer) or nothing`. For a list of optional values write `list of (Integer or nothing)`.

## 4.3 Number literals

- A literal with a `.` or exponent (`3.0`, `1e6`) is a `Decimal`.
- A **whole-number literal** (`3`, `0xFF`) is *flexible*: its type is `Integer` unless the code around it needs a `Decimal`, in which case it is that Decimal. This is decided during inference, not at runtime, and costs nothing.

```huco
set total to 0           -- total's type is not settled yet
add 4.99 to total        -- now total is a Decimal, so 0 was the Decimal 0.0
set count to 0
repeat count times: ...  -- count is an Integer
```

If a flexible literal's variable is used both as an Integer and as a Decimal, that is a compile error which shows both uses and suggests `as Decimal`.

This is the **only** implicit numeric flexibility. Two variables of type `Integer` and `Decimal` cannot be added; write `i as Decimal plus d`. (The exception is `divided by`, whose operands may be mixed because its result is always a Decimal.)

## 4.4 Inference

- The compiler uses Hindley–Milner style inference with the extensions in this chapter: records, choices, flexible number literals and `or nothing` narrowing.
- **Variables** get their type from their first `set`. Later `set`s must match.
- **Empty collections** may leave their element type open: `set names to empty list` is fine if a later statement settles it (`add "Ada" to names`). If nothing settles it, that is a compile error asking for `empty list of T`.
- **Phrases** have declared slot types, so each phrase is checked once on its own. Return types are inferred when `giving` is omitted (not for recursive phrases).
- Inference is local to a phrase body or to the main program; the types of other phrases are read from their signatures. This keeps compilation incremental and fast.

## 4.5 Conversions

All conversions are explicit with `as`:

| From | `as Integer` | `as Decimal` | `as Text` |
|---|---|---|---|
| Integer | — | exact up to 2⁵³ | text form |
| Decimal | truncates toward zero; **fails** if out of range or not a number | — | text form |
| Text | parses; **fails** if not a whole number | parses; **fails** if not a number | — |
| Boolean | not allowed | not allowed | `"true"` / `"false"` |
| anything else | not allowed | not allowed | text form |

A conversion that can fail raises a failure (06-errors.md) that can be caught with `try`, or replaced with `or else`:

```huco
set age to answer to "Age? " as Integer or else 0
```

Rounding is done with prelude phrases: `round x`, `floor of x`, `ceiling of x`.

## 4.6 `or nothing` and narrowing

A value of type `T or nothing` must be checked before it is used as a `T`. After a check, the compiler **narrows** the type inside the guarded code:

```huco
set found to first negative in readings      -- Integer or nothing
if found is not nothing:
    say found plus 1                          -- here found is an Integer
set safe to found or else 0                  -- Integer
```

Narrowing happens after `if x is nothing … otherwise …`, `if x is not nothing`, and in `while` conditions, for fixed variables and for variables not changed inside the guarded block.

A `T` is accepted wherever `T or nothing` is expected.

## 4.7 Value semantics

Every HUCO value behaves as a **value**, like a number: assigning or passing it makes an independent copy.

```huco
set a to list of 1, 2 and 3
set b to a
add 4 to b
say a                    -- list of 1, 2 and 3
```

Copies are cheap: lists, maps, sets, text and records are stored behind a reference count and copied only when one of the sharers changes them (**copy on write**). In most code no copy ever happens, because the compiler sees that the original is no longer used and changes it in place.

Consequences:
- There are no references or pointers in Layers 1–3, so **reference cycles cannot form** and reference counting never leaks.
- A phrase can only change a caller's value through a `changing` slot (03-phrases.md §3.7).
- Equality (`is`) compares contents, deeply.

## 4.8 Text forms

Every type has a text form used by `say`, `write`, `followed by`, interpolation and `as Text`. Printed values read back as HUCO where possible:

| Value | Text form |
|---|---|
| `42`, `-7` | `42`, `-7` |
| `2.5`, `3.0`, `1e21` | shortest form that reads back exactly, always with a `.` or exponent: `2.5`, `3.0`, `1e21` |
| `true` | `true` |
| a Text (top level) | the text itself, unquoted |
| a Text inside a collection or record | quoted: `"Ada"` |
| `nothing` | `nothing` |
| list | `list of 1, 2 and 3`; empty: `empty list` |
| set | `set of 1, 2 and 3`; empty: `empty set` |
| map | `map of "a" to 1 and "b" to 2`; empty: `empty map` |
| record | `Person with name "Ada" and age 36` |
| choice option | `red`, or `Circle with radius 1.0` |

## 4.9 Records and choices

- A record value is created with `new Person with name "Ada" and age 36`. Every field without a `default` must be given; giving an unknown field, or one twice, is an error. Fields may be given in any order.
- Record and choice types are **nominal**: two record types with the same fields are different types.
- Generic records and choices (Layer 3): `Pair of any A and any B has: / first (A) / second (B)`, used as `Pair of Text and Integer`.

## 4.10 Numbers at runtime

- Integer `plus`, `minus`, `times` and unary `-` **fail on overflow** ("this number got too big"), in debug and release builds. Checked arithmetic costs about 1–3% on typical code.
- Integer and Decimal division by zero **fail** ("cannot divide by zero"), as do `quotient of` and `remainder of` with a zero divisor.
- `remainder of a and b` has the sign of `a` (like C and Rust); `quotient of` truncates toward zero.
- Decimal arithmetic otherwise follows IEEE 754, including infinities produced by overflow.

**Layer 4 outline (not specified yet):** an `unchecked:` block in which Integer arithmetic wraps and Decimal division by zero follows IEEE; `in place` hints; fixed-size arrays; explicit SIMD types; layout control for records; GPU tuning and a 32-bit `Single` type.

**GPU loops (Layer 3, not specified yet):** `on the graphics card, for each … :` runs a loop's iterations as a GPU kernel. Its rules (independent iterations, numeric types only, failures raised when the loop ends, a CPU fallback) are outlined in research/HUCO_Research.md §5.1 and will be specified before Phase 5.

## 4.11 Memory model summary

| Concern | Decision |
|---|---|
| Allocation | values with fixed size live inline (registers, stack, inside other values); collections, text and large records live on the heap |
| Freeing | reference counting, inserted by the compiler; counts are removed where the compiler can prove a value is not shared (Perceus-style) |
| Threads | reference counts are non-atomic unless a value crosses into a `do these at the same time` block |
| Garbage collector | none; no pauses |

## Open questions

1. Should `Integer` be arbitrary-precision (slower, never overflows) instead of 64-bit with overflow failures?
2. Should text length count grapheme clusters (what users see as one character) instead of scalar values?
3. Shared mutable objects (e.g. graphs, GUI widgets) need some form of reference type in Layer 3. Design pending.
