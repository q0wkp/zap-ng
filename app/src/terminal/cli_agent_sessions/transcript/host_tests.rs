use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use super::{
    ENTER_AGENT_HOME, FIND_NEWEST_FILE, READ_FILES_NAMING, READ_TAIL, matching_files,
    read_local_tail,
};

#[test]
fn pattern_matches_one_wildcard_a_component() {
    let root = TempDir::new().unwrap();
    for path in [
        "a/x/one.jsonl",
        "a/y/one.jsonl",
        "a/y/two.jsonl",
        "b/x/one.jsonl",
    ] {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let matches = |pattern| {
        let mut paths = matching_files(root.path(), pattern);
        paths.sort();
        paths
    };
    let expected = |paths: &[&str]| -> Vec<PathBuf> {
        paths.iter().map(|path| root.path().join(path)).collect()
    };
    assert_eq!(
        matches("a/*/one.jsonl"),
        expected(&["a/x/one.jsonl", "a/y/one.jsonl"])
    );
    assert_eq!(matches("a/y/t*o.jsonl"), expected(&["a/y/two.jsonl"]));
    assert!(matches("a/*").is_empty(), "a directory is not a file");
    assert!(matches("c/*/one.jsonl").is_empty());
}

#[test]
fn only_the_end_of_a_long_file_is_read() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("file");
    fs::write(&path, "0123456789").unwrap();

    let tail = read_local_tail(&path, 4).unwrap();
    assert_eq!(tail.bytes, b"6789");
    assert!(!tail.is_whole_file);

    let tail = read_local_tail(&path, 100).unwrap();
    assert_eq!(tail.bytes, b"0123456789");
    assert!(tail.is_whole_file);

    assert!(read_local_tail(&directory.path().join("missing"), 4).is_err());
}

#[test]
fn scripts_survive_the_single_quotes_of_any_shell() {
    for script in [
        ENTER_AGENT_HOME,
        FIND_NEWEST_FILE,
        READ_TAIL,
        READ_FILES_NAMING,
    ] {
        assert!(!script.contains(['\'', '\\']), "{script}");
    }
}
