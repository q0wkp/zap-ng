# Database migrations

ZapNG keeps its state in one SQLite file, `warp.sqlite`. The migrations in
`crates/persistence/migrations/` are compiled into the app, and every start runs the ones the file
does not have yet. A migration that has shipped is never edited: write another one.

| System | Database of a locally run ZapNG |
| --- | --- |
| Linux | `~/.local/state/zap-ng/warp.sqlite` |
| macOS | `~/Library/Application Support/dev.q0wkp.zapng/warp.sqlite` |

An installed ZapNG uses the same file. Copy it before you run or revert a migration on it.

## Setup
`script/bootstrap` installs `diesel_cli`. The `sqlite3` command is handy for looking into the
database.

## Write a migration
Run every command from the repository root.
```
diesel migration generate <MIGRATION_NAME> --migration-dir crates/persistence/migrations
```
This creates a directory with an `up.sql` and a `down.sql` to fill in.

## Run it and generate the schema
```
diesel migration run --migration-dir crates/persistence/migrations --database-url <DATABASE_FILE>
```
This also rewrites `crates/persistence/src/schema.rs`, which is never edited by hand.

Print the schema of a database that already has the migration:
```
diesel print-schema --database-url <DATABASE_FILE>
```

## Revert or redo
Revert the newest migration before switching to a branch that lacks it. `redo` reverts it and
runs it again.
```
diesel migration revert --migration-dir crates/persistence/migrations --database-url <DATABASE_FILE>
diesel migration redo --migration-dir crates/persistence/migrations --database-url <DATABASE_FILE>
```

## Schema style
- An integer primary key is named `id`.
- Table names are plural, the structs of the Rust model singular.
- A column of `bars` that references `foos.id` is named `foo_id`.

## The `schema.patch` file
`diesel_cli` applies `crates/persistence/schema.patch` on top of the `schema.rs` it generates
(`patch_file` in `diesel.toml`). To change it:
1. Run the migrations.
1. Edit `schema.rs` by hand.
1. Run `git diff -U6 > crates/persistence/schema.patch`.
