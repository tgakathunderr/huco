# Example programs

Each program is meant to have exactly one parse under the Phase 0 grammar. They were checked by hand while the spec was written. The Phase 1 parser must parse every one with no ambiguity (`huco check examples/`); until then, treat them as a test suite waiting for a parser.

| # | File | Layer | Shows |
|---|---|---|---|
| 01 | [01-hello.huco](01-hello.huco) | 1 | `say` |
| 02 | [02-variables.huco](02-variables.huco) | 1 | `set`, `let`, interpolation |
| 03 | [03-arithmetic.huco](03-arithmetic.huco) | 1 | word and symbol operators, flexible literals, `divided by`, `quotient of` |
| 04 | [04-if-otherwise.huco](04-if-otherwise.huco) | 1 | `if` / `otherwise if` / `otherwise`, inline blocks |
| 05 | [05-repeat.huco](05-repeat.huco) | 1 | `repeat N times` |
| 06 | [06-while.huco](06-while.huco) | 1 | `while`, `subtract … from` |
| 07 | [07-for-each.huco](07-for-each.huco) | 1 | `for each … in`, `with position` |
| 08 | [08-counting-loop.huco](08-counting-loop.huco) | 1 | `for each … from … to … by`, `write` |
| 09 | [09-lists.huco](09-lists.huco) | 1 | list literals, `item`, `add`, `remove`, `sort`, `contains` |
| 10 | [10-text.huco](10-text.huco) | 1 | `followed by`, text phrases, suffix predicate `starts with` |
| 11 | [11-ask-name.huco](11-ask-name.huco) | 1 | `answer to`, `as Integer` |
| 12 | [12-greet-phrase.huco](12-greet-phrase.huco) | 1 | statement phrases, overlapping patterns |
| 13 | [13-value-phrase.huco](13-value-phrase.huco) | 1 | value phrases, trailing-slot rule |
| 14 | [14-predicate-phrase.huco](14-predicate-phrase.huco) | 1 | predicate phrases, `is not` negation |
| 15 | [15-fizzbuzz.huco](15-fizzbuzz.huco) | 1 | predicate with two slots |
| 16 | [16-records.huco](16-records.huco) | 2 | records, defaults, field places, possessive |
| 17 | [17-choices.huco](17-choices.huco) | 2 | choices, `depending on`, exhaustiveness |
| 18 | [18-maps.huco](18-maps.huco) | 2 | maps, map loops, `or else` on a missing key |
| 19 | [19-nothing.huco](19-nothing.huco) | 2 | `or nothing`, narrowing, greedy-literal parentheses |
| 20 | [20-errors.huco](20-errors.huco) | 2 | `fail with`, `try` / `if it fails` |
| 21 | [21-files.huco](21-files.huco) | 2 | file phrases, longest-match between `lines of` patterns |
| 22 | [22-recursion.huco](22-recursion.huco) | 2 | recursion with `giving` |
| 23 | [23-changing-param.huco](23-changing-param.huco) | 3 | `changing` slots |
| 24 | [24-sorting.huco](24-sorting.huco) | 2 | short-circuit `and`, `item (…) of` places |
| 25 | [25-tests.huco](25-tests.huco) | 2 | `test`, `check that` |
| 26 | [26-shapes.huco](26-shapes.huco) | 3 | data-carrying choices, case bindings |
| 27 | [27-types-and-generics.huco](27-types-and-generics.huco) | 3 | type annotations, `any T` |
| 28 | [28-parallel.huco](28-parallel.huco) | 3 | `do these at the same time` |
| 29 | [29-guessing-game.huco](29-guessing-game.huco) | 1–2 | `random number`, `repeat forever`, `stop`, `or else` |
| 30 | [30-bank-account.huco](30-bank-account.huco) | 2–3 | records + maps + failures + `changing` |

## Problems found while hand-checking (now fixed or recorded)

- A list literal inside a larger expression swallows `or else …` and `with …` (examples 19 and 27). Fixed with parentheses; this is grammar rule 4 (greedy literals) working as specified. It is also the strongest sign that greedy literals will trip up beginners; see open question below.
- Statement phrases whose patterns overlap (example 12) are separated by the "more fixed words" tie-break, not by longest match.
- A variable and a phrase may share a first word (examples 17 and 28) but it reads badly; the examples avoid it.

### Found by the parser (machine check)

- Example 28 named its variables `a`, `b` and `c`. `a` is an article, so the lexer drops it and `set a to …` reads as `set to …`. Renamed to `small`, `medium`, `large`; the parser now explains this mistake when it sees it.
- Example 25 calls `double of -3`. The spec said a value phrase's last input is an `operand`, which can't start with `-`. The rule is now `unary` (03-phrases.md §4, 02-grammar.md rule 10).

### Found by the interpreter (running the examples)

- Example 10 tested `full-name contains "love"`, but the name is "Ada Lovelace" and `contains` is case-sensitive, so the message it meant to show never printed. It now tests `lowercase of full-name contains "love"`.
- The checked output of every example is in `compiler/tests/expected/`; `cargo test` compares against it.

**Open question:** should the formatter add parentheses around every list literal that isn't the whole right-hand side of a `set`/`let`/`say`/`return`, so the greedy rule is always visible?
