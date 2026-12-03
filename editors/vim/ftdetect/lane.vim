" Treat *.lane files as Lane source, and a project's *.recipe and *.liner
" files too: one grammar serves all three. Vim's own detection calls a
" *.recipe file a Conary recipe, so `set` (not `setfiletype`) overrides it.
autocmd BufRead,BufNewFile *.lane setfiletype lane
autocmd BufRead,BufNewFile *.recipe,*.liner set filetype=lane
