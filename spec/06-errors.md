# 6. Failures and diagnostics

HUCO has two kinds of error: **failures**, which happen while a program runs, and **diagnostics**, which the compiler reports before it runs.

## 6.1 Failures

A failure stops the current phrase, then its caller, and so on, until a `try` catches it. If nothing catches it, the program ends with exit code 1 and prints:

```
The program stopped at line 14 of shop.huco:
    set age to answer to "Age? " as Integer
"twelve" is not a whole number, so it can't be turned into an Integer.
```

### Where failures come from

| Source | Message (summary) |
|---|---|
| `fail with E` | `E` |
| failed `check that C` | `This check failed: C` plus the values involved |
| Integer overflow | `This number got too big for an Integer` |
| division by zero | `Cannot divide by zero` |
| `item N of xs` out of range | `There is no item N; the list has L items` |
| missing map key | `The map has no key K` |
| failed `as` conversion | as in the example above |
| `first item of` / `largest in` an empty list | `The list is empty` |
| file phrases | `The file "x" does not exist`, `… could not be read`, … |
| `answer to` at end of input | `There is no more input` |
| `for each … by 0` | `The step of a counting loop can't be 0` |

### Catching failures

```huco
try:
    set data to contents of file "notes.txt"
    say data
if it fails with problem:
    say "Could not read the notes: {problem}"
```

- `problem` is a fixed `Text` variable holding the message. `with problem` may be left out.
- Variables created inside the `try` block are not visible after it.
- A failure inside the `if it fails` block is not caught by the same `try`.

### `or else`

`E or else D` gives `D` if `E` fails **or** is `nothing`; otherwise the value of `E`. Only failures raised while evaluating `E` itself are caught, not failures in `D`.

### Implementation

Failures compile to ordinary return values (a hidden flag checked after each call that can fail), not to stack unwinding. The compiler infers which phrases can fail, so calls to phrases that never fail pay nothing.

## 6.2 Diagnostics

### Principles

1. **Say what was expected, in English, and suggest a fix.** Show the user's own line with the problem marked.
2. **Suggest the nearest valid sentence.** When a sentence does not parse, the compiler compares it with every statement form and every phrase in scope (by word-level edit distance, ignoring articles) and offers the closest one or two.
3. **One root cause, one message.** After an error the parser recovers at the next sentence, and type errors caused by an earlier error are suppressed.
4. **Two styles.** The default style is explanatory. `huco build --terse` prints one line per error (`file:line:col: error[E0203]: …`) for professionals and CI. Both include the error code.
5. **Advice for newcomers.** Where a sentence uses a word from another language, or English that HUCO says another way (`print`, `else`, `is over`, `x = 5`), the error says what to write instead. Such sentences stay errors: the advice never changes what is accepted.

### Example (default style)

```
error[E0101]: I don't understand this sentence
  --> shop.huco:7
   |
 7 | add the price on to total
   |               ^^ I expected `to` here
   |
   = did you mean: add price to total
```

### Catalogue (initial)

| Code | When | Default message, shortened |
|---|---|---|
| E0001 | tab in indentation | Indentation must use spaces. |
| E0002 | `x-1` | Put spaces around `-` to subtract: `x - 1`. |
| E0003 | unclosed text | This text is missing its closing `"`. |
| E0004 | bad dedent | This line's indentation doesn't match any block above it. |
| E0101 | sentence doesn't parse | I don't understand this sentence. Did you mean …? |
| E0102 | `if` without `:` | A block must start with `:`. |
| E0103 | `otherwise` without `if` | This `otherwise` has no matching `if` above it at the same indentation. |
| E0104 | `if it fails` without `try` | `if it fails` must come straight after a `try` block. |
| E0105 | reserved word as a name | `list` is a HUCO word and can't be a name. Try `items`. |
| E0106 | adjacent slots | Two inputs in a row can't be told apart; put a word between them. |
| E0107 | unused value | This works out a value but doesn't use it. Did you mean `say …` or `set x to …`? |
| E0201 | unknown name | I don't know anything called `totl`. Did you mean `total`? |
| E0202 | type mismatch | `price` is a Decimal but `count` is an Integer; write `count as Decimal`. |
| E0203 | flexible literal used two ways | `total` is used as a whole number on line 3 and as a decimal on line 5. |
| E0204 | `x is 5 or 6` | `or` joins two conditions. Did you mean `x is 5 or x is 6`? |
| E0205 | non-Boolean condition | A condition must be true or false, but this is a list. |
| E0206 | `or nothing` used unchecked | `found` might be nothing. Check `if found is not nothing` first, or use `found or else …`. |
| E0207 | setting a `let` variable | `birth-year` was made with `let` and can't change. |
| E0208 | missing cases | This `depending on` doesn't handle `amber`. Add it or `anything else`. |
| E0209 | missing record field | A new `Person` needs a `name`. |
| E0210 | empty collection never typed | I can't tell what goes in this empty list; write `empty list of …`. |
| E0211 | ambiguous phrase call | This matches two phrases equally well: … |
| E0212 | `changing` argument not a place | `shuffle` changes its input, so give it a variable, not `list of 1 and 2`. |
| E0213 | `stop`/`skip` outside a loop | `stop` only works inside a loop. |
| E0214 | `divide` on an Integer variable | Dividing makes a decimal. Use `set n to quotient of n and 2`. |
| E0215 | parallel statements share a variable | Two statements in `do these at the same time` both change `total`. |
| E0217 | recursive phrase without `giving` | `factorial of n` calls itself, so it needs a `giving` type. |
| E0218 | can't run on the graphics card | A loop on the graphics card can only add to `total`, which was made outside it: its iterations run at the same time. |
| E0230 | missing module | There is no module `shapes` (used at line 2 of main.huco). |
| E0231 | statement in a module | A module can only define things: this statement would run whenever the module is used. |
| E0232 | private definition used elsewhere | `secret` is private to shapes.huco, so it can't be used here. |
| E0233 | standard library phrase without its `use` | `json from …` comes from the `json` module, which this program doesn't use. |
| W0301 | field name equals a phrase start | `length of x` calls the phrase; use `x's length` for the field. |
| W0302 | variable shadows a predicate word | `n is even` calls the predicate `is even`, not a comparison with the variable `even`. |

## Open questions

1. Typed failures (records instead of Text) for Layer 3, so programs can tell failure kinds apart.
2. Should uncaught failures print a full call trace by default, or only with `--trace`?
