use warp_util::standardized_path::StandardizedPath;
use warpui_core::App;

use super::*;
use crate::StandingQueryContent;
use crate::file_tree_update::{FileNodeMetadata, FileTreeEntryUpdate, RepoNodeMetadata};

fn path(path: &str) -> StandardizedPath {
    StandardizedPath::try_new(path).unwrap()
}

#[test]
fn snapshot_and_incremental_update_maintain_remote_standing_results() {
    App::test((), |mut app| async move {
        let model = app.add_model(RemoteRepoMetadataModel::new);
        let host = HostId::new("remote-host".to_string());
        let repo_path = path("/repo");
        let skill = StandingQueryContent::file(path("/repo/.agents/skills/review/SKILL.md"));
        let rule = StandingQueryContent::file(path("/repo/WARP.md"));
        let id = RemoteRepositoryIdentifier::new(host.clone(), repo_path.clone());
        let snapshot = RepoMetadataUpdate {
            repo_path: repo_path.clone(),
            remove_entries: Vec::new(),
            update_entries: Vec::new(),
            standing_results_delta: StandingQueryResultsDelta {
                upserted_project_skills: vec![skill.clone()],
                ..Default::default()
            },
        };
        model.update(&mut app, |model, ctx| {
            model.insert_from_snapshot(host.clone(), &snapshot, ctx);
        });

        let incremental = RepoMetadataUpdate {
            repo_path,
            remove_entries: Vec::new(),
            update_entries: Vec::new(),
            standing_results_delta: StandingQueryResultsDelta {
                removed_project_skills: vec![skill],
                upserted_project_rules: vec![rule.clone()],
                ..Default::default()
            },
        };
        model.update(&mut app, |model, ctx| {
            model.apply_incremental_update(&host, &incremental, ctx);
        });

        model.read(&app, |model, _ctx| {
            let results = model.standing_query_results(&id).unwrap();
            assert!(results.project_skills().next().is_none());
            assert!(results.project_rules().any(|content| content == &rule));
        });
    });
}

fn file(path_str: &str) -> RepoNodeMetadata {
    RepoNodeMetadata::File(FileNodeMetadata {
        path: path(path_str),
        extension: Some("rs".to_string()),
        ignored: false,
    })
}

fn listing(
    repo_path: &StandardizedPath,
    dir: &str,
    children: Vec<RepoNodeMetadata>,
) -> RepoMetadataUpdate {
    RepoMetadataUpdate {
        repo_path: repo_path.clone(),
        remove_entries: Vec::new(),
        update_entries: vec![FileTreeEntryUpdate {
            parent_path_to_replace: path(dir),
            subtree_metadata: children,
        }],
        standing_results_delta: StandingQueryResultsDelta::default(),
    }
}

#[test]
fn directory_listing_removes_children_gone_from_the_host() {
    App::test((), |mut app| async move {
        let model = app.add_model(RemoteRepoMetadataModel::new);
        let host = HostId::new("remote-host".to_string());
        let repo_path = path("/repo");
        let id = RemoteRepositoryIdentifier::new(host.clone(), repo_path.clone());
        let snapshot = listing(
            &repo_path,
            "/repo",
            vec![file("/repo/kept.rs"), file("/repo/deleted.rs")],
        );
        model.update(&mut app, |model, ctx| {
            model.insert_from_snapshot(host.clone(), &snapshot, ctx);
        });

        let reloaded = listing(
            &repo_path,
            "/repo",
            vec![file("/repo/kept.rs"), file("/repo/new.rs")],
        );
        model.update(&mut app, |model, ctx| {
            model.apply_directory_listing(&host, &repo_path, &reloaded, ctx);
        });
        model.read(&app, |model, _ctx| {
            let tree = &model.get_repository(&id).unwrap().entry;
            assert!(tree.get(&path("/repo/kept.rs")).is_some());
            assert!(tree.get(&path("/repo/new.rs")).is_some());
            assert!(tree.get(&path("/repo/deleted.rs")).is_none());
        });

        let emptied = RepoMetadataUpdate {
            update_entries: Vec::new(),
            ..reloaded
        };
        model.update(&mut app, |model, ctx| {
            model.apply_directory_listing(&host, &repo_path, &emptied, ctx);
        });
        model.read(&app, |model, _ctx| {
            let tree = &model.get_repository(&id).unwrap().entry;
            assert_eq!(tree.child_paths(&repo_path).count(), 0);
        });
    });
}
