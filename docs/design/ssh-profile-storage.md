# Where SSH profiles and host memory are kept

<p align="right">
    <strong>English</strong> | <a href="../zh_CN/design/ssh-profile-storage.md">中文</a>
</p>

This page describes how ZapNG stores SSH profiles on disk, one directory a profile, and how the memory file in
that directory reaches ZapNG's own agent and is written by it. How to use profiles and host memory is in
[SSH](../ssh.md) and [Agents](../agents.md). Agents that run through ACP (Claude Code, Codex) are outside this
design: they get no host memory and have no tool for it.

## Layout

Everything is under `ssh/` in the configuration directory, beside `settings.toml`:

```text
ssh/
├── manager.toml
├── profiles/
│   ├── web-1/
│   │   ├── profile.toml
│   │   └── memory.md
│   ├── web-1-2/
│   │   └── profile.toml
│   └── db (staging)/
│       ├── profile.toml
│       └── memory.md
└── openssh/
    └── bastion/
        └── memory.md
ssh-profiles.toml.bak
```

| Path | Holds | Written when |
|------|-------|--------------|
| `ssh/manager.toml` | The manager's options (`[options]`, with the ids of hidden profiles), the defaults of all profiles (`[defaults]`), the groups (`[[groups]]`, each with its id, name, parent group, icon, colour and the defaults its profiles inherit) and the shared credentials (`[[credentials]]`) | One of them changes |
| `ssh/profiles/<NAME>/profile.toml` | One profile: its id, name, group id, icon, and every setting it sets itself, the note included | That profile changes |
| `ssh/profiles/<NAME>/memory.md` | That host's memory, plain text | The user edits it, or the agent's tool appends to it |
| `ssh/openssh/<ALIAS>/memory.md` | The memory of a host of `~/.ssh/config` that has no profile | As above; the directory is made on the first write |
| `ssh-profiles.toml.bak` | The single file the [migration](#migration) started from | Once, by the migration |

Passwords stay in the system keychain, under the id of the profile or the shared credential. The passphrase of a
private key is there too, under a hash of the key's path as ssh names it when it asks (`key_passphrase_slot` in
`profiles/questions.rs`), with the home directory in place of `~`. It therefore serves every profile that uses the key,
however each writes the path. The recently used profiles and the folded groups stay in `ssh-profiles-state.toml` in the
state directory.

Groups, defaults and shared credentials are in one file and not in the profiles' directories because none of them
belongs to one host: a group's defaults are read for every profile in it, and a credential by every profile that
names it. Groups stay a list with parent ids, and a profile names its group by id, so moving a profile between
groups or renaming a group changes one file and no directory.

A profile's note (the Notes field) and its memory are two things. The note is a setting of the profile, shown in
the edit dialog, and is never sent to a model. The memory is a file of its own, for what the agent should know on
that host.

### Directory names

A profile's directory is named after the profile, so that a person browsing `ssh/profiles/` recognises it, and the
profile's identity is the `id` in its `profile.toml`, never the directory's name. The passwords in the keychain, the
list of hidden profiles and the sessions of open tabs all go by the id.

| Rule | Detail |
|------|--------|
| Characters | `/ \ : * ? " < > \|` and control characters become `-`; leading dots, surrounding spaces and trailing dots are dropped; an empty result is `profile` |
| Length | At most 100 bytes, cut at a character boundary |
| Collisions | Names are compared without case, since macOS's file system ignores it. The second profile of a name gets `-2`, the next `-3` |
| Rename | When a profile's name changes, its `profile.toml` is written first and its directory is renamed after it, memory and all. A crash between the two leaves the directory under the name it had, which reads the same, and the next write renames it |
| By hand | A directory renamed by hand reads the same; the next write names it after the profile again |

A host of `~/.ssh/config` has no id of its own, so the directory under `ssh/openssh/` is its alias, with every byte
outside `A-Z a-z 0-9 . _ -` written as `%XX`: the name maps back to exactly one alias.

## Reading

`ProfileStore::load` (`crates/zap_ng_ssh_manager/src/profiles/store.rs`) reads every directory of
`ssh/profiles/` in the order of their names, and `manager.toml`.

| Found | Result |
|-------|--------|
| No `ssh/` | No profiles; the directory is made by the first write |
| No `ssh/`, and a [migration](#migration) failed on this start | No profiles, and the whole manager is read-only, since a directory made now would be taken for the converted one. Settings > SSH profiles shows the error, no memory file can be opened, and the sync uploads no profiles. A download of the sync makes the directory and ends this state |
| `manager.toml` that can't be parsed | The whole manager is read-only: nothing is written until the file is repaired, and Settings > SSH profiles shows the error |
| A directory without `profile.toml` | Ignored |
| A `profile.toml` that can't be parsed | That profile is left out, the others load. Settings > SSH profiles names the directory and the error. Its directory is never written, renamed or removed, and its name stays taken |
| A `profile.toml` without an `id` | It gets a new id, written back to that file: a profile made by copying a directory and deleting the line |
| Two `profile.toml` with one id | The first by directory name loads; the second is reported like a file that can't be parsed |
| A profile whose group id names no group | It loads and is shown ungrouped |

## Writing

`ProfileStore` keeps what it last read or wrote of each file. A save compares the document with that and writes
only the files whose text differs, each to a temporary file in its directory that is then renamed over it. Where the user
made one of the files a link, the link stays and the file it leads to is replaced, with its owner and permissions.

1. `manager.toml` is written when the options, defaults, groups or credentials changed.
2. Each changed or new profile gets its `profile.toml`; a new profile gets a directory first.
3. Each directory named otherwise than its profile's name gives is renamed.
4. A deleted profile loses its `profile.toml` and `memory.md`, and its directory when nothing else is in it. Files
   the user put there stay, in a directory the manager ignores.

A change to one profile therefore writes one file. While the manager is read-only, a save writes nothing.

### Changes made outside ZapNG

`SshProfiles` (`app/src/ssh_profiles/model.rs`) listens to the watcher of the configuration directory
(`WarpManagedPathsWatcher`, 500 ms debounce) and reads `ssh/` again when a file under it changed. Its own writes
come back the same way; a reading equal to what it holds changes nothing. A hand edit that leaves a
`profile.toml` unreadable disables that profile as in the table above, and repairing the file brings it back
without a restart. The model also keeps the text of every memory file, so that a change to one alone is told
apart (`SshProfilesEvent::MemoryChanged`): the views have nothing to redraw for it, and the automatic upload of
the sync starts.

## Migration

A single file that holds every profile, `ssh-profiles.toml` in the configuration directory, is the form of earlier
versions. Migration 1 of the plugin Zap Upgrade Assistant (`plugins/import-zap/src/ssh_profiles.rs`) converts it
before ZapNG reads the profiles. When migrations run, and what becomes of one that fails, is in
[How configuration of earlier versions is converted](configuration-migrations.md).

1. The file is parsed as TOML. One that can't be parsed, or whose `profiles` is not a list of tables, fails the
   migration, and nothing is written.
2. The whole layout is written into `ssh.migrating/` beside it: each table of `profiles` into a directory of its
   own, the rest into `manager.toml`.
3. That directory is renamed to `ssh/`.
4. `ssh-profiles.toml` is renamed to `ssh-profiles.toml.bak`. Of a link, the link is renamed and the file it leads to
   stays as it is.

A crash before step 3 leaves the single file as the only state, and the next start begins again after removing the
half-written directory. A crash between 3 and 4 leaves both; `ssh/` wins, and the next start does step 4. ZapNG
never deletes the backup nor writes over one that is there: then the single file keeps its name.

The tables are moved as they stand, with their comments, and only `id` and `name` are looked at. A setting of the
wrong type therefore does not fail the migration: it shows afterwards as an unreadable profile or `manager.toml`,
as in the table under [Reading](#reading). Of two profiles with one id the second gets a new id, and so does a
profile without one. The directories are named by the code the store uses (`directory_names.rs`, which the plugin
compiles too), so the first save renames none of them.

To convert a single file put back by hand, from a backup for example, quit ZapNG, then remove `ssh/` and, in the
state directory, `plugins/import-zap/migrated`.

Versions before the single file, and Zap, kept the hosts in tables of the database. Migration 2
(`plugins/import-zap/src/ssh_hosts.rs`) adds them to `ssh/`: a folder becomes a group, a server a profile and a
credential a shared credential, each under the id it had, so its saved password stays its own. It writes them into
`ssh.migrating/` first. A new `ssh/` is moved into place whole; into one that is there, `manager.toml` is replaced
first, through a link where it is one, and then each profile's directory is moved in. A run that was stopped is
completed by the next. What `ssh/` already holds under an id is left as it is, and an id that was added once is not
added again. While `ssh-profiles.toml` can't be converted, the hosts wait for it. Settings > SSH profiles shows why
hosts could not be added.

## Sync

Settings > Cloud Sync uploads one section for SSH (`ProfilesSyncProvider` in `profiles/sync.rs`): the document
(options, defaults, groups, credentials, profiles), the keychain's secrets and the memories, the last two each
encrypted with the sync token. A memory is uploaded with the id of its profile, or `openssh:<ALIAS>`. Memory is
synced because it is text the user wrote for that host and expects on their other machine, and encrypted because
free text may say more about a host than its settings do.

A download decrypts everything first, so a wrong token changes nothing, then replaces the local profiles through
the same save as above and makes every local memory the downloaded one: written where the upload has one,
removed where it has none (an empty memory file is not uploaded). A profile the download does not have is
deleted with its memory. An upload without the list of memories, as a build without host memory makes, leaves
the local memory files as they are. Directory names are not
synced: each machine names them from the profiles' names.

A key's passphrase is uploaded under the hash of its path, so for a key under `~` it reaches only machines with the same
home directory. A machine with another one asks for the passphrase once and keeps it: a download neither removes the
passphrase saved there for such a key nor stores the one that nothing there would read. A passphrase that an earlier
version uploads under the id of a profile or a credential is not stored either.

## Host memory and the agent

### Which memory a session has

`host_memory_for_terminal` (`app/src/ssh_profiles/memory.rs`) decides it for the terminal a request comes from, by
the host the shell the agent works in is on (`AgentHost`):

| Session | Memory |
|---------|--------|
| Opened from a saved profile (tree, selector, settings, a split or restored pane) | That profile's |
| Opened from a host of `~/.ssh/config` listed in the manager | `ssh/openssh/<ALIAS>/` |
| An `ssh` typed into a local shell whose host (address or alias, without case) and port are those of exactly one saved profile, and whose user, when the command names one, is that profile's | That profile's |
| A typed `ssh` to an alias of `~/.ssh/config` that fits no profile | `ssh/openssh/<ALIAS>/` |
| A typed `ssh` that fits two or more profiles, or names an address no profile and no alias has; a quick connect | None |
| An `ssh` typed inside an SSH session (a nested host) | That of the one saved profile that fits where it leads ([below](#the-memory-of-a-nested-host)), else none; with several hops, the innermost host's |
| A shell in an SSH session whose host can't be told | None |
| Not an SSH session, or the session has ended | None |

A typed address with no profile has no memory because nothing durable identifies it: saving it as a profile gives
it one.

### The memory of a nested host

The memory of the host an `ssh` was typed on never stands in for that of the host it leads to: a wrong memory
would have the agent act on facts of another machine, and write its notes there.

The command line is no evidence of the host. `ssh db` typed on a bastion means what the bastion's `~/.ssh/config`
and DNS say, and a profile or an alias `db` on this machine can be another one. So the `ssh` wrapper on the bastion
sends, with its hook, what `ssh -G` resolves the command to there: the address, the port, the user when it is not
the one `ssh` takes by itself, and whether the bastion connects directly or by a jump host or proxy command
(`SshTargetValue`). `nested_memory_owner` (`crates/zap_ng_ssh_manager/src/profiles/memory.rs`) then looks for the
saved profile with that address (without case), port and user:

| Resolved address | A profile fits when |
|------------------|---------------------|
| A public address, or a name in a public domain | Its host is that address |
| One that belongs to a network: a private, link-local or carrier-grade NAT address (100.64.0.0/10), a name without a domain or in a local one (`.lan`, `.internal`) | Its host is that address, its jump host is the host the `ssh` was typed on, and that host connects directly. The same address in another network is another machine |
| The loopback, `localhost` | Never: it is the host itself |

A profile whose host is an alias that this machine's `~/.ssh/config` leads elsewhere never fits, and neither does a
host of `~/.ssh/config` without a profile. With no profile that fits, or several, there is no memory.

The shell's host is told by what was run in one shell after the other to get there (`Sessions::ssh_host_of`). The
shell of `sudo -s` or of a zmx session is on the host it was started on. The host can't be told, and there is no
memory, in these cases:

- A shell reports another host name than the one it was started from, and no `ssh` was seen: a container, or an
  `ssh` in a script.
- An `ssh` runs in the shell of a host and no shell of the further host has reported itself: it is still logging in,
  or the further host has no shell integration.
- The wrapper sent no address: the shell on the bastion was given its shell integration by another version of
  ZapNG, or it is fish, where an `ssh` is plain.

On a bastion without shell integration, ZapNG does not see an `ssh` typed there, and the agent has the bastion's
memory on the further host too.

### Reaching the model

The system prompt and the tool list never carry a host or its memory; both stay byte-identical for the whole
conversation, in or out of SSH. The memory travels as an appended context message:

1. For each request, the controller (`build_request_params_for_input`) asks for the terminal's host memory: the
   host's name, the file's path, and the file's text read then. Where two hosts are called the same, the name has
   the directory with it (`web (profiles/web-2)`), so that going from one to the other is a change of the text.
2. `host_memory_context_text` (`chat_stream.rs`) renders it as a `<system-reminder>` that names the host and
   holds the text, or says that the memory is empty.
3. The controller records it in the conversation's host memory snapshots
   (`CompactionState::record_host_memory`) only when it differs from the last one, anchored after the last
   message then in the history. They are kept apart from the snapshots of the runtime context (working
   directory, date, rules), so that a change of one does not send the other again.
4. `build_chat_request` replays every snapshot at its anchor on each request.

So the memory is sent when the conversation first has a host, again when the file's content changed (the user
edited it, the tool appended to it) or the tab moved to another host, and a short message says so when the
session ended. Nothing in the history before it is rewritten. A conversation that never had a host records
nothing. A compaction drops the snapshots anchored in the summarised part, and the next request records the
current one again.

| Constant | Value | Meaning |
|----------|-------|---------|
| `MEMORY_CONTEXT_LIMIT` | 8192 bytes | The most of a memory file that is sent. A longer file is cut after the last whole line that fits, and a closing line gives the bytes sent and the file's size |
| `MEMORY_NOTE_LIMIT` | 1024 bytes | The longest note one tool call may append |

The beginning of the file is what is kept, since the user orders the file and the tool only appends.

### The tool

`remember_for_ssh_host` takes one argument, `note`. It is in the tool list of every conversation, whatever the
terminal is connected to, because a tool list that changed with the session would break the cached prefix.
Its description, and the `tool_host_memory` section of the prompt configuration, tell the model to call it only
when the user asks for something to be remembered for the host, never on its own initiative, and never with a
secret.

`chat_stream.rs` answers the call itself, without the action executor:

| Case | Result returned to the model |
|------|------------------------------|
| The request has a host memory | Written to the host the request named to the model, also when the terminal has gone to another host since: the note, on one line, is appended as a `- ` list item to `memory.md` (the file is made when missing, and the directory of a `~/.ssh/config` host with it; the write goes through a temporary file); the result names the host |
| No host memory (a local terminal, an unmatched or ended session, a nested host without a profile) | Error `no_ssh_host`: nothing is written |
| `note` empty, longer than `MEMORY_NOTE_LIMIT`, or not a string | Error `invalid_arguments` |
| The note looks like a secret (a private key block, or a match of the secret patterns that redact outgoing requests) | Error `secret_refused` |
| The file would pass `MEMORY_CONTEXT_LIMIT` | Error `memory_full`, telling the model to ask the user to shorten the file, so that a memory the tool wrote is always sent whole |
| The file can't be written, or the profile's directory is gone (the profile was renamed or deleted while the request ran) | Error `write_failed` |

The tool only appends. Changing or removing an entry is done by the user in the editor, which keeps a model from
rewriting what the user wrote. Nothing reviews a session when it ends, no model call summarises the memory, and
there is no index of hosts.

### Editing

Edit memory, in a profile's menu in the SSH panel and in Settings > SSH profiles, opens `memory.md` in ZapNG's
code editor in a new tab (`WorkspaceAction::OpenFileInNewTab`). Saving there is a file change like any other: the
next request of a conversation on that host sends the new text.

A host without a memory has no file, since opening one to look at it should leave nothing behind. The editor then
starts empty, and the first save with text in it makes the file, and the directory of a host of `~/.ssh/config`.
Closing the tab without writing anything, or saving it empty, makes neither. `is_memory_file`
(`app/src/ssh_profiles/memory.rs`) tells the code view which missing files to open so, also when a window is
restored; any other missing file is reported as an error and its tab closes. When the agent writes the first note
while the tab is open, the note appears in it.
