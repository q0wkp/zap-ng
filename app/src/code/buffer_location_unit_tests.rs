// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warp_util::file_type::is_markdown_file;
use warp_util::host_id::HostId;
use warp_util::local_or_remote_path::LocalOrRemotePath;
use warp_util::standardized_path::StandardizedPath;

use super::*;

fn remote(path: &str) -> LocalOrRemotePath {
    LocalOrRemotePath::Remote(RemotePath::new(
        HostId::new("test-host".to_string()),
        StandardizedPath::try_new(path).unwrap(),
    ))
}

#[test]
fn remote_markdown_detected_via_language_path() {
    // 远端文件没有本地路径,Markdown 识别必须走 `language_path()`(只取后缀)。
    assert!(is_markdown_file(
        remote("/home/user/notes/README.md").language_path()
    ));
    assert!(is_markdown_file(
        remote("/home/user/doc.markdown").language_path()
    ));
    assert!(is_markdown_file(remote("/srv/CHANGELOG").language_path()));
    assert!(!is_markdown_file(
        remote("/home/user/src/main.rs").language_path()
    ));
    assert!(!is_markdown_file(
        remote("/home/user/data.json").language_path()
    ));
}
