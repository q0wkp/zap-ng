// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::{first_text, records};

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn a_text_with_references_is_read_whole() {
    // S3 writes the quotes of an ETag as references, and a key may hold any character.
    let xml = "<ListBucketResult><Contents>\n  <Key>a &amp; b/&lt;c&gt; &#x4e2d;.bin</Key>\n  \
               <ETag>&quot;0f3a&quot;</ETag>\n</Contents></ListBucketResult>";
    assert_eq!(
        records(xml, "Contents", &["Key", "ETag"]).unwrap(),
        [[some("a & b/<c> \u{4e2d}.bin"), some("\"0f3a\"")]]
    );
    assert_eq!(first_text(xml, "ETag").unwrap(), some("\"0f3a\""));
}

#[test]
fn white_space_around_a_text_is_dropped_and_inside_it_is_kept() {
    let xml = "<r><Key>\n   two  words &amp; more \n</Key></r>";
    assert_eq!(first_text(xml, "Key").unwrap(), some("two  words & more"));
    assert_eq!(first_text("<r><Key>  \n </Key></r>", "Key").unwrap(), None);
}

#[test]
fn a_field_keeps_its_first_value_and_an_empty_element_counts_as_present() {
    let xml = "<D:multistatus xmlns:D=\"DAV:\"><D:response><D:href>/a/</D:href>\
               <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype>\
               </D:prop></D:propstat><D:href>/b</D:href></D:response>\
               <D:response><D:href>/c</D:href></D:response></D:multistatus>";
    assert_eq!(
        records(xml, "response", &["href", "collection"]).unwrap(),
        [[some("/a/"), some("")], [some("/c"), None]]
    );
}

#[test]
fn a_reference_nobody_defined_is_an_error() {
    assert!(first_text("<r><Key>a&nope;b</Key></r>", "Key").is_err());
    assert!(records("<r><Key>a&nope;b</Key></r>", "r", &["Key"]).is_err());
}
