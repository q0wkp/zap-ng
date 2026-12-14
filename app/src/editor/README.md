# Editor

`EditorView` (`view/mod.rs`) is the text editor behind the terminal's input box and the other text fields. Its text, selections and display mapping live in `EditorModel` (`view/model/`).

## Talking to an editor

A parent view holds a `ViewHandle<EditorView>` and calls the editor through it, as the terminal's `Input` (`app/src/terminal/input.rs`) does:

```rust
self.editor.update(ctx, |editor, ctx| editor.clear_buffer(ctx));
```

The editor answers with `Event`s (`Edited`, `SelectionChanged`, `Focused`, ...), which the parent receives through `ctx.subscribe_to_view(&editor, ...)`.

## Buffer

`Buffer` (`view/model/buffer/mod.rs`) holds the text and the selections.

- `chars_at(position)` returns an iterator over the characters from a position.
- `line_len(row)` returns the length of a row.

The text is a `SumTree<Fragment>`. Each `Fragment` has a `Text` (`buffer/text.rs`), made of an `Rc<str>` and a `SumTree<Run>`.

## Positions

| Type | What it is |
| --- | --- |
| `Point` | `row` and `column` in the buffer |
| `CharOffset` | characters from the start of the buffer |
| `ByteOffset` | bytes from the start of the buffer |
| `Anchor` | a position that moves with the text around it as the buffer is edited |
| `DisplayPoint` | `row` and `column` as drawn, after folding, soft wrapping and tab expansion |

`to_char_offset(&buffer)` converts a `Point`, an `Anchor` or a `ByteOffset` to a `CharOffset`, and `to_point(&buffer)` converts an `Anchor` or a `CharOffset` to a `Point`.

`DisplayMap` (`view/model/display_map/`) translates between buffer and display: `to_display_point(&map, ctx)` on a `Point` or an `&Anchor`, and `DisplayPoint::to_buffer_point(&map, bias, ctx)` back.

## Selections and cursors

The buffer keeps the local selections as a `Vec1<LocalSelection>`, so there is always at least one.

A `Selection` (`view/model/selections.rs`) has a `start` and an `end` anchor, `start` never after `end`; `reversed` puts the cursor at `start`. **A cursor on its own is an empty selection, where `start == end`.**

## Anchors

`Buffer::anchor_before(position)` creates an anchor with `AnchorBias::Left`, `anchor_after(position)` one with `AnchorBias::Right`. The bias decides where the anchor is after text is inserted exactly at its position.

With an anchor at row 3, column 7:

```
Partial|Eq
```

inserting 10 characters there moves an `AnchorBias::Right` anchor to column 17:

```
Partial1234567890|Eq
```

and leaves an `AnchorBias::Left` anchor at column 7:

```
Partial|1234567890Eq
```
