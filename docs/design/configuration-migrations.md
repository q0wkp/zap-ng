# How configuration of earlier versions is converted

<p align="right">
    <strong>English</strong> | <a href="../zh_CN/design/configuration-migrations.md">中文</a>
</p>

This page describes how ZapNG turns configuration files written by an earlier version into the form it reads,
through the hook `migrate` of the plugin Zap Upgrade Assistant (`plugins/import-zap`), and how a new conversion is
added. How a plugin is written is in [Plugins](../plugins.md), the import of a Zap install in
[Importing from Zap](../importing-from-zap.md), and what the first migration does with the SSH profiles in
[Where SSH profiles and host memory are kept](ssh-profile-storage.md#migration). The migrations of the database's
tables (`crates/persistence`) are outside this design.

ZapNG itself reads the present form alone. Every earlier form is known to the plugin only, so the code that reads
the configuration does not grow with each redesign.

## Parts

| Part | Where | What it does |
|------|-------|--------------|
| The list of steps | `[[migrations]]` in `plugins/import-zap/plugin.toml` | Each step's number and the part of the configuration it converts (`ssh`), readable without loading the plugin |
| The steps | `STEPS` in `plugins/import-zap/src/migrations.rs`, each step in a file of its own | The conversions |
| The record | `plugins/import-zap/migrated` in ZapNG's state directory | The number of the last step done, as text. It is also the lock between processes |
| The runner | `Migrations` in `crates/zap_ng_plugin/src/migrations.rs` | Compares the record with the list, calls the hook, records what was done |
| The application's side | `migrate_configuration` in `app/src/plugins/mod.rs` | Runs the migrations of the shipped plugins on start and keeps the failures for the interface |

Only shipped plugins are asked: the `[[migrations]]` of a plugin the user installed are ignored.

## On start

`run_internal` (`app/src/lib.rs`) goes through these steps:

1. A factory reset and the plugin calls left for this start, an import among them, are carried out.
2. On Linux, a start whose arguments a running ZapNG takes over ends here. That instance may be of the version
   before an update, and its files are not converted while it uses them.
3. The migrations run.
4. The database is opened and the settings are read.

Only the size limits of the log are read earlier, since the log is opened first.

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

## Steps

- A step's number never changes, and numbers only rise.
- A step looks for the old form itself and succeeds when there is none, so that any step can run again.
- A step leaves either the old form or the new one, whole, wherever it is stopped: it writes the new form under
  another name, moves it into place, and only then puts the old one aside.
- A step works on the files as TOML tables, not through ZapNG's present types. Those follow the present form: a
  step that shared them would drop every key that a later redesign renames, before that redesign's own step sees it.
- An error names the file and the line and says what is wrong, without quoting the line, which may hold a secret.
  It is for the interface; the log gets the step's number and part alone.
- Files a step makes are readable by the user alone.

## Results

| Case | Outcome |
|------|---------|
| Every step went through | The newest number is recorded |
| A step failed | Its files are as they were, and the steps after it run all the same. The last step before it is recorded, so that it runs again on the next start, with those after it. The interface shows the error |
| The plugin can't be loaded, stops, or takes longer than 10 minutes (`MIGRATE_TIMEOUT`) | Every step that was to run counts as failed |
| The shipped plugins are missing, as in a build run from the source tree | Nothing is converted, and the log says so |
| ZapNG is killed during a step | Nothing was recorded, and the next start runs the steps again |
| Two processes start together | One takes the lock and converts. The other waits for it, finds the steps done, and goes on with the converted files |

A failure is shown in two places: under the plugin in Settings > Plugins, and on the page of the part itself, which
asks with `plugins::migration_error`. While there is an error, nothing may be written where the new form belongs, or
the next start would take that for the converted one.

## After an import

An import of Zap puts files in place that may be in any earlier form, whatever step this computer had reached.
Before the import begins, the record is set to 0 (`run_migrations_again`), so every step runs right after it, on the
same start. An import that is interrupted leaves the record at 0 for the next start.

## The plugin's switch

Turning Zap Upgrade Assistant off in Settings > Plugins ends its questions and its import. Migrations run all the
same, and the plugin's description says so: without them the configuration would seem to be gone after an update,
for a reason nobody would look for in that switch.

## Directories

The manifest names ZapNG's directories as they are by default, relative to the home directory (`.config/zap-ng`).
The application tells the host where each one is on this computer (`placed` in `HostDirs`), since `XDG_CONFIG_HOME`
and the like may move it, and which of them belong to the other operating system and are not offered.

## Data that is not in files

A step can be given data by the application and give data back, for configuration the plugin cannot reach as a file,
such as a table of the database. The payload of the hook carries `data` beside a step's number, and so does its
answer. On the application's side that is the trait `MigrationData`: `given` supplies the data of a step about to
run, and `take` stores what came back. A step counts as done only once `take` succeeded. The application passes
`FilesOnly`, which gives nothing.

## Adding a migration

1. Write the step in a file of its own in `plugins/import-zap/src/`, as a function that takes the `Work` of
   `migrations.rs`: the home directory, and the data if it needs any.
2. Add it at the end of `STEPS`, with the next number and the name of its part.
3. Add the same number and part as a `[[migrations]]` entry in `plugin.toml`.
4. Have the part's own page show `plugins::migration_error`, and write nothing while there is one.
5. If the step needs data that is not in files, pass an implementation of `MigrationData` in
   `migrate_configuration`.

The code that reads the configuration is changed to the new form and nothing else.
