# Escape sequences

Escape sequence is a group (sequence) of characters that have a special meaning, usually different than the literal meaning of the characters used. 
ZapNG operates on ANSI escape codes, so they always have the form:
`<ESC> <separating char> <some combination>`

The `<ESC>` is decimal 27 (0x1b) character. 
`<separating char>` is usually `[`, but can be something else too. The combination `<ESC><separating char>` is referred to as `C1 (8-Bit) Control Characters`.
The rest depends on the actual operation performed. May contain other characters and separators, and is defined on case-by-case basis. Some example operations include mouse tracking, moving the cursor in the apps or handling the special key combinations.

This page covers only the sequences **ZapNG writes to the pty on the user's behalf**, not those that applications write or that are read from the shell. They are built in `escape_sequences.rs` beside this file.


### Helpful reading
1. https://vt100.net/docs/vt100-ug/chapter3.html
2. https://www.xfree86.org/current/ctlseqs.html#PC-Style%20Function%20Keys
3. https://en.wikipedia.org/wiki/ANSI_escape_code


## C1 sequences
List of all the C1 control characters [source](https://www.xfree86.org/current/ctlseqs.html#C1%20(8-Bit)%20Control%20Characters):

C1 sequence | Description
----------- | -----------
ESC D       | Index ( IND is 0x84)
ESC E       | Next Line ( NEL is 0x85)
ESC H       | Tab Set ( HTS is 0x88)
ESC M       | Reverse Index ( RI is 0x8d)
ESC N       | Single Shift Select of G2 Character Set ( SS2 is 0x8e): affects next character only
ESC O       | Single Shift Select of G3 Character Set ( SS3 is 0x8f): affects next character only
ESC P       | Device Control String ( DCS is 0x90)
ESC V       | Start of Guarded Area ( SPA is 0x96)
ESC W       | End of Guarded Area ( EPA is 0x97)
ESC X       | Start of String ( SOS is 0x98)
ESC Z       | Return Terminal ID (DECID is 0x9a). Obsolete form of CSI c (DA).
ESC [       | Control Sequence Introducer ( CSI is 0x9b)
ESC \       | String Terminator ( ST is 0x9c)
ESC ]       | Operating System Command ( OSC is 0x9d)
ESC ^       | Privacy Message ( PM is 0x9e)
ESC _       | Application Program Command ( APC is 0x9f)


ZapNG writes two of them: CSI (ESC [) and SS3 (ESC O). SS3 is written in three cases, CSI in every other:

| Keys                                     	| Condition                                             	|
|------------------------------------------	|-------------------------------------------------------	|
| Arrow keys (up, down, right, left), Home, End 	| `TermMode::APP_CURSOR` is set and no modifier is held 	|
| F1 to F4                                 	| No modifier is held                                   	|
| Mouse wheel in the alternate screen      	| No mouse report is written: one arrow up or down per line 	|


## Sequences ZapNG writes

### Mouse tracking
Programs such as `vim` or `tmux` let users use the mouse within the app. Of xterm's mouse tracking modes (more [here](https://www.xfree86.org/current/ctlseqs.html#Mouse%20Tracking)), ZapNG reports only in `SGR`, which has no limit of 223 columns.

A report is written when the program has set `TermMode::SGR_MOUSE`, a tracking mode is set or the alternate screen is active, and the setting `terminal.mouse_reporting_enabled` is on.

`CSI < <button> ; <column> ; <row> <action>`

- `<button>` is one of the codes below.
- `<column>` and `<row>` are the pointer's cell, counted from 1.
- `<action>` is `M` for pressing, dragging, moving and scrolling, and `m` for releasing the button.

| Code 	| Button                      	|
|------	|-----------------------------	|
| 0    	| Left                        	|
| 2    	| Right                       	|
| 32   	| Dragging with the left button 	|
| 35   	| Moving with no button       	|
| 64   	| Wheel up                    	|
| 65   	| Wheel down                  	|

A wheel report is written once for each line scrolled.

### Cursor movement (with keyboard)
**Unmodified** arrows, Home and End depend on the terminal mode. A program such as `vim` or `emacs` sets `APP_CURSOR` with CSI ? 1h and unsets it with CSI ? 1l; `TerminalModel::is_term_mode_set` reads it.

|                            	| Normal mode 	| APP_CURSOR mode 	|
|----------------------------	|-------------	|-----------------	|
| Previous line (arrow up)   	| CSI A       	| SS3 A           	|
| Next line (arrow down)     	| CSI B       	| SS3 B           	|
| Next char (arrow right)    	| CSI C       	| SS3 C           	|
| Previous char (arrow left) 	| CSI D       	| SS3 D           	|
| First line (home)          	| CSI H       	| SS3 H           	|
| Last line (end)            	| CSI F       	| SS3 F           	|


### Modifiers
A key held with modifiers carries the modifier code 1 + Shift (1) + Alt or Meta (2) + Ctrl (4) + Cmd (8):

| Code 	| Modifier           	|
|------	|--------------------	|
| 2    	| Shift              	|
| 3    	| Alt                	|
| 4    	| Shift + Alt        	|
| 5    	| Ctrl               	|
| 6    	| Ctrl + Shift       	|
| 7    	| Ctrl + Alt         	|
| 8    	| Ctrl + Shift + Alt 	|
| 9    	| Cmd                	|
| 10 to 16 	| Cmd with the modifiers of codes 2 to 8 	|

Arrows, Home and End with modifiers are written as CSI in both modes, with the letter of the table above:
`CSI 1 ; <modifier> <letter>`

### Function keys

| Key        	| Unmodified                  	| With modifiers             	|
|------------	|-----------------------------	|----------------------------	|
| F1 to F4   	| SS3 P, SS3 Q, SS3 R, SS3 S  	| `CSI 1 ; <modifier> P` (Q, R, S) 	|
| F5 to F20  	| `CSI <number> ~`            	| `CSI <number> ; <modifier> ~` 	|

`<number>` for F5 to F20 is 15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33 and 34.

### Other keys

| Key                                   	| Sequence                                              	|
|---------------------------------------	|-------------------------------------------------------	|
| Ctrl alone with Space or 2            	| NUL (0x00)                                            	|
| Ctrl alone with 3, 4, 5, 6            	| ESC (0x1b), FS (0x1c), GS (0x1d), RS (0x1e)           	|
| Ctrl alone with 7 or /                	| US (0x1f)                                             	|
| Ctrl alone with 8                     	| DEL (0x7f)                                            	|
| Delete with modifiers                 	| `CSI 3 ; <modifier> ~`                                	|
| Meta (Option as Meta on macOS, Alt on Linux) with a key 	| ESC, then the key or its sequence below  	|
| Backspace, alone or with Shift        	| DEL (0x7f)                                            	|

After the ESC of Meta, Enter is CR (0x0d), Tab HT (0x09), Escape ESC, Backspace DEL, Insert `CSI 2 ~`, Page Up `CSI 5 ~` and Page Down `CSI 6 ~`. Function keys, arrows, Home, End and Delete with Meta take the modifier forms above instead.

### Kitty keyboard protocol
When a program has turned the Kitty keyboard protocol on, a key is first tried as `CSI <key code> ; <modifier> u` (`escape_sequences/kitty_keyboard_protocol.rs`). The sequences above are written only for keys the protocol leaves in their legacy form.

### Focus and paste

| Event                              	| Sequence                       	|
|------------------------------------	|--------------------------------	|
| The terminal gains or loses focus, with `TermMode::FOCUS_IN_OUT` set and `terminal.focus_reporting_enabled` on 	| `CSI I`, `CSI O` 	|
| Start and end of a bracketed paste 	| `CSI 200 ~`, `CSI 201 ~`       	|
