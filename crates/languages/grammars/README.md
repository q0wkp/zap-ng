# Language grammars
Each directory here configures one language of the code editor. The parser and the highlighting queries come from the [arborium](https://crates.io/crates/arborium) crate, so a directory holds no `highlights.scm`.

## Add a language
1. Add arborium's `lang-<NAME>` feature to the `arborium` dependency in the root `Cargo.toml`.
1. In `crates/languages/src/lib.rs`, add it to `SUPPORTED_LANGUAGES` (raising the array's length) and to `get_arborium_highlight_query`.
1. Add its file extensions or file names to `language_by_filename_parts`.
1. Where arborium's name for it differs from the directory's, map it in `to_arborium_name`.
1. Add the other names people write for it to `normalize_language_name`.
1. Create `grammars/<NAME>/` with the files below.
1. Run `cargo test -p languages`, which loads every supported language.

## Files of a language

| File | Required | Contents |
| --- | --- | --- |
| `config.yaml` | yes | display name, indent unit, comment prefix, bracket pairs |
| `indents.scm` | no | tree-sitter query for automatic indentation |
| `identifiers.scm` | no | tree-sitter query for the symbols of a file's outline |

### config.yaml
```yaml
display_name: "Python"
indent_unit:
  space: 4
comment_prefix: "#"
brackets:
  - start: "{"
    end: "}"
```
`indent_unit` is `space: <COUNT>` or `tab`. `comment_prefix` and `brackets` may be left out. The values are in the language's style guide.

### indents.scm
Capture the nodes whose contents are indented as `@indent` and the tokens that close them as `@outdent`:
```scheme
[
  (list)
  (function_definition)
] @indent

[
  ")"
  "]"
] @outdent
```
Other editors' queries are a starting point; only these two captures are read:
1. https://github.com/helix-editor/helix/blob/101a74bf6edbbfdf9b0628a0bdbbc307ebe10ff2/runtime/queries/python/indents.scm
1. https://github.com/zed-industries/zed/blob/85bdd9329b550475aae34340e50abd4e79f2dd82/crates/languages/src/python/indents.scm

### identifiers.scm
Capture comments as `@comment` and each definition's name as `@definition.<KIND>`; `<KIND>` is shown before the name in the outline:
```scheme
(comment) @comment
(function_definition name: (identifier) @definition.def)
```
