use super::*;

#[test]
fn status_round_trips_through_proto() {
    let status = RemoteCodebaseIndexStatus {
        repo_path: "/repo".to_string(),
        state: RemoteCodebaseIndexState::NotEnabled,
        last_updated_epoch_millis: Some(42),
    };

    let proto = proto::CodebaseIndexStatus::from(&status);
    assert_eq!(proto_to_codebase_index_status(&proto), Some(status));
}

#[test]
fn unspecified_status_state_is_ignored() {
    let status = proto::CodebaseIndexStatus {
        repo_path: "/repo".to_string(),
        state: proto::CodebaseIndexStatusState::Unspecified as i32,
        last_updated_epoch_millis: None,
    };

    assert_eq!(proto_to_codebase_index_status(&status), None);
}
