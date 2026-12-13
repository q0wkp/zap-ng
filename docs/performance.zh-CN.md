# 终端性能

<p align="right">
    <a href="./performance.md">English</a> | <strong>中文</strong>
</p>

这一页说明 ZapNG 怎样在保留命令块的同时快速处理程序的输出，和 Ghostty、Alacritty 相比如何，怎样自己测量，以及还有什么可以做。

## 从程序到屏幕

| 步骤 | 线程 |
|------|------|
| 从伪终端（PTY）收集程序的输出 | `PTY reader` |
| 解析输出，写进屏幕的字符格，把旧的行移入回滚历史 | `PTY parser` |
| 绘制 | 主线程，用 GPU |

解析线程和主线程共用一份终端数据，由一把锁保护。下面的做法大多为了两件事：各个步骤不互相等待；常见的输出走捷径，少见的输出仍走完整的流程。

### 读取

- **边读边解析。** 内核每次只给出一小段输出，macOS 上约 1 KiB，Linux 上是 4 KiB，没读走之前程序只能停着等。一个线程把输出攒成最大 64 KiB 的一批，另一个线程同时解析前面的批次。
- **长输出的间隙里不睡眠。** 读到 1 KiB 以上后，如果暂时没有新内容，读取线程会立刻重试，最多 16 次，因为程序通常几微秒内就会接着写。之后只有在解析线程本来就忙的时候才继续攒，最多攒 3 ms。
- **短输出不等待。** 不到 1 KiB 的输出，例如按键的回显，会立刻交给解析线程。
- **程序不会跑得太超前。** 有四批在等待解析时暂停读取，直到解析完一批。

### 解析

- **整段处理，不逐字节处理。** 可打印的 ASCII 字符、其他文字和完整的控制序列都整段读取。少见的或被截断的内容才交给逐字节的状态机，两条路径的结果相同。
- **颜色和光标移动**在读取序列时直接生效，不分配内存。
- **用 SIMD 指令检查 UTF-8**，一次检查许多字节，每段只检查一遍。
- **同步刷新**是 Neovim、tmux 等程序用来避免闪烁的功能，它的内容收集在一块反复使用的缓冲区里。

### 写入屏幕

- **一段字符一次写完**，样式只查一次，光标只移动一次。带图片的行、插入模式和宽字符的半边仍逐个字符处理。
- **滚动不搬动任何一行。** 屏幕的各行组成一个环，滚动时只移动环的起点。在全屏程序里，如果只有部分屏幕滚动，例如分屏的编辑器，这部分的行在里面自成一个环。

### 命令块和回滚历史

- **普通的行一次复制进历史**，条件是它只有 ASCII 字符，而且样式和上一行相同。
- **命令块的高度表只在高度变化时更新**，不会每来一段输出就更新。
- **全屏程序运行时不动命令块。** 这时命令块不可见，窗口大小的变化等程序退出后再应用。

### 绘制

- **全屏程序从屏幕的副本绘制**，解析线程可以同时继续工作。
- **持续的输出每秒最多绘制 60 次**，但停顿之后可以立刻连画三帧。这样即使程序把按键的回显分几段发来，也不用等待。
- **在 macOS 上不等屏幕同步。** 画好的一帧立刻交给系统，不排队等屏幕的下一次刷新。
- **同一时间只有一个绘制请求。** 有一个在等待时，就不发送新的。
- **绘制时才查找密码提示**，不会在每段输出里都找一遍。

## 代码在哪里

| 部分 | 文件 |
|------|------|
| 用两个线程读取和解析 | `crates/warp_terminal/src/local_tty/output_pipeline.rs`，以及同目录的 `event_loop.rs` |
| 整段解析、控制序列、同步刷新 | `crates/warp_terminal/src/model/ansi/mod.rs`，以及同目录的 `csi_sequence.rs` |
| 写入字符格 | `crates/warp_terminal/src/model/grid/ansi_handler.rs` |
| 行组成的环 | `crates/warp_terminal/src/model/grid/storage.rs`，以及同目录的 `grid_storage.rs` |
| 回滚历史 | `crates/warp_terminal/src/model/grid/flat_storage/` |
| 命令块的高度，以及全屏程序背后的命令块 | `app/src/terminal/model/blocks.rs`，以及同目录的 `terminal_model.rs` |
| 绘制全屏程序 | `app/src/terminal/alt_screen/alt_screen_element.rs` |
| macOS 上不等屏幕同步 | `crates/warpui/src/platform/mac/objc/host_view.m` 里的 `makeBackingLayer` |
| 绘制次数的上限 | `app/src/throttle.rs`，以及 `app/src/terminal/view.rs` 里的 `WAKEUP_BURST` 和 `MAX_WAKEUPS_PER_SECOND` |

## 和 Ghostty、Alacritty 相比

### 读取输出

[vtebench](https://github.com/alacritty/vtebench) 测量终端读完一份输出要多久，每份至少 1 MiB。下表是耗时的中位数，单位是毫秒，越小越好：

| 测试 | 输出的内容 | ZapNG | Ghostty 1.4.0 | Alacritty 0.17.0 |
|------|------------|------:|------:|------:|
| `dense_cells` | 每格颜色都不同 | 4 | 7 | 5 |
| `medium_cells` | 录下来的一段 Vim 操作 | 4 | 8 | 6 |
| `sync_medium_cells` | 同样的内容，放在同步刷新里 | 5 | 4 | 9 |
| `unicode` | 多种文字的符号 | 2 | 2 | 6 |
| `scrolling` | 短行，进入回滚历史 | 14 | 19 | 19 |
| `scrolling_fullscreen` | 写满整行 | 12 | 17 | 35 |
| `scrolling_top_region` | 短行，只有部分屏幕滚动 | 10 | 13 | 30 |
| `scrolling_bottom_region` | 同上，换一个区域 | 9 | 14 | 10 |
| `scrolling_top_small_region` | 同上，换一个区域 | 9 | 14 | 10 |
| `scrolling_bottom_small_region` | 同上，换一个区域 | 9 | 14 | 10 |

测量用的是 Mac Studio（M5 Max，macOS 27.2.1），窗口为 155 列 47 行，字号 13 pt，vtebench 用默认设置。ZapNG 是提交 `db7065ed8e`，测于 2026-12-13；另外两个测于 2026-12-11。vtebench 只给出整数毫秒，所以 1 ms 的差距实际可能更小。它不反映帧率，也不反映按键延迟。

### 打字

下表是从按下按键到屏幕上像素变化的时间，单位是毫秒。前一个数是中位数，后一个数是 95% 的按键不超过的时间：

| 在哪里打字 | ZapNG | Ghostty 1.4.0 | Alacritty 0.17.0 |
|------------|------:|------:|------:|
| 命令行（ZapNG 里是它的输入编辑器） | 17.7 / 21.7 | 19.0 / 21.6 | 18.1 / 20.9 |
| 正在运行的 `cat` | 17.8 / 21.0 | 18.8 / 22.8 | 18.2 / 21.5 |
| 把每个按键分两段回显的程序，两段相隔 3 ms | 18.8 / 23.0 | 19.4 / 36.5 | 18.8 / 21.8 |

测量用的是同一台 Mac，屏幕刷新率 160 Hz，测于 2026-12-13，方法与 [Typometer](https://github.com/pavelfatin/typometer) 相同。前两行各测 400 次按键，第三行 200 次，每次相隔 150 ms。读一次屏幕需要 7 ms，所以在这个精度下三者没有差别，只有第三行里 Ghostty 的部分按键明显更慢。

## 自己测量

先编译 vtebench，再在要测的终端里运行它。各个终端的窗口大小和字号要相同，测量时不要运行别的程序：

```sh
git clone https://github.com/alacritty/vtebench
cd vtebench
cargo build --release
./target/release/vtebench --dat <结果文件>
```

要测 release 版本，debug 版本会慢很多倍。比较两个版本时轮流运行，各测几次。

只想测解析和写入字符格的速度，不涉及伪终端和窗口时，可以用仓库里的测试，它输出每秒处理多少 MiB：

```sh
cargo test --release -p zap_ng_terminal --lib -- --ignored --nocapture terminal_throughput
```

加上 `THROUGHPUT_DIR=<目录>`，就用这个目录里的文件作为输出；加上 `THROUGHPUT_CASE=<名称>`，就只运行一项、只跑一遍，适合配合性能分析工具。

## 没有做的：更小的字符格

屏幕上的每个字符格占 24 字节，包括字符、前景色和背景色、标志位，以及一个指向超链接等少见内容的指针。Ghostty 的字符格只占 8 字节，颜色和标志放在一张样式表里，格子里只存编号。

ZapNG 也这样做的话，屏幕字符格占的内存会降到三分之一，清除、复制和比较字符格也会更快。回滚历史不会受益，因为它本来就不按字符格存储。

没有做的原因有三点：

- 解析、调整大小、选择、搜索、链接、图片、回滚历史和绘制都直接读取这个类型，几乎都要跟着改，很容易引入不易察觉的错误。
- 样式表需要维护：统计每种样式的使用次数，释放不用的样式，表满时重新编号。
- 能快多少还没有测过。

如果性能分析显示解析线程把很多时间花在写入、清除或复制字符格上，就值得做这件事。
