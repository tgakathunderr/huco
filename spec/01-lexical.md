# 1. Lexical structure

## 1.1 Source files

- A HUCO source file has the extension `.huco` and **must** be UTF-8. A leading byte-order mark is ignored.
- Lines end with LF or CRLF.
- Each file is one module (see 02-grammar.md §6).

## 1.2 Tokens

The lexer turns source text into these tokens:

| Token | Examples |
|---|---|
| `WORD` | `set`, `price`, `first-name`, `x2` |
| `TYPE_NAME` | `Person`, `Integer`, `TrafficLight` |
| `NUMBER` | `42`, `3.14`, `1_000_000`, `2.5e-3`, `0xFF`, `0b1010` |
| `TEXT` | `"Hello, {name}!"`, `"""multi-line"""` |
| `POSSESSIVE` | `'s` or `’s` directly after a word |
| `SYMBOL` | `( ) , :` and the operators `+ - * / = != < > <= >=` |
| `END` | a full stop, or a line break that ends a sentence (§1.8) |
| `INDENT`, `DEDENT` | changes in indentation (§1.9) |

## 1.3 Words and names

```
WORD       = lower-letter { letter | digit | "_" } { "-" letter { letter | digit | "_" } } ;
TYPE_NAME  = upper-letter { letter | digit | "_" } ;
```

- A word that starts with a lowercase letter is a **name** (variable, field, phrase word) or a **keyword**.
- A word that starts with an uppercase letter is a **type name**. Type names must not contain hyphens.
- **Hyphens join words** when there is no space around them and a letter follows: `first-name` is one name. `x-1` is a lexical error, because a hyphen segment must start with a letter; the compiler suggests `x - 1` or `x minus 1`.
- Letters are Unicode letters (`L*` categories), so `café` and `größe` are valid names.
- Names are case-sensitive, except for the sentence-initial rule below.

**Sentence-initial capitals.** The first word of a sentence may be capitalised, as in English: `Set total to 0.` If the first word is capitalised and its lowercase form is a reserved word or an article, it is read in lowercase. A capitalised first word that is the first word of a known phrase is handled by the parser (03-phrases.md §5). Otherwise it stays a type name, which is how `Person has:` works after the article is dropped.

## 1.4 Articles

The words `a`, `an` and `the` (in any capitalisation) are **discarded** by the lexer wherever they appear outside text literals. They are not tokens. Their positions are kept for error messages only.

Consequences:
- `a`, `an` and `the` can never be names.
- `set the total to the price of the item` is exactly `set total to price of item`.

## 1.5 Numbers

```
NUMBER   = digits [ "." digits ] [ exponent ]
         | "0x" hex-digit { hex-digit | "_" }
         | "0b" ("0"|"1") { "0" | "1" | "_" } ;
digits   = digit { digit | "_" } ;
exponent = ("e" | "E") [ "+" | "-" ] digits ;
```

- `_` may separate digits for readability: `1_000_000`.
- A `.` is part of a number **only if a digit follows it**. So in `set x to 5.` the `5` is an Integer and the `.` ends the sentence.
- A number with a `.` or an exponent is a Decimal literal. Any other number is a whole-number literal (04-types.md §3).
- There are no negative literals; `-5` is unary minus applied to `5`.

## 1.6 Text

```
TEXT = '"' { char | escape | interpolation } '"'
     | '"""' { any character including line breaks } '"""' ;
escape        = "\" ( '"' | "\" | "n" | "t" | "r" | "u{" hex-digit {hex-digit} "}" ) ;
interpolation = "{" expression "}" ;
```

- Curly quotes `“` and `”` are accepted as `"`, because people paste text from documents.
- `{expression}` inside text inserts the **text form** of the expression's value (04-types.md §8). Articles are dropped inside the braces as usual.
- `{{` and `}}` produce literal braces.
- An ordinary text literal must not contain a raw line break. Triple-quoted text may; its common leading indentation is removed.

## 1.7 Comments

- `--` starts a comment that runs to the end of the line.
- `---` starts a **documentation comment**. Doc comments directly above a definition are attached to it and shown by the editor.
- Comments are not allowed inside text literals (`"--"` is just text).

## 1.8 Sentences

A **sentence** is one statement or one definition header. A sentence ends at:

1. a full stop `.` that is not part of a number, or
2. a line break, unless the line **continues** (below).

A full stop at the end of a line is optional. Several sentences may share a line if they are separated by full stops: `set x to 1. set y to 2.`

**Line continuation.** A line break does not end the sentence when:
- it falls inside unclosed parentheses, or
- the last token on the line is `,`, `and`, `or`, `followed by`, `with`, or a binary operator (`plus`, `minus`, `times`, `divided by`, `+`, `-`, `*`, `/`).

Continuation lines must be indented more than the first line of the sentence. They do not produce `INDENT` tokens.

## 1.9 Indentation and blocks

- A sentence that ends with `:` followed by a line break opens a **block**. The next non-blank line must be indented further; this produces `INDENT`. Returning to an earlier indentation level produces one `DEDENT` per level closed.
- A `:` followed by more text on the same line is an **inline block** holding exactly one statement: `if x is 0: say "zero"`.
- Indentation must use spaces. A tab in indentation is an error; the formatter replaces tabs with 4 spaces. Four spaces per level is the recommended style, but any consistent amount is valid.
- Dedenting to a level that was never opened is an error.
- Blank lines and comment-only lines are ignored for indentation.

## 1.10 Multi-word keywords

The lexer emits single words. Keywords made of several words (`followed by`, `divided by`, `or else`, `is at least`, `for each`, `otherwise if`, `depending on`, …) are recognised by the parser as fixed word sequences. Because articles are dropped first, `do these at the same time` is matched as `do these at same time`.

## Open questions

1. Should `'s` possessive be kept, given that `X of Y` already exists? (Kept for now: it is the escape hatch for field access when a phrase has the same leading words; see 03-phrases.md §6.)
2. Should Unicode operators (`≤ ≥ ≠ × ÷`) be accepted as equivalents?
3. A capitalised reserved word at the start of a sentence is read as the keyword (§1.6), so a type can't be defined as `Item has:`, `List has:`, `Test has:` or `Check is one of:`. Options: forbid type names whose lowercase form is a reserved word (with a clear error), or keep a capitalised first word as a type name when the line is a type definition (`… has:` / `… is one of:`). Found while testing the Phase 1 interpreter.
