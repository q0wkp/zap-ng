# How configuration of earlier versions is converted

<p align="right">
    <strong>English</strong> | <a href="../zh_CN/design/configuration-migrations.md">中文</a>
</p>

This page describes how ZapNG turns configuration written by an earlier version, in files and in the database, into
the form it reads, through the hook `migrate` of the plugin Zap Upgrade Assistant (`plugins/import-zap`), and how a
new conversion is added. How a plugin is written is in [Plugins](../plugins.md), the import of a Zap install in
[Importing from Zap](../importing-from-zap.md), and what the migrations of the SSH profiles do in
[Where SSH profiles and host memory are kept](ssh-profile-storage.md#migration). The migrations of the database's
tables (`crates/persistence`) are outside this design.

ZapNG itself reads the present form alone. Every earlier form is known to the plugin only, so the code that reads
the configuration does not grow with each redesign.

## Parts

| Part | Where | What it does |
|------|-------|--------------|
| The list of steps | `[[migrations]]` in `plugins/import-zap/plugin.toml` | Each step's number, the part of the configuration it converts (`ssh`) and the tables of the database it needs, readable without loading the plugin |
| The steps | `STEPS` in `plugins/import-zap/src/migrations.rs`, each step in a file of its own | The conversions |
| The record | `plugins/import-zap/migrated` in ZapNG's state directory | The number of the last step done, as text. It is also the lock between processes |
| The runner | `Migrations` in `crates/zap_ng_plugin/src/migrations.rs` | Compares the record with the list, calls the hook, records what was done |
| The configuration files | `ConfigPaths` in `crates/zap_ng_plugin/src/config_files.rs` | Reads and replaces the configuration files a user may keep as links, for a step |
| The database | `Database` in `crates/zap_ng_plugin/src/database.rs` | Gives a step the rows of the tables it needs, and stores the values it changes |
| The application's side | `migrate_configuration` in `app/src/plugins/mod.rs` | Runs the migrations of the shipped plugins on start and keeps the failures for the interface |

The steps there are:

| Step | Part | Converts | Into |
|------|------|----------|------|
| 1 | `ssh` | `ssh-profiles.toml` | The directory `ssh/` |
| 2 | `ssh` | The tables `ssh_nodes`, `ssh_servers` and `ssh_onekey_credentials` of the database | Profiles, groups and shared credentials in `ssh/`; after an import, the [secrets saved for the hosts](#after-an-import) are copied too |
| 3 | `left-panel` | The tab name `ZapDrive` in the table `panels`, which Zap wrote | `WarpDrive` |
| 4 | `command-permissions` | The agent's command lists in `settings.toml` and in the profiles in the database, and the deny list's earlier name | The [lists in `zap-ng.toml`](#the-agents-command-lists) that hold for every profile |
| 5 | `ssh-passphrases` | The private keys' passphrases kept in ZapNG's keychain service under the id of a profile or a shared credential | Nothing: they are [deleted](#passphrases-under-the-ids-of-hosts) |

Only shipped plugins are asked: the `[[migrations]]` of a plugin the user installed are ignored.

## On start

`run_internal` (`app/src/lib.rs`) goes through these steps:

1. A factory reset and the plugin calls left for this start, an import among them, are carried out.
2. On Linux, a start whose arguments a running ZapNG takes over ends here. That instance may be of the version
   before an update, and its files are not converted while it uses them.
3. The migrations run.
4. The database is opened and the settings are read.

Only the size limits of the log are read earlier, since the log is opened first.

The import and the migrations have no time limit, and the main window opens once they are done. How they are followed
and stopped is under [Following and stopping](#following-and-stopping).

| Launch mode | Migrations |
|-------------|------------|
| The app | Run |
| The command line, such as `zap-ng agent run` | Run: it reads the same configuration, and may be the first thing started after an update |
| Integration tests | Run, in the test's own home directory |
| The remote server on an SSH host | Not run: it serves another computer's ZapNG and reads no configuration of the user's |

The runner then goes by the record:

| Record | What happens |
|--------|--------------|
| The newest step's number or higher | Nothing: two small files were read, the manifest and the record |
| None, and ZapNG was never used here (its directories hold nothing but logs and the plugins' working directory) | The newest step is recorded without a call |
| None, and ZapNG was used here | Every step runs |
| A lower number | The steps after it run |
| Not a number | Every step runs |

Taking a used install for a new one would leave its configuration behind, and the opposite mistake only runs steps
that find nothing to do. So anything unknown in those directories counts as used.

All steps to run are asked for in one call of the hook, so the component is loaded and compiled once.

## Following and stopping

`follow` in `app/src/plugins/startup.rs` runs the call and watches it from a thread beside it. After one second it
opens a small window with the plugin's name, the step it is on, a bar that fills, and a Stop button. The window says
Not responding after 30 seconds without a sign of life (`PATIENCE` in `crates/zap_ng_plugin/src/run.rs`), and goes
back at the next one. A line under it says that the plugin may still be computing, which shows no sign either. A sign
of life is any call the plugin makes into ZapNG, those for its files included. Time spent in a call that waits for
something else, such as a keychain prompt, does not count.

The window is a process of its own, the same executable with a hidden subcommand:

- A process can have only one event loop, and ZapNG's belongs to the main window. Opening the main window first
  would mean that it starts without settings and database, or reads files that are half converted.
- The window writes no file, and a crash in it leaves the conversion alone. It is then opened once more.
- It takes the theme, the interface font and the language from the settings files as they are when it opens
  (`app/src/settings/look_in_files.rs`), without waiting for them. If the theme in use can't be read, because the
  file is being converted or there is none yet before an import, the window takes another theme the settings name,
  or else the default dark or light one, as the system is.
- It learns the state and the progress from its standard input and closes when that ends, so none is left behind by a
  killed ZapNG. On its standard output it says that its first frame is drawn, and that Stop was clicked.

| What the user does | What happens |
|--------------------|--------------|
| Clicks Stop, or closes the window | The call is stopped at once, and ZapNG starts |
| Nothing | The call goes on, however long it takes |
| Starts `zap-ng agent run` or another command | There is no window. The state is written to standard error, and Ctrl+C ends the command |

### Progress

The plugin says how far it is with the host function `progress`: how much is done, of how much, and the name of the
step, whose text in each language is in the manifest's `[steps]`. A plugin that never calls it, as one built before
the function existed, is shown with its task and a bar that runs along the track.

- The bar never goes back: a lower figure than the last is ignored (`crates/zap_ng_plugin/src/run.rs`).
- It is never full while the call goes on: what the plugin calls done is shown as 99% (`MOST_WHILE_RUNNING`).
- The Zap upgrade assistant weighs its work before it begins (`plugins/import-zap/src/progress.rs`): an import by the
  size of the files to copy, and a fixed share for the settings and for each saved secret; the migrations by the
  same share for each step that is to run.

### When no window can be shown

While the window is there, only the user stops a plugin, since one that is silent may be computing. Without it
nobody can be asked, and the main window might never open. A window counts as failed when its process ends with an
error, or has not drawn its first frame after 20 seconds (`DRAWING_LIMIT`), which leaves time for a slow computer that
loads its graphics driver. Once both openings have failed (`OPENINGS`), a call that does not respond is stopped as if
the user had clicked Stop. One that gives signs of life goes on.

The main window then shows a dialog (`app/src/plugins/failure_dialog.rs`), and the log has the same text. A plugin
that crashes before the main window opens gets the same dialog. One the user stopped does not, nor one that failed
with an error of its own, which has its place under [Results](#results).

- The text has ZapNG's version, the system, the plugin, the hook, the step and the progress, how long the call ran and
  was silent, why it was stopped, why each window failed, and the last log lines of the call, those of level debug
  included, whatever the log's level is (`app/src/plugins/failure.rs`).
- Those lines are kept in memory while the call runs, the newest 64 KiB of them (`MOST` in
  `crates/zap_ng_plugin/src/run_lines.rs`).
- No secret is in it: every value the plugin reads from the keychain or writes to it is remembered for the length of
  the call, and a line that holds one, or a part of it, is replaced. An error in a settings file is given
  without quoting the file. The home directory is written as `~`.
- Only its Close button closes the dialog, so that neither a key meant for the terminal nor saving takes the text
  away. Where Linux has neither `zenity` nor `kdialog` to ask for a place, the file goes into the downloads directory
  or the home directory, and the dialog says where.

### Stopping

Stopping ends the plugin's code wherever it is. For the few steps that belong together (moving finished files into
place), the plugin asks through the host function `hold-stop` to be left alone, for 10 seconds at most (`HOLD_LIMIT`),
and a stop takes effect after them. So the files are the old ones or the new ones:

- A stopped migration counts as failed, is shown as such, and runs again on the next start.
- A stopped import has copied Zap's files under other names only, or has put them all into place. It is not made
  again by itself; the next start asks about it.

A file operation of the plugin that has begun is waited for, 2 seconds at most (`FILE_OPERATION_LIMIT`). One that ZapNG
makes for the plugin, such as replacing the settings, can't be ended by a stop: on a network drive whose server is
gone, ZapNG waits until the system gives up. The settings it would read next are on the same drive.

## Steps

- A step's number never changes, and numbers only rise.
- A step looks for the old form itself and succeeds when there is none, so that any step can run again.
- A step leaves either the old form or the new one, whole, wherever it is stopped: it writes the new form under
  another name, moves it into place, and only then puts the old one aside. The one exception is a
  [linked file](#linked-configuration-files) that can't be replaced.
- What a step took from the database stays there, so nothing is lost while the new form is written. Where that would
  have it taken again, as after an import, the step notes what it took: step 2 lists the ids under `migrated` in
  `ssh-profiles-state.toml`, a key ZapNG keeps without reading it, so a profile the user deleted does not come back.
  Step 4 is the exception: it takes the lists out of the profiles in the database once they are in the file, since
  Warp's code would otherwise move them into `settings.toml` on the same start.
- A step works on the files as TOML tables, not through ZapNG's present types. Those follow the present form: a
  step that shared them would drop every key that a later redesign renames, before that redesign's own step sees it.
- An error names the file and the line and says what is wrong, without quoting the line, which may hold a secret.
  It is for the interface; the log gets the step's number and part alone.
- Files a step makes are readable by the user alone. A `settings.toml`, `zap-ng.toml` or `ssh/manager.toml` that was there
  keeps its owner and permissions.

## Results

| Case | Outcome |
|------|---------|
| Every step went through | The newest number is recorded |
| A step failed | Its files are as they were, and the steps after it run all the same. The last step before it is recorded, so that it runs again on the next start, with those after it. The interface shows the error |
| The database can't be read, or another process holds it for more than 5 seconds | The steps that need it fail without being run, so none of them takes it for an empty one. The others run |
| The plugin can't be loaded, crashes, or is [stopped](#stopping) | Every step that was to run counts as failed |
| The shipped plugins are missing, as in a build run from the source tree | Nothing is converted, and the log says so |
| ZapNG is killed during a step | Nothing was recorded, and the next start runs the steps again |
| Two processes start together | One takes the lock and converts. The other waits for it, finds the steps done, and goes on with the converted files |

A failure is shown under the plugin in Settings > Plugins, and on the page of the part itself where it has one, which
asks with `plugins::migration_error`. Where a step takes the new form's presence for its work being done, as step 1
does, nothing may be written there while there is an error.

## After an import

An import of Zap puts files in place that may be in any earlier form, whatever step this computer had reached.
The import reads Zap's `settings.toml` and replaces ZapNG's through the same functions as the steps, so either may be
a [link](#linked-configuration-files). Any other link in Zap's directories is left out.

Before the import begins, the record is set to 0 (`run_migrations_again`), so every step runs right after it, on the
same start. An import that is interrupted leaves the record at 0 for the next start.

The secrets Zap saved for its SSH hosts are copied by step 2, since the hosts' ids are known only from the imported
database. The import leaves the file `ssh-secrets-pending` in the plugin's working directory, and step 2 removes it
once they are copied. Without that file step 2 does not touch the keychain, so an update brings no question of the
system's about access to it. The plugin never sees a secret: the host functions `copy-ssh-secret` and
`copy-ssh-passphrase` copy one inside the application. On a computer without a keychain, or where the user refuses
access, nothing is copied and the step goes through, since asking again on every start would not help.

A password is copied under the id it had. Zap also kept a private key's passphrase under the id of the host or shared
credential that uses the key, while ZapNG keeps it for the key, under a hash of the path by which ssh asks for it:

| Case | What happens to the passphrase |
|------|--------------------------------|
| One host or credential with the key | It is kept for the key, and the host connects without a question |
| Several with the same key and different passphrases | The first one is kept: the shared credentials' before the hosts', the hosts' in the order of Zap's list. A key has only one passphrase, and which of them it is can't be told. If it is the wrong one, ssh asks, and the answer can be remembered in its place |
| ZapNG has a passphrase for the key already | That one stays, and Zap's is not read |
| A host that logs in with a key but names none | It is not copied, as there is no key to keep it for. ssh tries its default keys and asks |
| A host deleted in ZapNG, or given another key there | It is not copied |

Reading stops at the first passphrase found for a key, since macOS may ask the user about every entry of Zap's.

## Passphrases under the ids of hosts

Step 5 deletes the entries `<id>:passphrase` of ZapNG's own keychain service `zap-ng.ssh`, which nothing reads: a
connection, the menu of saved secrets and the sync go by the key. The passphrases are not moved to their keys. ssh asks
for each once more, and the answer can be remembered.

- The ids come from the profiles and shared credentials in `ssh/`, from the rows of the database and from the list
  `migrated` in `ssh-profiles-state.toml`, which also has hosts deleted since. While a profile or `manager.toml` can't
  be read, its ids are not known and the step waits. That includes a link that leads nowhere or out of the directories
  the plugin is given.
- The plugin passes the ids alone, and the host function `delete-ssh-passphrases` adds the rest of the name. It leaves
  out an id that begins with `key:`, as a key's own entry does. So no other kind of secret can be deleted, nor anything in
  Zap's service `zap.ssh`, which Zap may still use.
- The user is asked for nothing. On macOS the entries are deleted without being read, with the keychain's dialogs
  turned off for that time. On Linux the secret service is told to show no prompt. Where the keychain is locked or
  wants to ask first, the step fails at once and runs again on the next start. It also fails after 5 seconds
  (`DELETE_TIMEOUT` in `crates/zap_ng_ssh_manager/src/secrets.rs`) without an answer.
- An entry that is not there is no failure. Neither is a Linux desktop on which no program keeps secrets.
- The step has a part of its own, `ssh-passphrases`, since the pages that ask about `ssh` would take its failure for
  profiles that were not converted.
- Until the step went through, deleting a profile or a credential, a download of the sync that removes one, and the
  factory reset delete such an entry too.

## The plugin's switch

Turning Zap Upgrade Assistant off in Settings > Plugins ends its questions and its import. Migrations run all the
same, and the plugin's description says so: without them the configuration would seem to be gone after an update,
for a reason nobody would look for in that switch.

## Directories

The manifest names ZapNG's directories as they are by default, relative to the home directory (`.config/zap-ng`).
The application tells the host where each one is on this computer (`placed` in `HostDirs`), since `XDG_CONFIG_HOME`
and the like may move it, and which of them belong to the other operating system and are not offered.

## Linked configuration files

Users who keep their configuration in a repository often have its files as links into it. The sandbox gives a plugin
whole directories, and a link that leads out of them can't be opened there. Giving the plugin the directory the link
leads to would open the rest of the repository to it, so the application does the reading and writing instead: the
plugin asks through host functions for a file by its role, and the application follows the link.

| Role | File | Used by |
|------|------|---------|
| `settings` | `settings.toml` | Step 4 and the import |
| `zap-ng` | `zap-ng.toml` | Step 4 and the import |
| `ssh-profiles` | `ssh-profiles.toml`, only read | Step 1 |
| `ssh-manager` | `ssh/manager.toml` | Steps 2 and 5 |
| `imported-settings` | Zap's `settings.toml`, only read | The import |

A plugin can neither name nor learn a path this way, since the errors hold the file's name alone. The functions
answer only in the hooks that the manifest lists as `config_files` under `[capabilities]`, and only shipped plugins may
have capabilities.

`replace` first writes the new text of every file beside it, as `.<name>.zap-ng-unfinished`, then moves each over its
file, `zap-ng.toml` before `settings.toml`. If one can't be written, none is changed. The text stands beside the file
the link leads to, in the user's repository, since a file can be moved over another only within one file system. It is
gone once the step ends, and what a killed ZapNG left there is removed when the migrations run on the next start.

| Case | What happens |
|------|--------------|
| A link, through other links or a linked directory, relative or not | The file it leads to is converted, and every link stays |
| The directory of the file can't be written, the file belongs to another user, or it is a mount point | The file is written over where it is, which keeps its owner. A crash in the middle of that can leave a mixture of both texts; on a full disk the old text is put back |
| The file is read-only | The step fails. It goes through once the file can be written, or once the old keys are gone from it |
| The link leads to a missing file | The step fails: the file may be on a disk that is not there now, and taking it for an empty one would record the step as done |
| The link leads to a directory, or in a circle | The step fails |
| Both files lead to the same one | The step fails if it would change both, since the second text would replace the first |
| `ssh-profiles.toml` is a link | It is converted like a file, and then the link is renamed to `ssh-profiles.toml.bak`. The file it leads to stays as it is, so it may be read-only |
| `ssh/` or `ssh/profiles/` is a link out of the configuration directory | Step 2 fails if there are hosts to add, and step 5 in any case: the application gives access to single files, not to directories |
| A `profile.toml`, or a profile's own directory, is a link out of the configuration directory | Step 5 fails on every start until the profile itself is there, since a passphrase saved under its id would be left behind. Step 2 can't tell the profile's id, so it adds a host of the database that has the same one |

ZapNG follows links as well when it saves settings (`write_file_atomically` in
`crates/warpui_extras/src/user_preferences/mod.rs`) and the files of the SSH profiles (`write_text` in
`crates/zap_ng_ssh_manager/src/profiles/store.rs`), and makes a missing file where the link leads.

## What a step can read

| Data | How a step gets it | What is missing |
|------|--------------------|-----------------|
| The [files that may be links](#linked-configuration-files) | `work.machine.config_files`, whose `read` gives the text and whose `replace` writes one or several | A file that is not there reads as none. A key that is not in the file is not in the parsed table. A key that holds the default value is, so the two are told apart, which ZapNG's own settings types do not do |
| Every other file in ZapNG's directories | Under `work.machine.home`, read and written by the step itself | A link out of these directories can't be opened |
| Rows of the database | `work.rows("<table>")`, for a table listed under `tables` in the step's manifest entry | A table the database does not have reads as one without rows, and a column it does not have is not in the row; a null is there as null |
| Settings ZapNG keeps out of `settings.toml` | On Linux, in `user_preferences.json` in the configuration directory, as a file | On macOS they are in the system's preferences, which a step can't reach |
| The user's login name | `work.machine.user` | Empty |

A settings change that ZapNG or Warp's code makes by itself on start, such as moving the agent's execution profiles
from the database into `settings.toml` (`migrate_settings_profiles`), happens after the migrations. A step that needs
such data therefore looks in both places: in the file for an install where that was done, and in the database for
one where it was not. The database keeps those profiles as JSON in `generic_string_objects`, and what each object is
in `object_metadata`, so such a step lists both tables.

### The database

`given` reads the listed tables whole and in one transaction, just before the call. It passes every column under its
name and SQLite's `rowid`, and knows nothing of their meaning, so a new step needs no code in the application. A binary
value reads as null. Rows can hold secrets: they go to the plugin alone, never to the log.

A step changes the database by adding to `work.changes`, one entry a value: the table, the `rowid`, the column, the
value it was given and the new one. `take` applies the changes of a step in one transaction, and only while each value is
still the one the step was given. If one can't be made, none is, and the step counts as failed. A step can change only
the tables it lists, and can't add or remove rows.

A step's files are written before its changes are stored, so a step that does both must be able to run again on
finished files. All the steps of a start are given the database as it was before the first of them; one that would
change a value an earlier step of the same start changed fails, and goes through on the next start.

The trait `MigrationData` stands between the runner and `Database`, so data from another source needs an
implementation of its two functions and no change to the runner.

## The agent's command lists

ZapNG keeps the commands the agent may run, asks about and may never run in three lists for all profiles, under
`[agent]` in `zap-ng.toml`. Step 4 fills them from every place where an earlier version kept such a list:

| Place | Lists | When it counts |
|-------|-------|----------------|
| `command_allowlist` and `command_denylist` of each profile under `agents.execution_profiles` in `settings.toml` | Allow, ask | Whenever the file has profiles |
| The same keys of the profiles in the database | Allow, ask | When the file has no profiles. Otherwise the database holds an old copy, which only loses its lists |
| `agent_mode_command_execution_allowlist` and `agent_mode_command_execution_denylist` under `agents.profiles` in `settings.toml` | Allow, ask | When neither the file nor the database has a default profile, which ZapNG would make from them. Otherwise nothing reads them, and they stay |
| `agent.command_blacklist` in `zap-ng.toml` | Deny | Always |

- The entries are united, those already in `zap-ng.toml` first, so nothing a profile had is lost. One that a profile
  allowed and another asked about is on both lists, and the ask list goes before the allow list.
- An ask list missing from one profile stands for the built-in entries when another profile has a list, since that is
  what the profile asked about. When no profile has one, the ask list is not touched.
- A list that would hold just what ZapNG starts with is not written, so that later changes to the built-in entries
  reach whoever never changed it. An empty `command_blacklist` is dropped for the same reason: it was the default.
- What was taken is removed from its place. Run again, as after an import, the step finds nothing there and does not
  bring back what the user has removed from the new lists.
- `zap-ng.toml` is moved into place before `settings.toml`, and the database is changed last. A run that was stopped in
  between unites the same entries again, which changes nothing.
- ZapNG saves a profile without its lists when they are the built-in ones (`ExecutionProfileFile` in
  `app/src/ai/execution_profiles/config.rs`), and with them otherwise. The first keeps the lists that were taken from
  being written again, and the second keeps those that could not be converted yet when the user edits the profile.

Until the conversion succeeds the agent goes by the lists in `zap-ng.toml` or the built-in ones, and Settings > Command
permissions shows why.

## Adding a migration

1. Write the step in a file of its own in `plugins/import-zap/src/`, as a function that takes the `Work` of
   `migrations.rs`.
2. Add it at the end of `STEPS`, with the next number and the name of its part.
3. Add the same number and part as a `[[migrations]]` entry in `plugin.toml`, with the `tables` it needs, if any.
4. Have the part's own page show `plugins::migration_error`.

The code that reads the configuration is changed to the new form and nothing else.
