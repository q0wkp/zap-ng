# Terminal performance

<p align="right">
    <strong>English</strong> | <a href="./performance.zh-CN.md">中文</a>
</p>

How ZapNG takes in a program's output quickly while keeping it in blocks, how that compares with Ghostty and Alacritty, how to measure it, and what could still be done.

## From a program to the screen

| Step | Thread |
|------|--------|
| Gather the program's output from its pseudoterminal (PTY) | `PTY reader` |
| Parse it, write it into the screen's cells, move old lines into the scrollback | `PTY parser` |
| Draw | Main thread, on the GPU |

The terminal model is shared by the parser and the main thread, behind one lock. Most of what follows serves one of two ends: that no step waits for another, and that ordinary output takes a short way while everything unusual still takes the complete one.

### Reading

- **Reading and parsing at the same time.** The kernel hands out only about 1 KiB of output at a time on macOS and 4 KiB on Linux, and the program stands still until that is read. One thread gathers the output into batches of up to 64 KiB while another parses the batches before.
- **No sleep between two pieces of a long output.** After 1 KiB or more, the reader tries again up to 16 times at once, as the program usually writes on within microseconds. After that it holds the batch back only while the parser is busy anyway, for at most 3 ms.
- **No wait for short output.** Less than 1 KiB, such as the echo of a key, goes to the parser at once.
- **A program cannot run ahead.** With four batches waiting, reading stops until the parser is done with one.

### Parsing

- **Runs instead of bytes.** Printable ASCII, text in other scripts and complete control sequences are taken whole. Only what is unusual or cut off goes through the state machine that takes one byte at a time, and gives the same result.
- **Colours and cursor movements** are applied as their sequence is read, without allocating memory.
- **UTF-8 is checked with SIMD instructions**, many bytes at a time, and once a run.
- **Synchronized updates**, which programs such as Neovim and tmux use to avoid flicker, are collected in one buffer that is used again and again.

### Writing to the screen

- **A run of characters is written in one pass**: the style is looked up once, and the cursor moves once. Lines with images, insert mode and halves of wide characters take the way of one character at a time.
- **Scrolling moves no rows.** The rows of the screen form a ring, and scrolling moves its start. In full-screen programs, a part of the screen that scrolls by itself, as in a split editor, forms a ring of its own inside of it.

### Blocks and the scrollback

- **A plain line goes into the scrollback in one copy**, when it is ASCII text in the style of the line before.
- **The list of block heights changes only when a block's height does**, not for every piece of output.
- **The blocks stay as they are while a full-screen program runs.** They are hidden then, and take on a new window size once the program ends.

### Drawing

- **Full-screen programs are drawn from a copy of the screen**, so that the parser can go on meanwhile.
- **Steady output is drawn at most 60 times a second**, but up to three frames in a row are drawn at once after a pause, so that the echo of a key shows without waiting, also when a program sends it in pieces.
- **No wait for the display on macOS.** A finished frame goes to the system at once instead of queuing for the display's next refresh.
- **One request to draw at a time.** While one waits, no other is sent.
- **Password prompts are looked for when drawing**, not in every piece of output.

## Where it is in the code

| Part | Files |
|------|-------|
| Reading and parsing on two threads | `crates/warp_terminal/src/local_tty/output_pipeline.rs`, `event_loop.rs` beside it |
| Parsing runs, control sequences, synchronized updates | `crates/warp_terminal/src/model/ansi/mod.rs`, `csi_sequence.rs` beside it |
| Writing to the cells | `crates/warp_terminal/src/model/grid/ansi_handler.rs` |
| The ring of rows | `crates/warp_terminal/src/model/grid/storage.rs`, `grid_storage.rs` beside it |
| The scrollback | `crates/warp_terminal/src/model/grid/flat_storage/` |
| Block heights, and blocks behind full-screen programs | `app/src/terminal/model/blocks.rs`, `terminal_model.rs` beside it |
| Drawing full-screen programs | `app/src/terminal/alt_screen/alt_screen_element.rs` |
| Frames shown without waiting, on macOS | `makeBackingLayer` in `crates/warpui/src/platform/mac/objc/host_view.m` |
| The limit on redraws | `app/src/throttle.rs`, `WAKEUP_BURST` and `MAX_WAKEUPS_PER_SECOND` in `app/src/terminal/view.rs` |

## Compared with Ghostty and Alacritty

### Reading output

[vtebench](https://github.com/alacritty/vtebench) measures how long a terminal takes to read a given output, at least 1 MiB of it. Median times in milliseconds, less is better:

| Benchmark | Output | ZapNG | Ghostty 1.4.0 | Alacritty 0.17.0 |
|-----------|--------|------:|------:|------:|
| `dense_cells` | Every cell in a colour of its own | 4 | 7 | 5 |
| `medium_cells` | A recorded Vim session | 4 | 8 | 6 |
| `sync_medium_cells` | The same in synchronized updates | 5 | 4 | 9 |
| `unicode` | Symbols of many scripts | 2 | 2 | 6 |
| `scrolling` | Short lines, into the scrollback | 14 | 19 | 19 |
| `scrolling_fullscreen` | Full lines | 12 | 17 | 35 |
| `scrolling_top_region` | Short lines, a part of the screen scrolls | 10 | 13 | 30 |
| `scrolling_bottom_region` | The same with another part | 9 | 14 | 10 |
| `scrolling_top_small_region` | The same with another part | 9 | 14 | 10 |
| `scrolling_bottom_small_region` | The same with another part | 9 | 14 | 10 |

Measured on a Mac Studio (M5 Max, macOS 27.2.1) in windows of 155 by 47 cells at 13 pt, with vtebench's default settings: ZapNG at commit `db7065ed8e` on 2026-12-13, the other two on 2026-12-11. vtebench reports whole milliseconds, so a difference of 1 ms may be less than that. It says nothing about frame rate or typing latency.

### Typing

From a key press to the changed pixel on the screen, in milliseconds. The first number is the median, the second is what 95% of the keys stay within:

| Typed into | ZapNG | Ghostty 1.4.0 | Alacritty 0.17.0 |
|------------|------:|------:|------:|
| The command line (in ZapNG, its input editor) | 17.7 / 21.7 | 19.0 / 21.6 | 18.1 / 20.9 |
| A running `cat` | 17.8 / 21.0 | 18.8 / 22.8 | 18.2 / 21.5 |
| A program that answers each key in two pieces, 3 ms apart | 18.8 / 23.0 | 19.4 / 36.5 | 18.8 / 21.8 |

Measured on the same Mac with its display at 160 Hz, on 2026-12-13, with the method of [Typometer](https://github.com/pavelfatin/typometer): 400 keys each for the first two rows, 200 for the third, 150 ms apart. Reading the screen takes 7 ms a time, so the three are equal within what this can tell, except for Ghostty's slower keys in the third row.

## Measuring

Build vtebench, then run it inside the terminal to measure, with the window at the same size and font size for each and nothing else running:

```sh
git clone https://github.com/alacritty/vtebench
cd vtebench
cargo build --release
./target/release/vtebench --dat <RESULT_FILE>
```

Measure a release build: a debug build is many times slower. Compare two builds by turns, several times each.

For the parser and the grid alone, without a PTY or a window, the repository has a test that prints MiB/s:

```sh
cargo test --release -p zap_ng_terminal --lib -- --ignored --nocapture terminal_throughput
```

With `THROUGHPUT_DIR=<DIRECTORY>` it takes the files of a directory as the output, with `THROUGHPUT_CASE=<NAME>` it runs one case once, for a profiler.

## Not done: smaller cells

A cell of the screen takes 24 bytes: its character, its two colours, its flags and a pointer to what is rare, such as a hyperlink. Ghostty's takes 8, with the colours and flags in a table of styles that the cell only holds a number into.

The same here would cut the memory of the screen's cells to a third, and make clearing, copying and comparing cells cheaper. The scrollback would gain nothing, as it is stored without cells already.

It is left undone because:

- It changes the type that the parser, resizing, selections, search, links, images, the scrollback and the renderer all read, at a high risk of subtle errors.
- The table of styles has to be kept: styles counted, freed and, when it is full, given new numbers.
- What it would gain has not been measured.

It is worth taking up when a profile shows the parser's thread spending much of its time writing, clearing or copying cells.
