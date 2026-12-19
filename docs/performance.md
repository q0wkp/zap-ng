# Terminal performance

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/performance.md">中文</a>
</p>

How ZapNG takes in a program's output quickly while keeping it in blocks, how that compares with Ghostty and Alacritty, and how to measure it.

## From a program to the screen

| Step | Thread |
|------|--------|
| Gather the program's output from its pseudoterminal (PTY) | `PTY reader` |
| Parse it, write it into the screen's cells, move old lines into the scrollback | `PTY parser` |
| Draw | Main thread, on the GPU |

The parser and the main thread share the terminal model behind one lock. What follows keeps one step from waiting for another, and gives ordinary output a short way while unusual output takes the complete one.

### Reading

The kernel hands out about 1 KiB of output at a time on macOS and 4 KiB on Linux, and the program stands still until that is read.

- **Reading and parsing at the same time.** One thread gathers the output into batches of up to 64 KiB while another parses the batches before.
- **No sleep inside a long output.** After 1 KiB or more, the reader retries at once up to 16 times, then holds the batch for at most 3 ms while the parser is busy.
- **No wait for short output.** Less than 1 KiB, such as the echo of a key, goes to the parser at once.
- **A program cannot run ahead.** With four batches waiting, reading stops until the parser is done with one.

### Parsing

- **Runs instead of bytes.** Printable ASCII, text in other scripts and complete control sequences are taken whole. The unusual or cut off goes byte by byte, with the same result.
- **Colours and cursor movements** are applied as their sequence is read, without allocating memory.
- **UTF-8 is checked with SIMD instructions**, many bytes at a time, and once a run.
- **Synchronized updates**, which programs such as Neovim and tmux use to avoid flicker, are collected in one buffer that is used again and again.

### Writing to the screen

- **A run of characters is written in one pass**, with one style lookup and one cursor move. Lines with images, insert mode and wide-character halves go one at a time.
- **Scrolling moves no rows.** The screen's rows form a ring whose start moves. A part of the screen that scrolls by itself, as in a split editor, is its own ring.

### Blocks and the scrollback

- **A plain line goes into the scrollback in one copy**, when it is ASCII text in the style of the line before.
- **The list of block heights changes only when a block's height does**, not for every piece of output.
- **The blocks stay as they are while a full-screen program runs.** They are hidden then, and take on a new window size once the program ends.

### Drawing

- **Full-screen programs are drawn from a copy of the screen**, so that the parser can go on meanwhile.
- **Steady output is drawn at most 60 times a second.** After a pause, up to three frames are drawn at once, so a key's echo sent in pieces shows at once.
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

Measured on a Mac Studio (M5 Max, macOS 27.2.1) in windows of 155 by 47 cells at 13 pt, with vtebench's default settings: ZapNG at commit `db7065ed8e` on 2026-12-13, the other two on 2026-12-11.

vtebench reports whole milliseconds, so a difference of 1 ms may be less than that. It says nothing about frame rate or typing latency.

### Typing

From a key press to the changed pixel on the screen, in milliseconds. The first number is the median, the second is what 95% of the keys stay within:

| Typed into | ZapNG | Ghostty 1.4.0 | Alacritty 0.17.0 |
|------------|------:|------:|------:|
| The command line (in ZapNG, its input editor) | 17.7 / 21.7 | 19.0 / 21.6 | 18.1 / 20.9 |
| A running `cat` | 17.8 / 21.0 | 18.8 / 22.8 | 18.2 / 21.5 |
| A program that answers each key in two pieces, 3 ms apart | 18.8 / 23.0 | 19.4 / 36.5 | 18.8 / 21.8 |

Measured on the same Mac with its display at 160 Hz, on 2026-12-13, with the method of [Typometer](https://github.com/pavelfatin/typometer): 400 keys each for the first two rows, 200 for the third, 150 ms apart.

Reading the screen takes 7 ms a time, so the three are equal within what this can tell, except for Ghostty's slower keys in the third row.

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

| Variable | Does |
|----------|------|
| `THROUGHPUT_DIR=<DIRECTORY>` | Measures the files of that directory, as full-screen output, in place of the built-in cases |
| `THROUGHPUT_CASE=<NAME>` | Runs one case in one pass instead of the best of 7, for a profiler |
| `THROUGHPUT_CHUNK=<BYTES>` | Hands the parser that many bytes at a time instead of 65536 |

Why the screen's cells were not made smaller is in [history.md](history.md).
