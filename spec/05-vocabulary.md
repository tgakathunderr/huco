# 5. Vocabulary

## 5.1 Hard-reserved words

These words cannot be used as names (variables, fields, slots, options) or as the first word of a phrase. They may appear as later words of a phrase pattern.

| Group | Words |
|---|---|
| Articles (removed by the lexer) | `a` `an` `the` |
| Statements | `set` `let` `add` `subtract` `multiply` `divide` `remove` `say` `write` `if` `otherwise` `while` `repeat` `for` `each` `depending` `try` `fail` `return` `stop` `skip` `check` `do` `test` `use` `private` `to` |
| Expressions | `and` `or` `not` `is` `plus` `minus` `times` `divided` `followed` `by` `as` `of` `in` `item` `new` `list` `map` `empty` `true` `false` `nothing` `it` |

`set` is both a statement and the start of a set literal (`set of 1 and 2`); the two cannot be confused because a statement never begins with `set of`.

## 5.2 Contextual words

These are keywords only in the positions given by the grammar. Elsewhere they are ordinary names (`set time to 5` is fine).

`be` `from` `with` `position` `forever` `anything` `else` `fails` `that` `these` `at` `same` `time` `find` `decide` `giving` `has` `one` `default` `changing` `any` `less` `more` `greater` `equal` `than` `least` `most` `contains` `contain` `does`

## 5.3 Symbols

`( ) , : .` and `+ - * / = != < > <= >=`, plus `'s` / `’s`. Every symbol operator has a word form, and the two are interchangeable (02-grammar.md §2.7). The formatter keeps the style already used in a file.

## 5.4 The core prelude

The prelude is a module that every program uses automatically. Its phrases are ordinary HUCO phrases (many implemented in the runtime for speed) and can be shadowed by user phrases with the same pattern only through explicit `use` order (open question). Types in the table use `T`, `K`, `V` for generic slots.

### Console

| Phrase | Kind | Meaning |
|---|---|---|
| `answer to prompt (Text)` | value → Text | writes `prompt`, reads one line from standard input (without the line break). Fails at end of input |

### Numbers

| Phrase | Kind | Meaning |
|---|---|---|
| `quotient of x (Integer) and y (Integer)` | value → Integer | whole-number division, truncating toward zero |
| `remainder of x (Integer) and y (Integer)` | value → Integer | remainder, sign of `x` |
| `absolute value of x (number)` | value | `|x|`, same type |
| `square root of x (Decimal)` | value → Decimal | fails for negative `x` |
| `power of x (Decimal) and y (Decimal)` | value → Decimal | `xʸ` (an Integer overload returns Integer and fails on overflow) |
| `round x (Decimal)` | value → Integer | nearest, halves away from zero |
| `floor of x (Decimal)`, `ceiling of x (Decimal)` | value → Integer | |
| `smaller of x (T) and y (T)`, `larger of x (T) and y (T)` | value → T | for Integer, Decimal, Text |
| `random number from lo (Integer) to hi (Integer)` | value → Integer | uniform, inclusive |
| `random decimal` | value → Decimal | in `[0, 1)` |

"number" means the phrase is overloaded for Integer and Decimal.

### Lists, sets and maps

| Phrase | Kind | Meaning |
|---|---|---|
| `length of c (list of T)` | value → Integer | also overloaded for Text, set, map |
| `first item of xs (list of T)` | value → T | fails if empty |
| `last item of xs (list of T)` | value → T | fails if empty |
| `items from i (Integer) to j (Integer) of xs (list of T)` | value → list of T | inclusive slice; fails if out of range |
| `sum of xs (list of number)` | value | 0 for an empty list |
| `largest in xs (list of T)`, `smallest in xs (list of T)` | value → T | fails if empty |
| `position of x (T) in xs (list of T)` | value → Integer or nothing | first position |
| `sorted copy of xs (list of T)` | value → list of T | stable sort |
| `reversed copy of xs (list of T)` | value → list of T | |
| `sort xs (changing list of T)` | statement | sorts in place, stable |
| `reverse xs (changing list of T)` | statement | |
| `insert x (T) at position p (Integer) in xs (changing list of T)` | statement | |
| `keys of m (map from K to V)` | value → list of K | insertion order |
| `values of m (map from K to V)` | value → list of V | |
| `xs (list of T) is empty` | predicate | overloaded for Text, set, map |

`item N of xs` (a core construct) fails if `N` is outside `1 … length`. For maps, `item k of m` fails if the key is missing; use `item k of m or else d` for a default.

### Text

| Phrase | Kind | Meaning |
|---|---|---|
| `uppercase of t (Text)`, `lowercase of t (Text)` | value → Text | |
| `trimmed t (Text)` | value → Text | without leading/trailing whitespace |
| `words of t (Text)` | value → list of Text | split on whitespace |
| `lines of t (Text)` | value → list of Text | split on line breaks |
| `characters of t (Text)` | value → list of Text | |
| `parts of t (Text) split by sep (Text)` | value → list of Text | |
| `join parts (list of Text) with sep (Text)` | value → Text | |
| `replace every old (Text) with new-text (Text) in t (changing Text)` | statement | |
| `t (Text) starts with p (Text)`, `t (Text) ends with p (Text)` | suffix predicate | |

Searching text uses the core operator: `t contains "abc"`. Suffix *value* phrases (starting with a slot, like `x to power of y`) are not part of HUCO, so powers are `power of x and y` and text replacement is a statement phrase.

### Files

| Phrase | Kind | Meaning |
|---|---|---|
| `contents of file path (Text)` | value → Text | fails if missing or unreadable |
| `lines of file path (Text)` | value → list of Text | |
| `save content (Text) to file path (Text)` | statement | creates or overwrites |
| `append content (Text) to file path (Text)` | statement | creates if missing |
| `file path (Text) exists` | predicate (word-first) | |
| `delete file path (Text)` | statement | fails if missing |
| `files in folder path (Text)` | value → list of Text | the names of the files in it, sorted; fails if missing |
| `folder path (Text) exists` | predicate (word-first) | |
| `make folder path (Text)` | statement | makes the folders on the way too |

### Time

| Phrase | Kind | Meaning |
|---|---|---|
| `current time` | value → Decimal | seconds since 1970-01-01 UTC |
| `wait duration (Decimal) seconds` | statement | pauses this thread |

### Program

| Phrase | Kind | Meaning |
|---|---|---|
| `command-line arguments` | value → list of Text | |
| `end program with code n (Integer)` | statement | exits immediately |

The full standard library (JSON, HTTP, dates, regular expressions, processes) is outside Phase 0.

## Open questions

1. Shadowing rules between user phrases and prelude phrases.
2. Should suffix value phrases be allowed (`x to power of y`, `t with every a replaced by b`)? They read well but would let any word after any expression start a call.
3. Are `sorted copy of` / `reversed copy of` too wordy for professionals? Alternatives: `sorted xs`, `xs sorted`.
