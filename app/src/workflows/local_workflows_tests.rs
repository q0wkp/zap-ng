// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use std::sync::Arc;

use warpui::App;

use super::*;

fn initialize_app(app: &App) {
    app.add_singleton_model(WarpConfig::mock);
}

#[test]
fn test_filter_global_workflows_for_session() {
    App::test((), |app| async move {
        initialize_app(&app);

        let local_workflows = app.add_singleton_model(LocalWorkflows::new);

        // Create a session that has "tr" as the only available command.
        let session = Session::test();
        session.set_external_commands(["tr"]);

        local_workflows.read(&app, move |local_workflows, _| {
            // Verify that all workflows either start with "tr" or punctuation.
            local_workflows
                .global_workflows(Some(Arc::new(session)))
                .for_each(|workflow| {
                    let command = workflow.command().expect("Workflow is Command Workflow");
                    assert!(
                        command.starts_with("tr")
                            || command.starts_with(|c: char| c.is_ascii_punctuation()),
                        "found workflow that should have been filtered: {command}"
                    );
                });
        });
    });
}

#[test]
fn test_workflow_by_command_name() {
    App::test((), |app| async move {
        initialize_app(&app);

        let local_workflows = app.add_singleton_model(LocalWorkflows::new);

        let global_workflow_command = r#"{{command}} 1> {{file}}"#;
        local_workflows.read(&app, move |local_workflows, ctx| {
            // Verify that all workflows either start with punctuation or with "tr".
            let Some((workflow_source, workflow)) =
                local_workflows.workflow_with_command(ctx, global_workflow_command)
            else {
                panic!("Did not find workflow with command {global_workflow_command}");
            };
            assert_eq!(workflow.name(), "Redirect stdout");
            assert_eq!(workflow_source, WorkflowSource::Global);
        });
    });
}

#[cfg(feature = "local_fs")]
#[test]
fn project_workflows_are_found_from_a_subdirectory() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    let workflows = workflows_dir(project.join(warp_core::paths::WARP_CONFIG_DIR));
    let subdirectory = project.join("src/deep");
    std::fs::create_dir_all(&workflows).unwrap();
    std::fs::create_dir_all(&subdirectory).unwrap();
    std::fs::write(
        workflows.join("check.yaml"),
        "name: Check the project\ncommand: make check\n",
    )
    .unwrap();
    assert!(load_project_workflows(&subdirectory).is_empty());

    git2::Repository::init(&project).unwrap();
    let found = load_project_workflows(&subdirectory);
    let names: Vec<_> = found.iter().map(|workflow| workflow.name()).collect();
    assert_eq!(names, ["Check the project"]);
}
