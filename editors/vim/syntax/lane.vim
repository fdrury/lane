" Vim syntax file
" Language:    Lane
" Filenames:   *.lane
" Maintainers: the Lane project (editors/README.md)
"
" The keyword lines below are checked against `lane keywords` by
" language/stage0/tests/editor_grammars.rs: the group for each kind is
" lane<Kind> (laneDeclaration, laneControl, ...).

if exists("b:current_syntax")
  finish
endif

let s:cpo_save = &cpo
set cpo&vim

" Keywords are lowercase (R93), so matching is case-sensitive.
syn case match

" --- Keywords --------------------------------------------------------------
syn keyword laneDeclaration constant variable function procedure void record choice type unit equals
" Imports (R26) and outcomes (R38).
syn keyword laneDeclaration use local lib as outcome gives
syn keyword laneDeclaration range to delta wrapping denominator
syn keyword laneDeclaration order ascending descending encoding unused ordered
" A reading scale (R101): `unit celsius is reading of kelvin offset 27_315/100;`.
syn keyword laneDeclaration reading of offset
syn keyword laneControl     in return start end leave restart if else for compare on narrow
syn keyword laneOperator    and or not xor rem mod is
" Proof lines (LN-206): `-- requires ...;` and the rest. These words are
" keywords only inside a proof line (K11), so they are contained in it.
syn keyword laneContract    requires ensures decreases invariant recursion derives from contained
syn keyword laneLiteral     true false null
syn keyword laneOther       all first last
syn keyword laneCollection  queue set map
" Planned (LN-512): the last word of a connection's name.
syn keyword laneCollection  channel shared

" --- Names -----------------------------------------------------------------
" A name is description__unit_rep_n: description words, the `__` separator,
" the unit or type, then `_` + a representation letter (i, q, r, f) for a
" number, then `_n`, always last, if it is nullable (LN-005). One scheme for
" every form (LN-1518): the description takes the colour of what the name is,
" its underscores too, and the unit part, from `__` to the end, takes the
" unit's colour (each piece has its own group, all linked to laneUnit), from
" the moment the `__` is typed (LN-1666). When
" several items start at the same place, the one defined last wins, so the
" general items come first.
syn match laneConstant "\<\u[A-Z0-9_]*\>"
" A type's name where it is declared: type names are lower case like
" units (LN-1317), so nothing else tells one from a variable.
syn match laneType     "\%(\<\%(record\|choice\|outcome\|type\|encoding\)\s\+\)\@<=\a\w*"
" A unit's name where it is declared, in the unit part's colour.
syn match laneUnitDeclared "\%(\<unit\s\+\)\@<=\a\w*"
syn match laneFunction "\<\a\w*\ze\s*("

syn match laneDescription         "\<\a\w\{-}\ze__\%(\a\|\W\|$\)" nextgroup=laneUnitSep
syn match laneFunctionDescription "\<\a\w\{-}\ze__\%(\a\w*\)\=\s*(" nextgroup=laneUnitSep
syn match laneConstantDescription "\<\u[A-Z0-9_]\{-}\ze__\%(\u\|\W\|$\)" nextgroup=laneUnitSep
" The name after a function's or procedure's `end` (LN-1653), in a
" routine's colour, as after `function`: `} end solve;`, `} end
" twice__count_i;`. A context's end name is the context's colour.
syn match laneFunction "\%(\<end\s\+\)\@<=\%(\%(context\|loop\)_\)\@!\a\w*\ze\s*;"
syn match laneFunctionDescription "\%(\<end\s\+\)\@<=\%(\%(context\|loop\)_\)\@!\a\w\{-}\ze__\%(\a\w*\)\=\s*;" nextgroup=laneUnitSep

syn match laneUnitSep  "__" contained nextgroup=laneUnit
syn match laneUnit     "\a\w\{-}\ze\%(_[iqrfIQRF]\)\=\%(_[nN]\)\=\>" contained nextgroup=laneRepSep,laneNullSep
syn match laneRepSep   "_\ze[iqrfIQRF]\%(_[nN]\)\=\>" contained nextgroup=laneRep
syn match laneRep      "[iqrfIQRF]\ze\%(_[nN]\)\=\>" contained nextgroup=laneNullSep
syn match laneNullSep  "_\ze[nN]\>" contained nextgroup=laneNullable
syn match laneNullable "[nN]\>" contained

" Context names: start context_walk ... end context_walk, and a loop's,
" start loop_walk ... end loop_walk (LN-1012). One name, one colour: the
" prefix is linked to the name's group. No `__` follows the prefix, so
" `loop__count_i` is a value's name.
syn match laneContextPrefix "\<\%(context\|loop\)_\ze\%([A-Za-z0-9]\+_\)*[A-Za-z0-9]\+\>" nextgroup=laneContextName
syn match laneContextName   "[A-Za-z0-9_]\+" contained

" --- Literals --------------------------------------------------------------
" Digits may be grouped with `_` between them (R105): 4_294_967_295.
syn match laneNumberError "\<\d[0-9._]*\([A-Za-z]\w*\|_\)\>"
syn match laneNumber      "\<\d\+\(_\d\+\)*\>"
syn match laneNumber      "\<\d\+\(_\d\+\)*\.\d\+\(_\d\+\)*\>"
syn match laneNumber      "\<0x[0-9A-Fa-f]\+\(_[0-9A-Fa-f]\+\)*\>"
syn match laneNumber      "\<0b[01]\+\(_[01]\+\)*\>"
" A named number (LN-1144): the number, then its unit part (`__`, unit,
" `_`, letter), coloured as a name's unit part is, from the moment its `__`
" is typed (LN-1666: `5__`, `5__count`; what is missing is left to `lane
" check`); a bare float is zero, 0.0f.
syn match laneNumber      "\<\(0[xb][0-9A-Fa-f_]\+\|\d\+\(_\d\+\)*\(\.\d\+\(_\d\+\)*\)\=\(e[+-]\d\+\)\=\)\ze__\%(\a\w*\)\=\>" nextgroup=laneUnitSep
syn match laneNumber      "\<\d\+\(_\d\+\)*\.\d\+\(_\d\+\)*\(e[+-]\d\+\)\=f\>"

syn match  laneEscapeError +\\.+ contained
syn match  laneEscape      +\\[\\"ntrabefv]+ contained
" A hole is code (LN-253, LN-1240): `{name}`, `{record.field}`,
" `{grid__character[first + k__count_i]}`, `{total__count_i(xs__count_i)}`,
" and a bakery format after a colon (LN-484), `{x__metres_f:column}`. Its
" names split as names do. It holds no brace and no quote, so a `{` opens
" one only if a `}` comes before either; `{{` and `}}` write a brace.
syn match  laneHoleError   +[{}]+ contained
syn match  laneEscape      +{{\|}}+ contained
syn match  laneHoleFormat  +:\a\w*\ze\s*}+ contained
syn cluster laneHoleItems contains=laneHoleFormat,laneConstant,laneFunction,laneDescription,laneFunctionDescription,laneConstantDescription,laneContextPrefix,laneNumber,laneNumberError,laneOther,laneOperatorSymbol
syn region laneHole matchgroup=laneHoleBrace start=+{\%([^{}"]*}\)\@=+ end=+}+ contained oneline contains=@laneHoleItems
syn region laneString start=+"+ skip=+\\\\\|\\"+ end=+"+ end=+$+ contains=laneEscape,laneEscapeError,laneHole,laneHoleError oneline

" --- Operators -------------------------------------------------------------
" A lone `%`, `=` or `!` is an error; the valid operators are defined after
" it so they win where both match (`==`, `!=`).
syn match laneOperatorError  "%\|=\|!"
syn match laneOperatorSymbol ":=\|==\|!=\|<=\|>=\|<<%\=\|>>%\=\|[-+*]%\|[-+*/<>]"
" There is no `++`, `--`, `+=` or `-=` (LN-316): defined last, they win.
syn match laneOperatorError  "++\|--\|+=\|-="
" A `:` separates a dimension's name from its size or position (R56).
syn match laneDimension      ":\(=\)\@!"

" --- Proof lines (LN-206) ---------------------------------------------------
" A proof line starts with `-- ` first on a line and ends at its `;`; each
" line it goes on to starts with `-- ` too. It is code, not a comment: its
" words keep their colours, and the rest of the line takes laneProofLine's.
" Defined after the `--` error so the mark wins there.
syn region laneProofLine matchgroup=laneProofMark start="^\s*\zs--\ze " end=";" contains=TOP,laneContract,laneProofLine keepend
syn match  laneProofMark "^\s*\zs--\ze " contained containedin=laneProofLine

" --- Comments (last, so `//` wins over the `/` operator) ------------------
syn keyword laneTodo contained TODO FIXME XXX
syn match laneComment    "//.*$" contains=laneTodo
syn match laneDocComment "///.*$" contains=laneTodo

" --- Colours ---------------------------------------------------------------
hi def link laneDeclaration         StorageClass
hi def link laneControl             Statement
hi def link laneOperator            Operator
hi def link laneContract            PreProc
hi def link laneProofMark           PreProc
hi def link laneProofLine           Special
hi def link laneLiteral             Boolean
hi def link laneOther               Keyword
hi def link laneCollection          Type

hi def link laneConstant            Constant
hi def link laneConstantDescription Constant
hi def link laneType                Type
hi def link laneFunction            Function
hi def link laneFunctionDescription Function
" laneDescription keeps the normal text colour. A name's unit part, from
" `__` to the end, is one colour (LN-1518); link a piece elsewhere to tell
" it apart, for example `hi link laneNullable Special` in your vimrc.
hi def link laneUnit                Type
hi def link laneUnitSep             laneUnit
hi def link laneRepSep              laneUnit
hi def link laneRep                 laneUnit
hi def link laneNullSep             laneUnit
hi def link laneNullable            StorageClass
hi def link laneUnitDeclared        laneUnit
hi def link laneContextPrefix       laneContextName
hi def link laneContextName         Label

hi def link laneNumber              Number
hi def link laneNumberError         Error
hi def link laneString              String
hi def link laneEscape              SpecialChar
hi def link laneEscapeError         Error
hi def link laneHoleBrace           SpecialChar
hi def link laneHoleFormat          Type
hi def link laneHoleError           Error
hi def link laneOperatorSymbol      Operator
hi def link laneOperatorError       Error
hi def link laneDimension           Delimiter
hi def link laneTodo                Todo
hi def link laneComment             Comment
hi def link laneDocComment          SpecialComment

let b:current_syntax = "lane"

let &cpo = s:cpo_save
unlet s:cpo_save
