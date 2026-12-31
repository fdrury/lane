# Lane grammar

This is Lane's **normative** syntax (LN-314, LN-326). It defines every
form a `.lane` program, a `.recipe` file, a `.liner` spec, and the
bakery may take. The design notes keep the meaning and the semantic
rules; this file keeps the shape. When the two disagree, this file is
right about syntax and the design notes are right about meaning. The
parser must agree with this grammar, and `language/stage0/tests/grammar.rs`
enforces that: it reads the grammar from this file, checks that it is
well formed and LL(1) (section 6),
checks its words and symbols against the lexer, and parses every Advent
of Code and coreutils file with a table-driven parser built from it.

Contents:

1. Notation
2. Lexical grammar
3. Name structure (checked, not lexed)
4. Programs (`.lane`)
5. Recipes (`.recipe`), specs (`.liner`), and the bakery
6. LL(1): conflicts and left-factorings
7. Outside the grammar: layout, and what the parser reads only to explain

---

## 1. Notation

The grammar is written in Wirth's EBNF, the notation of the Oberon report
and of Go's specification, with two additions from ISO 14977 that only
the lexical grammar uses: `-` (except) and `? ... ?` (a character named
in words). Each production is a name, `=`, an expression, and `.`:

| Form | Meaning |
|------|---------|
| `"while"` or `'"'` | A terminal: a keyword or symbol in the syntax, characters in the lexical grammar |
| `a b` | `a` followed by `b` |
| `a \| b` | `a` or `b` |
| `[ a ]` | `a` or nothing |
| `{ a }` | `a` repeated zero or more times |
| `( a )` | grouping |
| `"a" .. "z"` | one character in the range (lexical only) |
| `a - b` | what `a` matches, except what `b` matches (lexical only) |
| `? text ?` | a character described in words (lexical only) |
| `(* text *)` | a comment: the note on the production after it |

Names written in **CamelCase** are syntactic productions, built from
tokens. Names in **lower_snake_case** are lexical productions, built from
characters; the syntax uses seven of them as token classes: `name`,
`whole_number`, `decimal_number`, `float_number`, `bit_pattern`,
`text_literal`, and `proof_mark`.
Every production has a note. A note that starts **Checked:** names a
rule the compiler enforces beyond the grammar: it is semantic, it stays
in the design notes, and the note gives its rule and diagnostic code.
Everything else in a note is syntactic.

**Why this notation.** Ada's reference manual writes its syntax in a BNF
variant (`::=`, `[ ]`, `{ }`), one rule at a time inside the prose, with
italic prefixes such as *subtype_*`name` that hint at a semantic category
without changing the syntax; legality rules come after each rule, in
their own paragraph. Go's specification writes Wirth's EBNF in small
blocks beside the prose for each construct, lower-case names for tokens
and CamelCase for syntax, and resolves its one ambiguity (a composite
literal in an `if` header) in prose. Wirth's Oberon report uses the same
EBNF, very compactly, and collects the whole syntax again in an appendix.
This file follows Go: the same notation and naming, small blocks per
construct, and Ada's separation of syntax from legality as the
**Checked:** notes. Unlike Go it resolves the header ambiguity in the
grammar itself (section 6), so a table-driven parser needs no flag.

The start symbols are `Program` (a `.lane` file), `Recipe`, `Spec` (a
`.liner` file), and `Bakery` for the syntax, and `source_text` and
`name_structure` for the lexical grammar.

---

## 2. Lexical grammar

Source text is 7-bit ASCII (R21). The lexer reads the longest token it
can at each point (`<<%` before `<<`, `<=` before `<`, a keyword before a
name). Spaces, tabs, line ends, and comments separate tokens and are
otherwise insignificant (R40); the layout rules of section 7 are checked
separately.

```ebnf
(* A source file: tokens separated by white space and comments. Any
   other character, and any character outside 7-bit ASCII, even in a
   comment, is L0101. *)
source_text = { white_space | comment | token } .

(* Space, tab, and line ends separate tokens and mean nothing else (R40). *)
white_space = " " | tab | line_feed | carriage_return .

(* The horizontal tab. *)
tab = ? character 9, horizontal tab ? .

(* A line feed ends a line, and ends a comment. *)
line_feed = ? character 10, line feed ? .

(* A carriage return, as in a Windows line end. *)
carriage_return = ? character 13, carriage return ? .

(* A comment runs from `//` to the end of the line (R40). `///` is a
   comment too (Cookbook doc comments are proposed). There are no block
   comments: `/*` is L0108. Checked: an `else` that only exits needs a
   comment saying why (R49, L0210). *)
comment = "//" { comment_character } .

(* Anything but a line feed. *)
comment_character = printable | tab | carriage_return .

(* A proof line's mark (LN-206): two minus signs and a space, first on
   a line (only spaces and tabs before it). A proof line is not a
   comment: it is lexed and parsed like code, and ends at its `;`. It
   may go on over several lines; each line it goes on to starts with
   the mark too, which the lexer reads as part of the line and not as a
   token, so only the first mark is a `proof_mark` (L0112 for a line
   that goes on without it). Anywhere else `--` is an error token. *)
proof_mark = "-" "-" " " .

(* The printable ASCII characters, space to tilde. *)
printable = " " .. "~" .

(* One token. Where two could match, the longer one wins. *)
token = keyword | name | whole_number | decimal_number | float_number | bit_pattern
      | text_literal | proof_mark | operator | error_token .

(* An ASCII letter. *)
letter = "A" .. "Z" | "a" .. "z" .

(* A decimal digit. *)
digit = "0" .. "9" .

(* A word: a letter, then letters, digits, and underscores. *)
word = letter { letter | digit | "_" } .

(* A name: any word that isn't a keyword where it stands. Names and
   keywords ignore case (R28): `Airspeed__KNOTS_q` is `airspeed__knots_q`,
   and `END` is the keyword `end`. Section 3 gives a name's inner
   structure. A proof keyword is a name outside proof lines (K11). *)
name = word - keyword .

(* The keywords: each is reserved everywhere in its own kind of text, and
   is a name elsewhere (R93, K11). The source keywords are reserved in
   every `.lane`, `.liner`, and `.recipe` file and in the bakery; the
   proof keywords only inside a proof line, after its `-- ` (LN-206),
   as SPARK's aspect names and Frama-C's ACSL words are only words in
   their annotations. The declarations keywords are reserved only in the
   files that declare types, recipes and `.liner` specs: in a `.lane`
   program `ordered` is a word like any other. They are the lexer's
   `KEYWORDS` table, which
   `lane keywords` prints with each word's scope. Two more scopes have
   words with no token of their own (LN-512): the bakery's scheduling
   words (`task`, `interrupt`, `step`, `initial`, `every`, `separation`,
   `deadline`, `budget`, `vector`, `clock`, `core`, `health`) are
   reserved only in the bakery, where they name no block (`BakeryWord`);
   and `channel`
   and `shared` are only the last word of a connection's name, as
   `queue` is of a collection's, so they lex as part of a name. A
   keyword ignores case, as a name does (R28), and is written in lower
   case: `True` is `true`, with a warning (L1380, LN-1481). *)
keyword = source_keyword | proof_keyword | declarations_keyword .

(* The keywords of source text, reserved everywhere. *)
source_keyword = "all" | "and" | "as" | "ascending" | "choice" | "compare" | "constant"
        | "delta" | "denominator" | "descending" | "else" | "encoding"
        | "end" | "equals" | "false" | "first" | "for"
        | "function" | "gives" | "if" | "in"
        | "is" | "last" | "leave" | "lib" | "local" | "mod" | "narrow"
        | "not" | "null" | "of" | "offset" | "on" | "or" | "order" | "outcome"
        | "procedure" | "range" | "reading" | "record"
        | "rem" | "restart" | "return" | "start" | "to"
        | "true" | "type" | "unit" | "unused" | "use" | "variable" | "void"
        | "wrapping" | "xor" | reserved_word .

(* The keywords of proof lines (LN-206), reserved only inside one, from
   its `-- ` to its `;` (K11): outside, `from` or `invariant` is a
   word like any other, so a type may be called `invariant`. *)
proof_keyword = "decreases" | "derives" | "ensures" | "from" | "invariant"
              | "recursion" | "requires" .

(* The keywords of the files that declare types, recipes and `.liner`
   specs (LN-300, K11). *)
declarations_keyword = "ordered" .

(* Keywords no syntax uses: `queue`, `set`, and `map` are only ever the last
   word of a collection's name (R89). `out` is no keyword (K6); the parser
   still explains `in` or `out` before a parameter (L0624). *)
reserved_word = "map" | "queue" | "set" .

(* A whole number. Up to three digits have no `_`; four or more are
   grouped by threes from the right (R105, LN-1402): `999`, `1_000`,
   `2_015`, `4_294_967_295`. Other grouping is L0107. Every whole number but `0`
   carries its name, `5__metres_i` (LN-1144, L0311), or is written in
   binary or hex with its name, a raw code (`0xFFF__kilopascals_i`,
   LN-994). Any other letter or `_` straight after a number is L0106:
   there are no other suffixes. Checked: the name's unit is one the
   recipes declare (L0710) and the one where the number stands (L0712,
   L0713, L0313); and it is a whole number of at most 128 bits, at most
   170_141_183_460_469_231_731_687_303_715_884_105_727, or
   170_141_183_460_469_231_731_687_303_715_884_105_728 straight after a
   unary `-`; one beyond 64 bits is a 128-bit number (LN-1343, LN-1403,
   L0106). *)
whole_number = ( short_digits | grouped_digits ) [ "__" number_name "_i" ]
             | bit_pattern "__" number_name "_i" .

(* A named number's unit (LN-1144): a letter, then letters, digits, and
   single `_`. The letter after it says the number's form (L0312): `_i`
   a whole number, `_q` fixed point, `_f` a float. *)
number_name = letter { letter | digit | "_" letter | "_" digit } .

(* One to three digits. *)
short_digits = digit [ digit [ digit ] ] .

(* Four or more digits in groups of three from the right. *)
grouped_digits = short_digits "_" three_digits { "_" three_digits } .

(* Exactly three digits. *)
three_digits = digit digit digit .

(* A decimal number: digits on both sides of the point (`1.` is L0106).
   The fraction groups by threes from the point from four digits (R105,
   LN-1402): `0.125`, `0.000_5`, `0.000_25`. A
   point followed by a second point ends the number: `1..5` is `1`, `..`,
   `5` (LN-010, LN-1127). A fixed-point number (`_q`, LN-108) carries
   its name (LN-1144): `2.5__volts_q`, or with no fraction `5__volts_q`;
   bare, it is `0.0` only (L0311). *)
decimal_number = short_digits "." fraction [ "__" number_name "_q" ]
               | grouped_digits "." fraction [ "__" number_name "_q" ]
               | ( short_digits | grouped_digits ) "__" number_name "_q" .

(* A float (R59, R60): a decimal number and its name, `_f` (LN-1144),
   or bare `f` for zero, so its fractional part is always shown:
   `0.5__count_f`, `0.0f`, never `1__count_f` (L0312) or `1.f` (L0106).
   An exponent may follow the fraction, its sign always written (LN-621):
   `6.022e+23__count_f`, `1.0e-300__count_f`; `1.0e300__count_f` is
   L0106, and so is an exponent on anything but a float. The decimal part
   groups as any decimal number does (R105). Checked: a bare float is 0
   (L0311); it names the float nearest its exact value, ties to even (one
   rounding): binary64, or binary32 where its unit's recipe says `float
   32` or what it meets is binary32 (LN-620); it must have one, neither
   too large nor so near zero that it would be 0 (L0106). *)
float_number = ( short_digits | grouped_digits ) "." fraction [ exponent ]
               ( "f" | "__" number_name "_f" ) .

(* A float's exponent: `e`, a sign, and its digits (four or fewer, so no
   `_`). *)
exponent = "e" ( "+" | "-" ) digit { digit } .

(* A fraction's digits: up to three with no `_`, more in threes from the
   point, the last group shorter. *)
fraction = short_digits
         | three_digits { "_" three_digits } "_" short_digits .

(* A bit pattern (R61, R63): hex after `0x`, binary after `0b`, at most
   64 bits (L0106). More than four digits are grouped by fours from the
   right (R105, L0107): `0xFFFF_FFFF`. A bit pattern has no unit, so no
   name; with a name it is a whole number, a raw code, at most 2^127 - 1,
   held in 128 bits beyond 64 (`0b1111_1111_1111__kilopascals_i`, LN-994,
   LN-1144, LN-1576, L0106). *)
bit_pattern = "0x" hex_digits | "0b" binary_digits .

(* Hex digits, grouped by fours. *)
hex_digits = hex_digit [ hex_digit [ hex_digit [ hex_digit ] ] ]
             { "_" hex_digit hex_digit hex_digit hex_digit } .

(* A hex digit, in either case. *)
hex_digit = digit | "A" .. "F" | "a" .. "f" .

(* Binary digits, grouped by fours. *)
binary_digits = binary_digit [ binary_digit [ binary_digit [ binary_digit ] ] ]
                { "_" binary_digit binary_digit binary_digit binary_digit } .

(* A binary digit. *)
binary_digit = "0" | "1" .

(* A text literal, on one line (an unclosed one is L0102). There is no
   separate character literal: `"0"` is a text of one character, and
   the checker gives it the type its place needs (R21). Adjacent
   literals are joined by the syntax (`TextLiteral`, LN-343). *)
text_literal = '"' { text_character | escape | brace | hole } '"' .

(* Any printable character but the quote, the backslash, and the braces;
   a tab too. *)
text_character = printable - ( '"' | "\" | "{" | "}" ) | tab .

(* An escape (LN-211): backslash, quote, line feed `n`, tab `t`, carriage
   return `r`, bell `a`, backspace `b`, escape `e`, form feed `f`,
   vertical tab `v`. Any other is L0103. *)
escape = "\" ( "\" | '"' | "n" | "t" | "r" | "a" | "b" | "e" | "f" | "v" ) .

(* A brace in text is written twice (LN-253); a lone `}` is L0115. *)
brace = "{{" | "}}" .

(* A hole (LN-253): a name or a field path whose value is written into
   the text, `{distance__kilometres_i}` or `{car.speed__count_i}`, or a
   call, an element, or a field of one (LN-1240),
   `{total__count_i(xs__count_i)}`, `{grid__character[first + k]}`,
   `{spot__spot(k).x__count_i}`, and after a colon outside its brackets,
   with no spaces, the name of a format from the bakery (LN-484),
   `{total__cents_i:money}`. The lexer takes a `hole_value` as written
   and the parser reads it as a `Postfix` expression; inside its brackets
   any expression goes, but no `"`, `{` or `}`. It holds no operator
   outside its brackets (L0115).
   Checked: the value can be shown as text (R120, L0860), and a float
   always names a format (LN-960, `{x__metres_f:two_places}`); a format is one
   the bakery of the file's own project declares (L0340, LN-526) and
   suits the value (L0341 to L0343). *)
hole = "{" ( word { "." word } | hole_value ) [ ":" word ] "}" .

(* A name, then calls, indices, fields, and methods, at least one call or
   index, each bracket's inside any characters but `"`, `{`, `}`, and a
   line break, balanced. *)
hole_value = word { "(" { text_character } ")" | "[" { text_character } "]"
                  | "." word } .

(* The symbols of the syntax. *)
operator = ":=" | ":" | "::" | "=="| "!=" | "<" | "<=" | ">" | ">=" | "+" | "-"
         | "*" | "/" | "+%" | "-%" | "*%" | "<<" | ">>" | "<<%" | ">>%"
         | "." | ".." | "," | ";" | "?" | "(" | ")" | "[" | "]" | "{" | "}" .

(* Symbols the lexer reads only so that the error can name the fix: `++`
   and `--` (L0111) and `+=` and `-=` (L0110) were removed (LN-316), and
   there is no `%` (L0116, R64). No syntax uses them. `--` followed by a
   space, first on a line, is a `proof_mark` instead. *)
error_token = "++" | "--" | "+=" | "-=" | "%" .
```

The lexer also reads `=`, `!`, `/=`, and `*=` (L0104, L0105, L0110)
and stands in another token so that one mistake gives one error; they
are not tokens of Lane.

---

## 3. Name structure (checked, not lexed)

To the lexer and the parser every name is one `name` token. Its inner
structure, `description__unit` and its endings (R1, R3, R29, R44, R70,
R82, R89), is checked by the checker (`names.rs`), because splitting the
part after `__` needs the units the recipes declare. The grammar below
is as much of it as is syntactic; it is not part of the token grammar.

```ebnf
(* Every name is one of these two shapes. Checked: shape rules, no
   trailing `_`, no `___`, at most one `__` (L0403); every constant UPPER,
   known when compiling or worked out while running; variables (record
   values too), parameters, functions, units, and type names lower
   snake case (R31, R79, LN-003, LN-1317; warnings L0901, L0902, and
   L0906 for a capital in a type's name). *)
name_structure = value_name | plain_name .

(* A value's name: free description, `__`, then its unit and endings
   (R3, R29). Checked: the unit after `__` is declared in a recipe or
   built in (R96); a function's name has one, as its result's unit (R66,
   L0405). *)
value_name = description "__" unit_part .

(* A name with no unit: a procedure that gives nothing, a context
   (`context_`, or `loop_` for one that loops, and at least one more
   word, R39, L0401, L0402), a type, a
   unit, a dimension (R56, L0634), a package. *)
plain_name = letter { letter | digit } { "_" name_word } .

(* The words before `__`, starting with a letter. *)
description = letter { letter | digit } { "_" name_word } .

(* The unit and its endings: the unit's own words (`metres_per_second`),
   then `_` and the representation letter, `i`, `q`, `r`, or `f`, for a
   number (R70, L0409); then `_n`, always last, when the value is
   nullable (`_i_n`, `flag_n`; on an array, the elements are nullable;
   R82, LN-005); a collection's kind comes last
   (`_queue`, `_set`, `_map`), and a map's key and value types are joined
   by `_to_` (R89, R95). Checked: the checker splits it, using the
   recipe's units. *)
unit_part = name_word { "_" name_word } .

(* One word of a name: letters and digits. *)
name_word = ( letter | digit ) { letter | digit } .
```

---

## 4. Programs (`.lane`)

### 4.1 Files and declarations

```ebnf
(* A `.lane` file: its `use` lines first (R26, L0840), then its
   constants, variables, functions, and procedures. Records, choices,
   outcomes, encodings, text types, and units belong in a recipe
   (L0802). *)
Program = { UseLine } { Item } .

(* An import: `use local common::parsing { line_length__count_i };`, or
   from a dependency, `use lib geodesy::distance {
   great_circle__nautical_miles_q, nautical_miles };`. Every imported
   item, a function, constant, type, or unit from the package's `.liner`,
   is listed, with no wildcard and no trailing comma (R26, L0840).
   Checked: a `lib` package's dependency is pinned in the bakery (L0842);
   every item is public, used, and doesn't clash, a type with one the
   file's recipes declare too (L0843, L0845, L0846); every type or unit
   an imported item names is listed or read from a recipe (L0849); no
   cycles (L0844). *)
UseLine = "use" ( "local" | "lib" ) ModulePath "{" UseItem { "," UseItem } "}" ";" .

(* An imported item, and its new name in this file after `as` (R119,
   LN-668): `use local common::parsing { line_length__count_i as
   width__count_i };`. The new name is the item's only name in the file.
   It renames only the part before `__`, so the unit stays the item's,
   and keeps a constant's capitals and a routine's lower case; a type is
   not renamed (L0260). *)
UseItem = name [ "as" name ] .

(* A package's path from the project root, `common::parsing` for
   `common/parsing.lane` (R26, LN-006), its names joined by `::` with no
   space between the colons, as a bakery program's path is: the lexer
   reads `::` so written as one symbol. Checked: the earlier `.` between
   the names, or a space inside `::` (two `:`), is L0300, whose help gives
   the path. *)
ModulePath = name { "::" name } .

(* A declaration at the top of a file. *)
Item = ConstantDeclaration | ModuleVariable | Routine .

(* A constant always has its value (L0629). Checked: its size may come
   from its value (R109, L0852); in a block, a constant whose value is a
   view holds the view, with its lengths, even those known only when the
   program runs (LN-1103). *)
ConstantDeclaration = "constant" DeclaredName ":=" Initializer ";" .

(* A variable at the top of a file has its value where it is declared,
   since any procedure may read it (R112, L0629). *)
ModuleVariable = "variable" DeclaredName ":=" Initializer ";" .

(* A variable in a block may be declared with no value (R112). Checked:
   it is assigned on every path before it is read (L0628). *)
LocalVariable = "variable" DeclaredName [ ":=" Initializer ] ";" .

(* A declaration in a block. *)
LocalDeclaration = ConstantDeclaration | LocalVariable .

(* A declared name with its sizes, then its range, then a fixed-point
   value's delta, then a set's order, in that order (L0722). Checked:
   whole and fixed-point numbers declare a range where R22 requires one
   (L0720-L0725); every fixed-point (`_q`) value declares a delta, a
   constant's after its name and sizes, and nothing else does (L0303). *)
DeclaredName = name [ Sizes ] [ Range ] [ Delta ] [ Order ] .

(* An array's sizes, or a collection's capacity: one size `[64]`, a
   choice's name `[heading]` (R102), or every dimension named, one
   bracket each, `[x: 140][y: 140]` (R56, LN-1656). A dimension's name
   is read as an expression so the grammar stays LL(1) (LN-392).
   Checked: it is a plain word, not a value's name or a keyword
   (L0634); names are unique (L0635); one dimension has no name
   (L0638); two or more must each be named (L0633); every dimension in
   one bracket with commas, the form before LN-1656, is L0221; a
   collection has one capacity (L0820). A local of an
   array parameter's shape is `[same as xs]` (LN-058), read the same way:
   the expression is the word `same`, then `as` and the parameter's name.
   Checked: in a routine, a parameter of it that is an array, the value
   the parameter itself (L0868), its most stated (L0869). *)
Sizes = SizeBracket { SizeBracket } .

(* One bracket of sizes: a size, a dimension's name and size, or
   `same as` and a parameter's name. *)
SizeBracket = "[" Expression [ ":" Expression | "as" name ] "]" .

(* A whole number's range (R22): `range -10 .. 10`, both bounds
   included, or `range ?` for a range the compiler calculates (R98); a
   fixed-point value's too, `range 0.0 .. 60.0 delta 0.001`. The bounds
   are header expressions (section 6), so a function's result range may
   be followed by its body's `{`. Checked: the bounds are constant and in
   order (L0722); `?` only on locals (L0721), and calculable (L0723);
   `range 0 to 120`, the form before LN-010, is L0230. `wrapping` after
   the bounds makes the range a circle (LN-028): `range 0 .. 359__degrees_i
   wrapping`, whose arithmetic is `+% -% *%`. Checked: on a whole number
   or fixed-point value that can't be null (L1280), of 2 to 2^61 values
   (L1281), before a delta (L1289). A bounded fraction (`_r`, LN-066)
   writes its largest denominator after its bounds: `range 0 ..
   10__ratio_r denominator 1_000`. Checked: every fraction has both
   (L1296), the bound is 1 to 2_147_483_647 (L1296), and only a
   fraction has one (L1297). *)
Range = "range" ( "?" | HeaderExpression ".." HeaderExpression [ "wrapping" ]
                  [ "denominator" HeaderExpression ] ) .

(* A fixed-point value's delta, the step between its values (LN-108):
   `delta 0.01`, `delta 1/256`. A header expression, as a range's bounds
   are. Checked: it is 1/N for an N from 2 to 10^18 with no prime factor
   but 2 and 5 (L0304); a fixed-point range's bounds are numbers that are
   multiples of it, or fixed-point constants of the same delta (L0305). *)
Delta = "delta" HeaderExpression .

(* A set's sort order (R103): `order (count__count_i descending,
   letter__character ascending)`, or `order (descending)`. Checked: every
   field once, each with its direction; not the default order (L0833). *)
Order = "order" "(" OrderKey { "," OrderKey } ")" .

(* A field and its direction, or a direction alone for a set of single
   values. Checked: which of the two a set needs, and a missing
   direction (L0833). *)
OrderKey = name [ Direction ] | Direction .

(* A sort direction. *)
Direction = "ascending" | "descending" .

(* A declaration's value, or the value of an assignment: an expression,
   or a list in braces (R42, R113). *)
Initializer = Expression | InitList .

(* A list in braces: empty `{}` for a collection (R83, R121), a fill
   `{ all := 0 }` (LN-482; `{ all 0 }` is L0233), or items, each
   followed by a comma, the last too (L0602). *)
InitList = "{" [ ListBody ] "}" .

(* A fill, or items. Either every item names its choice member, `{
   NORTH__HEADING := EAST__HEADING, ... }` (R102), or none does (L0828).
   A keyed list may start with `all := value,` for the members it
   doesn't name (LN-482): `{ all := 0, NORTH__HEADING := 5, }`; `all`
   comes only first, and a fill alone has no comma (L0234). The first
   item is left-factored, so its key is read as an expression (LN-393).
   Checked: that key is a choice member's name; every member once, or at
   most once after `all` (L0828). *)
ListBody = "all" ":=" Initializer [ "," name ":=" Initializer "," KeyedItems ]
         | InitList "," PlainItems
         | Expression ( "," PlainItems | ":=" Initializer "," KeyedItems ) .

(* The rest of a list without keys. *)
PlainItems = { Initializer "," } .

(* The rest of a list with keys. *)
KeyedItems = { name ":=" Initializer "," } .
```

### 4.2 Functions and procedures

```ebnf
(* A function or procedure with its proof lines and body, then `end` and
   its own name, with a `;`, as a context ends (LN-1653, R39): `} end
   solve;`. Checked: a body ending in a bare `}` is L0220; another name
   is L0404; a missing `;` is L0219. *)
Routine = RoutineHeader { RoutineProof } Block "end" name ";" .

(* A routine's name, parameters, and result range and order. Checked:
   a function's name carries its result's unit (R66, L0405); a
   procedure's carries one only if it gives a result (R37); one name
   only (L0407); `function void` is a procedure (L0208). *)
RoutineHeader = ( "function" | "procedure" ) name "(" Parameters ")"
                [ Range ] [ Delta ] [ Order ] .

(* `void` for none (an empty `()` is L0201), or a list. *)
Parameters = "void" | ParameterList .

(* Parameters separated by commas, with no trailing comma (LN-394), as
   in a `use` list. Checked: `procedure p(a__flag,)` is L0216. *)
ParameterList = Parameter { "," Parameter } .

(* A parameter, always by value: there are no `in`/`out` modes (R37,
   L0624). Checked: whole numbers declare a range (R22). *)
Parameter = name [ ParameterShape ] [ Range ] [ Delta ] [ Order ] .

(* An array parameter takes any length (R75): `name[]`, or every
   dimension named with no size, one bracket each, `grid__flag[x:][y:]`
   (R56, LN-1656). Checked: a size is L0413; one dimension has no name
   (L0638); several brackets without names are L0633; commas between
   names are L0221. *)
ParameterShape = "[" ( "]" | name ":" "]" { "[" name ":" "]" } ) .

(* A proof line after a signature (LN-206), each on its own line: a
   precondition, a postcondition, a recursion's measure and depth
   (LN-550), or the inputs a result is derived from (LN-543). In any
   order. Checked: `requires` and `ensures` are flags, and `ensures` may
   name the result by the function's name (R66, L0908); a measure is a
   whole number and the depth a constant one at least 0 (L0908); a
   routine that recurses, directly or through others, has both, and the
   routines of a cycle state one depth (R5, L0619, L0940, L0941); a
   routine that doesn't recurse has neither (L0912); `derives` names the result, or one of its
   fields, and parameters, or their fields, each once (L0913), and must
   cover what the flow derives (L0914). A contract without `-- ` is
   L0217. *)
RoutineProof = proof_mark ( "requires" Expression | "ensures" Expression
                          | "decreases" Measures | "recursion" "<=" Expression
                          | "derives" ProofPath "from" "(" ProofInputs ")" ) ";" .

(* A recursion's measure: one whole number, or a list compared in order
   (LN-773), `-- decreases m__count_i, n__count_i;`: each recursive call
   makes the first smaller, or keeps it and makes the next smaller, and
   so on. Checked: every routine of a cycle states as many (L0999). A
   loop's `decreases` is one expression (LoopProof). *)
Measures = Expression { "," Expression } .

(* What a result is derived from: `void` for nothing, or a list. *)
ProofInputs = "void" | ProofPath { "," ProofPath } .

(* A result or parameter, or one of its fields: `x__brake_state` or
   `x__brake_state.force__newtons_i`. *)
ProofPath = name [ "." name ] .
```

### 4.3 Blocks and statements

```ebnf
(* A block: a loop's proof lines, its declarations, each with its
   predicate, then its statements (R97). Checked: the parser reads a
   declaration anywhere and the checker reports one after a statement
   (L0627); a name doesn't reuse an enclosing one (L0607); every path
   through a context ends in `leave`, `restart`, or `return` (R7). *)
Block = "{" { LoopProof } { LocalDeclaration { Predicate } } { Statement } "}" .

(* A loop's proof line, first in its block (LN-206): a measure that is
   at least 0 on every pass and smaller at every `restart` (LN-012), or
   a condition true each time the block starts (LN-549). Checked: the
   block is the only block of a context that restarts (L0910); a
   measure is a whole number and an invariant a flag (L0908). *)
LoopProof = proof_mark ( "decreases" | "invariant" ) Expression ";" .

(* A variable's predicate, right after its declaration (LN-546): true
   after every store, so every read may assume it. Checked: a flag that
   names the variable, after a variable, not a constant (L0911). *)
Predicate = proof_mark "invariant" Expression ";" .

(* A statement. There is no bare `if` (L0209), no `for` outside a start
   line (L0212), and no loop keyword: loops are contexts (R7). *)
Statement = Context | Exit | Return | Discard | CallOrAssignment .

(* `leave context_x;` or `restart loop_x;`, with an optional guard
   (R8, R47). Checked: the name is an enclosing context (R8); a context
   a `restart` names, and every for-each, is a loop, named `loop_`
   (L0307). *)
Exit = ( "leave" | "restart" ) name [ "if" Expression ] ";" .

(* `return`, with a value in a function or a procedure that gives one,
   and an optional guard: `return null if x__count_i_n is null;` (R47,
   R91). *)
Return = "return" [ Expression ] [ "if" Expression ] ";" .

(* `null := f(x);` deliberately drops a result. *)
Discard = "null" ":=" Expression ";" .

(* A call of a procedure, `write_output(line__text);`, or an assignment
   to a place, `grid__flag[x: first][y: last] := true;`. There is no
   statement `x.f(args);` (R85, L0809) and no `x++` or `x += 1` (L0111,
   L0110). Checked: the place is a variable, an element, a field, or a
   view of a variable (R84, R113); a call's result isn't dropped
   (L0612). *)
CallOrAssignment = name ( Arguments | { PlaceStep } ":=" Initializer ) ";" .

(* One step into a place: an index, view, or named bracket, or a field. *)
PlaceStep = Bracket | "." name .
```

### 4.4 Contexts

```ebnf
(* A named context (R7, R39): `start context_x ... end context_x;`, its
   end a statement's, with a `;` (LN-1515; a missing one is L0219), or
   `start loop_x ... end loop_x;` for one that loops.
   Checked: the name starts with `loop_` for a for-each, whatever its
   body, and when a `restart` names the context, from any arm or a
   context inside it, and with `context_` otherwise (L0401, L0307,
   LN-1012, LN-1383); a for-each that never restarts is L0918, a
   warning; `end` repeats it (L0404). *)
Context = "start" name ContextBody "end" name ";" .

(* What a context does: run a block, take one of its arms (R46, R47),
   run once per item (R76), or act on each case of a value (R81). *)
ContextBody = Block | IfArms | ForEach | OnBranches .

(* Arms on the start line: `if a { ... }`, optionally `else { ... }`. A
   chain with `else if` ends in `else` (R49). Checked: the parser reads a
   chain without it and the checker reports it (L0211); `else` that only
   exits has a comment (L0210). *)
IfArms = "if" HeaderExpression Block [ "else" ( Block | ElseIfArms ) ] .

(* An `else if` arm, after which the chain must still end in `else`. *)
ElseIfArms = "if" HeaderExpression Block "else" ( Block | ElseIfArms ) .

(* `for item__unit in array { ... }` (R76): the item is a read-only copy
   of each element in turn. *)
ForEach = "for" name "in" HeaderExpression Block .

(* `on value { ... }` (R81), `on compare(a, b) { ... }` (R20), or
   `on narrow(raw to dest) { ... }` (LN-547). Checked: every case handled
   exactly once (L0811 for `else`, L0829-L0832); a `compare`'s arms are
   `above`, `overlap`, and `below`, each once (L0880); a narrowing's are
   `FITS__NARROWED`, alone, and `TOO_LOW__NARROWED` and
   `TOO_HIGH__NARROWED` (L0954). *)
OnBranches = "on" ( CompareHead | NarrowHead | HeaderExpression )
             "{" { OnBranch } "}" .

(* Checked narrowing (LN-017, LN-547, K9): the value, a name or a field
   that isn't nullable (L0952), validated into `dest`, a local variable
   declared with a range of the same unit (L0950, L0953). In
   `FITS__NARROWED` the value has been stored in `dest`; the compares are
   live code, not a check (R100). A destination with a predicate needs
   `INVALID__NARROWED`, not built yet (L0951). *)
NarrowHead = "narrow" "(" Expression "to" name ")" .

(* The three-way comparison (R20, LN-008), written only here: two whole
   numbers or two floats of one unit (L0834, L0712). With no declared
   error band (R12), `overlap` means equal. *)
CompareHead = "compare" "(" Expression "," Expression ")" .

(* One branch: its cases, shared by listing them (R81), then its block. *)
OnBranch = OnLabel { "," OnLabel } Block .

(* A choice or outcome member, `null`, or `not null` (R94). *)
OnLabel = name | "null" | "not" "null" .
```

### 4.5 Expressions

Lane has no operator precedence (R14): a chain of operands may repeat one
associative operator, or mix `+` and `-`, read left to right (`a - b - c`
is `(a - b) - c`, LN-1655), and anything else takes parentheses. The
grammar states this directly, so `a + b * c` is not a sentence of Lane
(the parser reports it as L0301, and `a / b / c` as L0302).

The operators take arrays and views as operands as well as single
values (LN-590): `c__count_i := a__count_i + 1__count_i;` is the same syntax as
on numbers. Where an array operation may stand, the shapes of its
arrays, and their elements are checked, not syntax (L0920-L0924).

The expressions after `range`, after `if` and `on` on a start line, and
after `for ... in` are **header expressions**: the same as an expression
except that a record literal (`point { ... }`) may not stand at their
top level, because there `name {` begins the block. Inside parentheses,
brackets, and arguments it may (section 6, LN-391).

```ebnf
(* An expression: an operand, or a chain. `not` has no binding order
   (R14, LN-007): an operand that starts with `not` never stands in a
   chain of `and` or `or`, first or later, so `(not p) and q` or
   `not (p and q)` says which is meant (L0301). *)
Expression = NotOperand [ OtherChain ] | PlainOperand [ Chain ] .

(* A chain of one associative operator, a chain of `+` and `-`, or a
   single other operator and its right operand (R14). No operand of `and`
   or `or` starts with `not`. *)
Chain = "and" PlainOperand { "and" PlainOperand }
      | "or" PlainOperand { "or" PlainOperand }
      | OtherChain .

(* The chains other than `and` and `or`, which may follow an operand
   that starts with `not`: `(not p) xor q` needs no parentheses, since
   `not (p xor q)` is the same. *)
OtherChain = AddOperator Operand { AddOperator Operand }
           | "*" Operand { "*" Operand }
           | "+%" Operand { "+%" Operand }
           | "*%" Operand { "*%" Operand }
           | "xor" Operand { "xor" Operand }
           | SingleOperator Operand .

(* `+` and `-`, which mix in one chain, read left to right (LN-1655):
   `a - b - c` is `(a - b) - c`. Checked: one unit on both sides (R96). *)
AddOperator = "+" | "-" .

(* Operators that can't be chained: division (which says how it rounds,
   R104), remainder and modulo (R64), wrapping subtraction, comparisons
   (R19), shifts and rotations (R63). Checked: the operand types (R4,
   R17, R63); `and` and `or` stop early (R106). *)
SingleOperator = "/" | "rem" | "mod" | "-%" | "==" | "!=" | "<" | "<="
               | ">" | ">=" | "<<" | ">>" | "<<%" | ">>%" .

(* An operand: one that starts with `not`, or another. *)
Operand = NotOperand | PlainOperand .

(* `not` and the one primary it applies to, optionally tested for null.
   `not not p` takes parentheses. *)
NotOperand = "not" Primary [ NullTest ] .

(* An operand with no `not`, optionally tested for null (R94): `x is
   null`, `x is not null`. Checked: `== null` is an error (R94). *)
PlainOperand = PlainUnary [ NullTest ] .

(* The null test's words; or, read the same way, a dimension mapped to a
   parameter's name in a bracket, `x is row` (LN-475). Checked: `is`
   and a name only as a bracket's mapping (L0639). *)
NullTest = "is" ( [ "not" ] "null" | name ) .

(* An optional `-` applies to one primary: `- -x` takes parentheses. *)
PlainUnary = [ "-" ] Primary .

(* An atom followed by indexes, views, fields, and method calls. *)
Primary = Atom { Suffix } .

(* A name, a call `f(x)`, a record literal `point { ... }` (R87), or a
   common atom. A name may be qualified by its module, `parsing::f(x)`
   (LN-006). Checked: the path is the end of a module path a `use` line
   of the file imports, one only (L1381, L1382), and the item is in that
   line's list, by its name in this file (L1383). *)
Atom = QualifiedName [ Arguments | RecordBody ] | CommonAtom .

(* A name, perhaps after the path of the module it is imported from. *)
QualifiedName = name { "::" name } .

(* A header expression: an expression with no record literal at its top
   level. *)
HeaderExpression = HeaderNotOperand [ HeaderOtherChain ]
                 | HeaderPlainOperand [ HeaderChain ] .

(* A chain in a header expression: no operand of `and` or `or` starts
   with `not` (LN-007). *)
HeaderChain = "and" HeaderPlainOperand { "and" HeaderPlainOperand }
            | "or" HeaderPlainOperand { "or" HeaderPlainOperand }
            | HeaderOtherChain .

(* The chains other than `and` and `or` in a header expression. *)
HeaderOtherChain = AddOperator HeaderOperand { AddOperator HeaderOperand }
                 | "*" HeaderOperand { "*" HeaderOperand }
                 | "+%" HeaderOperand { "+%" HeaderOperand }
                 | "*%" HeaderOperand { "*%" HeaderOperand }
                 | "xor" HeaderOperand { "xor" HeaderOperand }
                 | SingleOperator HeaderOperand .

(* An operand in a header expression. *)
HeaderOperand = HeaderNotOperand | HeaderPlainOperand .

(* `not` and one primary, in a header expression. *)
HeaderNotOperand = "not" HeaderPrimary [ NullTest ] .

(* An operand with no `not`, in a header expression. *)
HeaderPlainOperand = HeaderPlainUnary [ NullTest ] .

(* An optional `-` in a header expression. *)
HeaderPlainUnary = [ "-" ] HeaderPrimary .

(* A primary in a header expression. *)
HeaderPrimary = HeaderAtom { Suffix } .

(* An atom in a header expression: no record literal. *)
HeaderAtom = QualifiedName [ Arguments ] | CommonAtom .

(* The atoms both kinds share: a literal, a parenthesized expression, and
   the anchors of an index (R99), positions of the built-in unit `index`
   (LN-1013). Checked: `last` stands only in an index or a view's start
   (L0826); `first` anywhere. *)
CommonAtom = Literal | "(" Expression ")" | "first" | "last" .

(* A literal. Checked: every number but `0` carries its name (R108,
   L0311), and a bit pattern other than 0 and 1 is a constant's value
   (L0851). *)
Literal = whole_number | decimal_number | float_number | bit_pattern | TextLiteral
        | "true" | "false" | "null" .

(* A text, perhaps written over several lines as adjacent literals, which
   are joined (R21, LN-343). Checked: one part per line (L0117). *)
TextLiteral = text_literal { text_literal } .

(* A call's arguments, perhaps none. *)
Arguments = "(" [ ArgumentList ] ")" .

(* Arguments separated by commas, with no trailing comma (LN-394).
   Checked: `f(a, b,)` is L0216. *)
ArgumentList = Expression { "," Expression } .

(* A record literal's fields, each with a comma (L0602). Checked: every
   field named exactly once (R87). *)
RecordBody = "{" { name ":=" Initializer "," } "}" .

(* An index, view, or named bracket, or `.` and a member. *)
Suffix = Bracket | "." Member .

(* A field, `.capacity()`, `.used()`, or a method: `x.f(args)` means
   `f(x, args)` (R85).
   After `.`, `first` and `last` are the collection methods `first()`
   and `last()` (R92). An array's reductions, `.sum()`, `.minimum()`,
   `.maximum()`, `.count_of(v)`, `.all_of(v)`, `.any_of(v)` (LN-592),
   and `.each(f, extra...)` (LN-599) are methods with reserved names, not
   keywords; `each` takes a function's name as its first argument.
   Checked: `.capacity()` and `.used()` take parentheses (R58, L0215),
   and the spellings before LN-006, `.length` and `.size()`, are L0240
   and L0241; `.used()` is of text or a collection (L0242);
   `.restarts()` belongs to a context (R77, L0202); a reduction
   reduces an array (L0925); `each` names a function of the program
   (L0926). *)
Member = ( name | "first" | "last" ) [ Arguments ] .

(* An index `[first + i]`, a view `[first + 6 .. first + 12]` (R84,
   LN-010), from its first position to its last, both included, or one
   named dimension of an array whose dimensions are named, one bracket
   for each dimension the index fixes or narrows, in any order,
   `[x: first + 3][y: first]` (R56, LN-1656, LN-2600): its position or
   range, its mapping to a parameter's name,
   `[x is row][y is column]` (LN-475), or its new name in a view that
   keeps it whole, `[row is x][col is y]` or `[row: first][col is y]`
   (LN-596). A dimension's name, and a mapping (whose `is` and name
   `NullTest` reads), are read as an expression (LN-392). Checked: an
   index or view start is anchored (R99, L0827, L0826); the dimension
   names are the array's, each once, and a dimension not named is
   whole (L0633-L0635, L0637); `all`, read here so its error can say
   so, is not written in an index, nor is `first .. last`: a whole
   dimension is left out (L0823); commas between named dimensions, the
   form before LN-1656, are L0221; a choice
   index is a choice value (R102); a mapping that turns the array (a
   transpose) stands only as a call's argument with every dimension
   mapped (L0639); a view's end is anchored too (L0827, L0826), and not
   before one before its start (L0232); `for` and a length, the form
   before LN-010, is L0231. *)
Bracket = "[" ( "all"
              | Expression [ ":" DimensionPart | ".." ViewEnd ] )
          "]" .

(* One named dimension's position or range. Checked: neither `all` nor
   `first .. last` is written, since a dimension not named is whole
   (L0823). *)
DimensionPart = "all" | Expression [ ".." ViewEnd ] .

(* A view's end: its last position, included, from an anchor (R99):
   `first + i + (n - 1)`, or `last` to the end. The compiler works out
   the length, `end - start + 1` (LN-010). *)
ViewEnd = Expression .
```

---

## 5. Recipes (`.recipe`), specs (`.liner`), and the bakery

```ebnf
(* A recipe declares types and units for its folder and those below
   (R48, R96). It holds no constants or code (L0801). *)
Recipe = { RecipeItem } .

(* One declaration in a recipe. *)
RecipeItem = RecordDeclaration | ChoiceDeclaration | OutcomeDeclaration
           | EncodingDeclaration | TextTypeDeclaration | UnitDeclaration
           | CommandDeclaration .

(* A record, `record wheel_state { ... }` (R79), one field per line. *)
RecordDeclaration = "record" name "{" { FieldDeclaration } "}" .

(* A field, its sizes, range, and delta. Checked: whole and fixed-point
   numbers declare a range (R22), and fixed-point ones a delta (L0303). *)
FieldDeclaration = name [ Sizes ] [ Range ] [ Delta ] ";" .

(* A choice (R80): members with no values, each with a comma (L0602),
   numbered in order. An `ordered` choice's members also compare by
   that order, with `<`, `<=`, `>`, `>=`, `minimum` and `maximum`
   (LN-300); any other choice refuses them (L0810). `ordered` before
   `record` is L0251. *)
ChoiceDeclaration = [ "ordered" ] "choice" name "{" { name "," } "}" .

(* An outcome (R38), one member per line. *)
OutcomeDeclaration = "outcome" name "{" { OutcomeMember } "}" .

(* A member with no payload, one, or several in parentheses:
   `DATA__READ_RESULT gives (data__byte[65_536], size__count_i range 1
   to 65_536),`. *)
OutcomeMember = name [ "gives" Payloads ] "," .

(* One payload, or several in parentheses. *)
Payloads = Payload | "(" Payload { "," Payload } ")" .

(* A payload: a name, its sizes, its range, and its delta. Checked: a
   collection's capacity is its one size, `ranges__ip_range_set[1_000]`
   (LN-1105); plain `text` is refused (L0829). *)
Payload = name [ Sizes ] [ Range ] [ Delta ] .

(* What a choice or a record is at one boundary (R80, R122, LN-301): the
   type first, then the boundary (K5), and one line each, every line
   ending with `,`. `encoding head_status exit_code {
   SUCCESS__HEAD_STATUS := 0, }` gives a choice's members their values;
   `encoding wheel_speed chassis_can { byte[8], ... }` is a record's bit
   layout (LN-207). The order before K5, `encoding exit_code of
   head_status`, is L0235. Numbers are literals: recipes have no
   constants. Checked: a choice's encoding lists every member once, each
   value in 0 to 255 for `exit_code`, and at any other boundary each code
   once, with `null` lines for codes that mean `null` (L0836); a raw code
   is written in binary or hex and an exit code in decimal (L0837,
   LN-985); a record's is checked by L0890 to L0893. *)
EncodingDeclaration = "encoding" name name "{" { EncodingLine } "}" .

(* One line of an encoding: a member's value, `PARK__GEAR_STATE :=
   0b00,` at a bit boundary or `SUCCESS__HEAD_STATUS := 0,` for
   `exit_code`; a code that means `null`, `null := 0b11,`, in a choice's
   encoding only (a number field has no `null` code, LN-647); a word about the whole
   frame, `byte[8],` or `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,`; a field's
   place, `speed__count_i := bits[first + 3 .. first + 14],`; or bits no field
   uses, `unused := bits[first + 15 .. last],` (LN-278). Checked: a
   record's encoding starts with its shape, byte order, and bit numbering
   (L0890); `is` for `:=` is L0836. *)
EncodingLine = ( name [ FrameSize | ":=" EncodedValue ]
               | "null" ":=" EncodedCode
               | "unused" ":=" BitPlace ) "," .

(* A frame of bytes: `byte[8]` (L0890). *)
FrameSize = "[" whole_number "]" .

(* A member's value, or a field's place with an optional signedness
   (`TWOS_COMPLEMENT__SIGNEDNESS`) and bias (`offset 1`, `offset -40`).
   Checked: the field's values fit its bits and every raw value decodes
   (L0892). *)
EncodedValue = EncodedCode | BitPlace [ name ] [ "offset" [ "-" ] whole_number ] .

(* A choice member's code: a raw code at a bit boundary is bits,
   `0b10` or `0x2`; an exit code is a status number, `2` (LN-985).
   Checked: which one the boundary takes (L0837). Positions, lengths,
   sizes, and offsets are always `whole_number`. *)
EncodedCode = bit_pattern | whole_number .

(* A run of the frame's bits: `bits[first + 3 .. first + 14]`,
   `bits[last]`, `bits[first + 15 .. last]`, from its first bit to its
   last, both included and from an anchor (R99), in the encoding's bit
   numbering. Checked: the word is `bits`; the run lies inside the frame,
   and no two lines share a bit, and every bit is a field's or reserved
   (L0891); `for`, the form before LN-010, is L0231. *)
BitPlace = name "[" BitPosition [ ".." BitPosition ] "]" .

(* One end of a run of bits: an anchor, and a number after `+` or `-`. *)
BitPosition = ( "first" | "last" ) [ ( "+" | "-" ) whole_number ] .

(* A named text type (R95): `type wire_name is text[2];`. Checked: the
   base is `text`. *)
TextTypeDeclaration = "type" name "is" name "[" Expression "]" ";" .

(* A unit (R96): `unit metres;`, a compound unit `unit
   metres_per_second is metres / seconds;`, a reading scale `unit
   celsius is reading of kelvin offset 27_315/100;` (R101), or a
   conversion `unit feet equals 381/1_250 * metres;` (R25, LN-390).
   Checked: a definition holds only units; a factor is an exact positive
   number and the units after `*` hold only units (L0711); `is point of`
   is L0850. `float 32` before the `;` makes the unit's floats binary32
   (LN-620): `unit volts float 32;`; the width is 32 or 64 (L0711), and
   binary64 if not written. The name before the width is `float`, a word
   only here, not a keyword. *)
UnitDeclaration = "unit" name [ UnitDefinition ] [ name whole_number ] ";" .

(* What a unit is defined as. *)
UnitDefinition = "is" ( "reading" "of" name [ "offset" Expression ] | Expression )
               | "equals" Factor "*" Expression .

(* A conversion's factor: an operand, or a fraction of two (`381/1_250`,
   `1_000`, `0.304_8`), so the `*` after it ends it and the units start:
   `unit feet equals 2 - metres;` is refused where `-` stands, never read
   as a factor `2 - metres` (LN-390). *)
Factor = Operand [ "/" Operand ] .

(* A command (LN-198, LN-240, design notes 13.10): the options and
   positional words a program takes, which its main procedure gets as one
   record, `command head_command { ... }`. Its words (`command`,
   `summary`, `option`, `short`, and the rest) are names, not keywords
   (LN-1860), read only here. Checked: L1240 to L1250, L1252 to L1256. *)
CommandDeclaration = name name "{" { CommandClause } "}" .

(* A clause of a command: `summary "...";`, a line of `--help`;
   `usage_status FAILED__HEAD_STATUS;`, the status of a usage error;
   `options before operands;` or `options none;`, where options are read
   (LN-2140); `notes { "..."; }`, free text after the options in
   `--help`; `unsupported { short "-z"; long "--zero-terminated"; }`, GNU's
   names not built yet (LN-2142); or a field, `option` or `positional`,
   its name, its range, and its clauses: `option lines__count_i range 0 ..
   9__count_i { short "-n"; }`. The checker tells a `notes` block's lines
   from an `unsupported` block's names. *)
CommandClause = name ( text_literal ";"
                     | name ( ";" | name ";" | [ Range ] "{" { FieldClause } "}" )
                     | "{" { text_literal ";" | name text_literal ";" } "}" ) .

(* A clause of a field: `short "-n";`, `long "--lines";`, `help "...";`,
   `placeholder "NUM";`, `invalid "...";`, `obsolete "-NUM";`, `missing
   "...";` (an option that must be given, LN-2144), `conflict "...";` (an
   outcome option given twice, LN-2146), `hidden;` (a positional
   left out of the usage line), its default, `default 10__count_i;`,
   `default BY_COUNT__HEADER_MODE;`, or `default "-";`, or its value when
   written bare, `bare 32__count_i;` (LN-2143); a word other options add
   to a list, `adds "x2" { short "-x"; }` (LN-2155); the member of
   another choice option it sets, `chooses BYTES__TAIL_UNIT;` (LN-2157);
   or a member of a
   choice option with its own names, `NEVER__HEADER_MODE { short "-q";
   long "--quiet"; }`, or the words the option's value names it by,
   `SI__SCALE { value "si"; }` (LN-2154). *)
FieldClause = name ( ";"
                   | text_literal ( ";" | "{" { name text_literal ";" } "}" )
                   | [ "-" ] whole_number ";"
                   | name ";"
                   | "{" { name text_literal ";" } "}" ) .

(* A package's spec (R43): its public constants, with their values, the
   signatures of its public functions and procedures, and the records,
   choices, outcomes, text types, and units they use, which importers
   list in their `use` lines (LN-664), with the encodings of the choices
   it declares, which come with the choice (LN-1161). Bodies go in the
   `.lane` file (L0848). Checked: the body matches each signature
   exactly (L0848); an importer lists every type or unit an imported
   item names, unless a recipe it reads declares it (L0849); a spec
   encodes only a choice it declares, and a choice declared in a spec is
   encoded nowhere else (L0280). *)
Spec = { ConstantDeclaration | Signature | SpecType } .

(* A type or unit a spec declares, written as in a recipe, or the
   encoding of a choice it declares. *)
SpecType = RecordDeclaration | ChoiceDeclaration | OutcomeDeclaration
         | TextTypeDeclaration | UnitDeclaration | EncodingDeclaration .

(* A signature ends with `;`, or with its last proof line's `;`. A body
   is L0848. *)
Signature = RoutineHeader ( ";" | RoutineProof { RoutineProof } ) .

(* The bakery, `lane.bakery` (R34, R48, LN-520): it marks a project's
   root folder and holds the project's settings, as blocks of `key:
   value` pairs. An empty bakery, or one of only comments, means every
   default. Checked: each kind and key is one the bakery defines, each
   written once, a misspelt one naming the nearest (L0883); each value
   suits its key (L0884). *)
Bakery = { BakeryBlock } .

(* A block: its kind (`project`, `dependency`, `format`, `target`,
   `program`, `limits`, `lints`, and for a program with tasks `task`,
   `interrupt`, `health`, `shared`, `channel`, and `device`, LN-501,
   LN-1300, LN-561, and its time table's `schedule` and `window`, LN-505),
   its name, and its pairs. Checked:
   `limits` and `lints` have no name and every other kind has one (L0883);
   one pair per line, and the closing `}` on its own line (L0603). A
   `task`, `interrupt`, `health`, `shared`, `channel`, `device`, `schedule`, or `window` block names the
   program with tasks it belongs to, `program: brake_unit,`, a `program`
   block with a `clock` (L0884), so a project may hold several (LN-1261);
   its name is used once in that program (L0883). *)
BakeryBlock = name [ BakeryName ] "{" { BakeryPair } "}" .

(* A block's name. A program's is its file's path from the project root,
   its parts joined by `::` with no space between the colons (LN-527):
   `program tools::compare_routes` is `tools/compare_routes.lane`, so a
   file holds one program (LN-665). Checked: only a program's name is a
   path (L0883). *)
BakeryName = BakeryWord { "::" BakeryWord } .

(* A part of a block's name: a name, or `true` or `false`, so that
   `true.lane` and `false.lane` can be programs, or, in a program's
   path, a folder or file named by digits alone, `2026` in
   `program 2026::day07` (LN-666), written as plain digits (`2_015` and
   `0x7DF` name no folder). Checked: not one of the bakery's scheduling
   words (L0883, LN-512). A shared value's, channel's or device's name
   is its connection's, as a step's parameter names it, ending in
   `_shared`, `_channel` or `_device` (L0884). *)
BakeryWord = name | "true" | "false" | whole_number .

(* One setting, with its comma, the last one too (L0602). *)
BakeryPair = BakeryKey ":" BakeryValue "," .

(* A key: a name, such as `main` (a program's main procedure, R45,
   K10), `main_<name>` and `test_<name>` (a program's other starts and
   its tests, each run with `--main <name>`, LN-1107; the name is a word
   with no unit, no other start's, L0884, and no other routine's,
   L0895), `clock` (a program with tasks' unit of time, LN-509), or
   `tests` (the program with tasks a test program drives, whose `main`
   is its scenario, LN-1265), the
   keyword `unit` (a format's unit), the keyword `on` (the channel
   that releases an event task), the keyword `to` (a link's reading
   end, LN-1360), or, in a chip's target file, the
   keyword `encoding` (a register's boundary, LN-560). A `format` block's keys are a closed
   set, each optional (design notes 13.2): `base`, `places`, `rounding`,
   `grouped`, `separator`, `width`, `align`, `sign`, `digits`, and
   `unit`. A time is a named whole number, `every: 10__milliseconds_i,`:
   `every`, `offset` (the keyword), `separation`, `deadline`, and `budget`
   (LN-1260, L0314). A `target`'s timing model (LN-1306) is
   `cycles_per__<unit>`, its core's cycles in one unit of time (a speed,
   not a time, so its key names the unit), `cost_<opcode>`, an IR
   opcode's cycles, any opcode `lane ir` names (L0883 for another), and
   `budget_<function>`, a function's time on that chip, a named number
   like any time (LN-1315; `lane timing` checks the name, L1437).
   A program's `target` names the target it runs on, and that target's
   `chip` the chip's target file; a `device` block's `register` names a
   register of it (LN-560, LN-561). *)
BakeryKey = name | "unit" | "on" | "offset" | "encoding" | "to" .

(* A value: text, a whole number, a bit pattern, a flag, or a name; a
   program's path where a value names a program (`program: ecus::brake,`,
   LN-1261), or a program's connection (a link's end, `from:
   ecus::brake::demand__percent_i_shared,`, LN-1360). A time, and a starting value other than 0, is a named whole
   number (`10__milliseconds_i`, LN-1144). A bit pattern is an address
   or a reset value in a chip's target file (`address: 0x4000_0000,`,
   LN-560); the bakery's own keys take none (L0884). Nothing is
   computed: no expressions and no constants, so the bakery can't become
   a build script (R34). *)
BakeryValue = text_literal | whole_number | bit_pattern | "true" | "false"
            | name { "::" name } .
```

A complete bakery, every kind once (the design notes, 13.2, give each
key's meaning and default):

```
// lane.bakery: the root of flight_log.

project flight_log {
    version: "1.4.0",
    lane: "0.0.1",
}

dependency geodesy {
    version: "2.1.0",
    sha256: "5c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e48",
    url: "file:../geodesy",
}

format money {
    base: 10,
    places: 2,
    grouped: true,
}

target server {
    system: "linux-x86-64",
    memory__mebibytes: 1_024,
}

target ecu {
    cycles_per__microseconds: 168,
    cost_div: 40,
}

program tools::compare_routes {
    main: compare_routes__compare_status,
}

limits {
    nesting: 64,
    dimensions: 3,
}

lints {
    cyclomatic: 10,
}

program brake_unit {
    clock: release_microseconds,
    target: brake_ecu,
}

target brake_ecu {
    chip: "chips/demo_mcu.target",
}

device control__timer1_control_device {
    program: brake_unit,
    register: timer1_control,
}

shared pedal__pedal_reading_shared {
    program: brake_unit,
    initial: PEDAL_UNKNOWN__PEDAL_READING,
}

channel faults__fault_event_channel {
    program: brake_unit,
    capacity: 8,
}

task brake_control {
    program: brake_unit,
    step: controlled__brake_state,
    initial: BRAKE_START__BRAKE_STATE,
    every: 5__milliseconds_i,
    offset: 1__milliseconds_i,
    deadline: 5__milliseconds_i,
    budget: 400__microseconds_i,
}

task fault_logger {
    program: brake_unit,
    step: logged__fault_log,
    initial: EMPTY__FAULT_LOG,
    on: faults__fault_event_channel,
    separation: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 100__microseconds_i,
}

interrupt wheel_edge {
    program: brake_unit,
    step: counted__count_i,
    initial: 0,
    vector: exti3,
    separation: 200__microseconds_i,
    deadline: 200__microseconds_i,
    budget: 2__microseconds_i,
}

health monitor {
    program: brake_unit,
    step: handled__health_log,
    initial: HEALTHY__HEALTH_LOG,
    capacity: 4,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 20__microseconds_i,
}

program brake_unit_test {
    tests: brake_unit,
    main: braked,
}
```

The bakery has its own grammar because no Lane production fits it: a
record literal's `field := value,` would invite expressions and read as
assignment. It shares Lane's lexer, so comments, names, numbers, and text
literals are Lane's. Cargo and Alire use TOML and npm JSON, each a second
language beside the code; Zig's `build.zig.zon` is a subset of Zig read by
Zig's own parser; Go's `go.mod` has a tiny grammar of its own. Lane takes
Zig's one lexer and Go's small grammar.

A chip's target file (LN-560), which `lane import svd` writes, is a
`Bakery` too, with its own kinds: `chip`, `region`, `peripheral`, and
`register` (design notes 11.3).

---

## 6. LL(1): conflicts and left-factorings

The test computes FIRST and FOLLOW sets over the syntax above (sections
4 and 5), with each `[ ]`, `{ }`, and inner `( | )` turned into a helper
production, and checks that every choice can be made from one token.
The grammar is LL(1): there are no conflicts.

### 6.1 Conflicts

None. The four the grammar had (on `-` in `Expression`, `(` in `Atom`
and `Member`, and a second `text_literal` in `TextLiteral`) all came
from a conversion written as two expressions side by side, `unit feet
equals 381/1_250 metres;`, where every token that can start an
expression could also follow one, so `unit feet equals 2 - metres;`
read `2 - metres` as the factor. A conversion is now written `unit feet
equals 381/1_250 * metres;` (LN-390): the factor is an operand or a
fraction of two (`Factor`), and the `*` after it starts the units. Ada
and Pascal write each conversion as a function; F# writes it as a
constant with units (`let feetPerMetre = 3.28084<ft/m>`), one
expression; Lane keeps one expression, with the `*` a product of a
number and units has everywhere else.

### 6.2 Left-factorings

These forms needed two tokens of lookahead as first written (or still do
in the recursive-descent parser). The grammar is written so one token
decides, without changing the language:

- **Named dimensions (LN-392).** `[x: 3]` and `[i]` both start `[ name`.
  `Sizes` and `Bracket` read the first item as an expression and then
  look for `:`, or for `as` after the word `same` (LN-058); the checker
  requires a plain word before `:` (L0634).
  Each dimension has its own bracket (LN-1656), so every bracket is
  read this way; a mapping or new name, `[y is col]`, is the expression
  itself (LN-596). `ParameterShape` needs no factoring: `]` or a name
  follows `[`.
- **Keyed list items (LN-393).** `{ NORTH__HEADING := EAST__HEADING, }`
  and `{ a__count_i, }` both start `{ name`. `ListBody` reads the first
  item as an expression and then sees `:=` or `,`; after that the list
  is keyed or plain, so later items need one token. This also makes "all
  keyed or none" (L0828) part of the grammar.
- **Record literals in start lines and ranges (LN-391).** `if a {` must
  open the block, so the header productions (`HeaderExpression` to
  `HeaderAtom`) repeat the expression productions without a record
  literal at the top level. The recursive-descent parser keeps a flag
  for this; a table-driven parser needs only the separate productions.
- **`null :=` (LN-395).** Not a conflict: no other statement starts with
  `null`, so `Discard` is chosen on `null` alone. The recursive-descent
  parser still peeks two tokens here, and for `is reading` and `[all]`,
  which the grammar also decides on one token (`reading` and `all` can't
  start an expression); it only changes which error a mistake gets. (No
  Advent of Code or coreutils file writes `null :=`.)
- **Assignments and calls.** Both start with a name; `CallOrAssignment`
  decides on the next token: `(` is a call, anything else a place.
- **`else if`.** `IfArms` and `ElseIfArms` decide after `else` on `if`
  or `{`.

---

## 7. Outside the grammar: layout, and what the parser reads only to explain

**Layout.** Newlines are insignificant to the grammar (R40). These rules
are checked on the token positions, after or beside parsing:

- one statement or declaration per line (R13, L0904);
- one member, field, or encoded value per line, and the closing `}` of a
  record, choice, outcome, or encoding on its own line (L0603);
- one text literal part per line (L0117);
- a proof line starts with `-- ` first on its line, and each line it
  goes on to starts with `-- ` too (LN-206, L0112);
- a missing `;` at the end of a line is reported there (L0213);
- the canonical form, K&R braces, 4 spaces, at most 90 characters per
  line, is the formatter's (R11, R117);
- the parser stops at 256 levels of nesting (R5, L0120), where a chain of
  one operator, `a + b + c`, is one level however long (LN-474), and at
  10,000 operators deep counting each operator of a chain (L0121); a
  project's bakery may change both in its `limits` block (`nesting`,
  `operators`, LN-525, LN-582);
- in the bakery, one `key: value` pair per line, and a block's closing
  `}` on its own line (L0603).

**Read only to explain.** The parser also reads some forms outside the
grammar so that the error can say what to write instead; each is an
error, so it changes nothing the compiler accepts: `x++`, `++x`, `x += 1`
(L0111, L0110); words from other languages such as `while`, `elif`, or
`var` (L0212); `if`, `else`, and `for` as statements (L0209, L0207,
L0212); recipe declarations in a `.lane` file (L0802); `use` after the
first declaration (L0840); `function void` (L0208); `in` and `out`
before a parameter (L0624); a size in a parameter's bracket (L0413);
several positional brackets on a declaration (L0633); `otherwise`
(L0825); `is point of` (L0850); `on ... { else }` (L0811); a lone
`:` for `:=` (L0109); a trailing comma before the `)` of parameters
or arguments (L0216); a contract written without `-- ` (L0217); and a
proof line where none belongs (L0218).
