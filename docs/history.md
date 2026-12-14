# History

Why ZapNG is as it is, where the reason cannot be seen in the program.

## Smaller cells were not taken up (2026-12)

A cell of the screen takes 24 bytes: its character, two colours, flags and a pointer to what is rare, such as a hyperlink. Ghostty's takes 8, with colours and flags in a table of styles that the cell holds a number into.

The same here would cut the memory of the screen's cells to a third, and make clearing, copying and comparing cells cheaper. The scrollback would gain nothing, as it is stored without cells already.

It is left undone because:

- It changes the type that the parser, resizing, selections, search, links, images, the scrollback and the renderer all read, at a high risk of subtle errors.
- The table of styles has to be kept: styles counted, freed and, when it is full, given new numbers.
- What it would gain has not been measured.

It is worth taking up when a profile shows the parser's thread spending much of its time writing, clearing or copying cells.
