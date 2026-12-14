# Test Fixtures

Markdown files for checking the Markdown viewer by hand. No automated test reads them: open a file in ZapNG and look.

| File | Checks |
| --- | --- |
| `images/image_test.md` | Image rendering: see [`images/README.md`](images/README.md). |
| `toc_anchor_test.md` | Fragment links: clicking a table-of-contents link scrolls to its heading, matched without regard to case. |
| `mermaid_sample.md` | Mermaid diagrams of many types. |

`parent_test.jpg` is the image that `images/image_test.md` reaches as `../parent_test.jpg`.
