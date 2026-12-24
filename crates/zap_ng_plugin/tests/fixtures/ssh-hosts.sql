-- SPDX-FileCopyrightText: 2026 q0wkp
-- SPDX-License-Identifier: AGPL-3.0-only

CREATE TABLE ssh_nodes (
  id TEXT PRIMARY KEY NOT NULL,
  parent_id TEXT,
  kind TEXT NOT NULL,
  name TEXT NOT NULL,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  is_collapsed BOOLEAN NOT NULL DEFAULT 0
);
CREATE TABLE ssh_onekey_credentials (
  id TEXT PRIMARY KEY NOT NULL,
  label TEXT NOT NULL,
  username TEXT NOT NULL DEFAULT '',
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  kind TEXT NOT NULL DEFAULT 'password',
  key_path TEXT DEFAULT NULL
);
CREATE TABLE ssh_servers (
  node_id TEXT PRIMARY KEY NOT NULL,
  host TEXT NOT NULL,
  port INTEGER NOT NULL DEFAULT 22,
  username TEXT NOT NULL DEFAULT '',
  auth_type TEXT NOT NULL DEFAULT 'password',
  key_path TEXT,
  startup_command TEXT DEFAULT NULL,
  notes TEXT DEFAULT NULL,
  last_connected_at TIMESTAMP,
  credential_id TEXT,
  zmx_session TEXT DEFAULT NULL
);
INSERT INTO ssh_nodes (id, parent_id, kind, name, sort_order) VALUES
  ('f1', NULL, 'folder', 'prod', 0),
  ('f2', 'f1', 'folder', 'eu', 0),
  ('s1', 'f2', 'server', 'web', 1),
  ('s2', NULL, 'server', 'db', 1),
  ('s3', 'gone', 'server', 'ops', 0),
  ('s4', NULL, 'server', 'no-row', 2);
INSERT INTO ssh_onekey_credentials (id, label, username, kind, key_path) VALUES
  ('c1', 'ops', 'ops', 'key', '/keys/ops');
INSERT INTO ssh_servers
  (node_id, host, port, username, auth_type, key_path, startup_command, notes, credential_id,
   zmx_session)
VALUES
  ('s1', 'web.lan', 22, 'deploy', 'password', NULL, NULL, NULL, NULL, NULL),
  ('s2', 'db.lan', 2222, '', 'key', '/keys/id', 'cd /srv', 'the "database"
of all', NULL, 'main'),
  ('s3', 'ops.lan', 22, '', 'onekey', NULL, NULL, NULL, 'c1', NULL);
