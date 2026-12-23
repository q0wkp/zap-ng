use warpui::clipboard::ImageData;

use super::*;

fn with_image(plain_text: &str, paths: Option<Vec<String>>) -> ClipboardContent {
    ClipboardContent {
        plain_text: plain_text.to_owned(),
        paths,
        html: None,
        images: Some(vec![ImageData {
            data: vec![0x89, b'P', b'N', b'G'],
            mime_type: "image/png".to_owned(),
            filename: None,
        }]),
    }
}

#[test]
fn an_image_alone_is_left_to_the_cli_agent() {
    assert!(cli_agent_reads_clipboard_image(&with_image("", None)));
    assert!(cli_agent_reads_clipboard_image(&with_image(
        " \n",
        Some(vec![])
    )));
}

#[test]
fn text_or_paths_beside_an_image_are_pasted() {
    assert!(!cli_agent_reads_clipboard_image(&with_image(
        "A1\tB1", None
    )));
    assert!(!cli_agent_reads_clipboard_image(&with_image(
        "",
        Some(vec!["/tmp/shot.png".to_owned()])
    )));
}

#[test]
fn text_alone_is_pasted() {
    assert!(!cli_agent_reads_clipboard_image(
        &ClipboardContent::plain_text("hello".to_owned())
    ));
}
