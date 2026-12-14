# Environment variables

A saved set of environment variables, shown in the interface as "Environment variables", is an `EnvVarCollection` in the code. Paths without a directory are in `app/src/env_vars/`.

## Data model

`EnvVarCollection`, `EnvVar` and `EnvVarValue` are defined in `crates/cloud_object_models/src/env_vars.rs`. A value is a `Constant`, a `Command` whose output becomes the value, or a `Secret` read from 1Password or LastPass.

`mod.rs` stores a collection as a generic string object in JSON format, of the type `JsonObjectType::EnvVarCollection`. It also turns the variables into shell commands for bash, zsh, fish and PowerShell (`get_initialization_string`, `serialize_variables_for_shell`).

## Where the code is

| File | What it holds |
| --- | --- |
| `manager.rs` | `EnvVarCollectionManager`: finds, creates, registers and deregisters the panes |
| `app/src/pane_group/pane/env_var_collection_pane.rs` | `EnvVarCollectionPane`, the pane that holds the view |
| `view/env_var_collection.rs` | `EnvVarCollectionView` and its actions; `open_new_env_var_collection` and `load` |
| `view/secrets.rs` | fetching a secret from a secret manager (below) |
| `view/command_dialog/` | `EnvVarCommandDialog`, where a variable's command is entered |
| `view/unsaved_changes_dialog.rs` | the dialog shown when a pane with unsaved changes is closed |
| `view/menus.rs` | the menus of a variable's secret or command, the pane's overflow menu and its context menu |
| `view/editors.rs` | the title, description and variable editors, and Tab navigation between them |
| `view/fixed_view_components.rs` | the breadcrumbs, the trash banner, the section header, the invoke and save buttons |
| `active_env_var_collection_data.rs` | the open collection: its id, revision and saving status |
| `env_var_collection_block.rs` | `EnvVarCollectionBlock`, the block added to the block list when a collection is invoked |
| `app/src/drive/items/env_var_collection.rs` | the collection as a ZapNG Drive item: its preview and click action |
| `app/src/workflows/info_box.rs` | the environment variables selector of a workflow |
| `app/src/search/command_palette/warp_drive/`, `app/src/search/command_search/env_var_collections/` | collections in the command palette and in command search |

`TerminalView::invoke_environment_variables` (`app/src/terminal/view.rs`) runs a collection in a session.

## Fetching a secret

1. A click on a row's key icon dispatches `DisplaySecretMenu(VariableRowIndex)`, which stores the row in `pending_variable_row_index`.
2. Choosing a secret manager in the menu dispatches `SelectSecretManager`, handled by `fetch_secret`.
3. `fetch_secret` takes the local shell's type, path and `PATH` from `LocalShellState` and calls `verify_installed_and_fetch_secrets` (`app/src/external_secrets/mod.rs`) on a background thread.
4. A manager that is not installed, or a failed fetch, shows an error toast.
5. Otherwise the secrets go to the `ExternalSecretsMenu` dialog (`app/src/search/external_secrets/`), which opens.
6. The chosen secret is stored as `EnvVarValue::Secret` in the pending row.
