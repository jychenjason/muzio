-- Design Database schema (written by vl-index, read by the app).
-- Paths are LRM hierarchical paths from a Top, e.g. tb_top.u_dut.g_stage[0].u_stage.
-- The Virtual Top is the single scope with kind 'virtual_top' and an empty path.
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, hash TEXT NOT NULL);
CREATE TABLE scopes (
  id INTEGER PRIMARY KEY,
  parent_id INTEGER REFERENCES scopes(id),
  name TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,          -- virtual_top | module | interface | program | generate | interface_port
  def_name TEXT,               -- Module (definition) name, for instances
  def_file INTEGER REFERENCES files(id), def_line INTEGER,
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER,
  target_path TEXT             -- interface_port: the interface Instance it connects to
);
CREATE TABLE types (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL); -- kind: enum | struct
CREATE TABLE type_members (
  type_id INTEGER NOT NULL REFERENCES types(id),
  ord INTEGER NOT NULL,
  name TEXT NOT NULL,
  value TEXT,                  -- enum: integer value as decimal string
  lsb INTEGER, width INTEGER,  -- struct: bit range of the field
  member_type_id INTEGER REFERENCES types(id)
);
CREATE TABLE signals (
  id INTEGER PRIMARY KEY,
  scope_id INTEGER NOT NULL REFERENCES scopes(id),
  parent_signal_id INTEGER REFERENCES signals(id),  -- element of an unpacked array
  name TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,          -- net | variable | parameter
  direction TEXT,              -- in | out | inout | ref, for ports
  type TEXT NOT NULL,
  width INTEGER NOT NULL,
  type_id INTEGER REFERENCES types(id),
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER
);
CREATE TABLE diagnostics (
  severity TEXT NOT NULL, message TEXT NOT NULL,
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER
);
CREATE INDEX scopes_parent ON scopes(parent_id);
CREATE INDEX signals_scope ON signals(scope_id);
