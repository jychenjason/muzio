-- Design Database schema (written by muzio-index, read by the app).
-- Paths are LRM hierarchical paths from a Top, e.g. tb_top.u_dut.g_stage[0].u_stage.
-- The Virtual Top is the single scope with kind 'virtual_top' and an empty path.
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, hash TEXT NOT NULL);
CREATE TABLE scopes (
  id INTEGER PRIMARY KEY,
  parent_id INTEGER REFERENCES scopes(id),
  name TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,          -- virtual_top | module | interface | program | generate | interface_port | block | function | task | package
  def_name TEXT,               -- Module (definition) name, for instances
  def_file INTEGER REFERENCES files(id), def_line INTEGER,
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER,
  target_path TEXT             -- interface_port: the interface Instance it connects to
);
-- Unpacked arrays too large to list their elements as signals: the index range and element type.
CREATE TABLE lazy_arrays (
  signal_id INTEGER PRIMARY KEY REFERENCES signals(id),
  lo INTEGER NOT NULL, hi INTEGER NOT NULL,
  elem_type TEXT NOT NULL, elem_width INTEGER NOT NULL,
  elem_type_id INTEGER REFERENCES types(id)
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
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER,
  dims TEXT NOT NULL           -- ranges as declared, evaluated: unpacked | packed, e.g. [0:2]|[7:0]
);
-- The value of a parameter that is a known integer (decimal).
CREATE TABLE param_values (signal_id INTEGER PRIMARY KEY REFERENCES signals(id), value TEXT NOT NULL);
-- An Instance made by a macro: the outermost macro used, and its instantiation as expanded. The
-- scope's file/line are where the macro is used.
CREATE TABLE macro_expansions (scope_id INTEGER PRIMARY KEY REFERENCES scopes(id), macro TEXT NOT NULL, text TEXT NOT NULL);
-- `include directives: where the file's name is (col counts from 1, len with its quotes), and the
-- file it names.
CREATE TABLE includes (
  file INTEGER NOT NULL REFERENCES files(id), line INTEGER NOT NULL, col INTEGER NOT NULL, len INTEGER NOT NULL,
  target INTEGER NOT NULL REFERENCES files(id), UNIQUE (file, line, col)
);
-- Text that `ifdef, `elsif and `else leave out, from (line, col) up to (end_line, end_col).
CREATE TABLE inactive (
  file INTEGER NOT NULL REFERENCES files(id),
  line INTEGER NOT NULL, col INTEGER NOT NULL, end_line INTEGER NOT NULL, end_col INTEGER NOT NULL
);
CREATE TABLE diagnostics (
  severity TEXT NOT NULL, message TEXT NOT NULL,
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER
);
-- Where a Signal is driven or read. A port crossing is a port edge, never a site.
CREATE TABLE sites (
  signal_id INTEGER NOT NULL REFERENCES signals(id),
  role TEXT NOT NULL,          -- drive | load
  kind TEXT NOT NULL,          -- assign | always_ff | always_comb | always | initial | initializer | ...
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER
);
-- A port connection: the outer Signal (in the parent's connection expression) and the port's
-- internal Signal in the child Instance.
CREATE TABLE port_edges (
  outer_id INTEGER NOT NULL REFERENCES signals(id),
  inner_id INTEGER NOT NULL REFERENCES signals(id),
  dir TEXT NOT NULL,           -- in | out | inout | ref
  file INTEGER REFERENCES files(id), line INTEGER, col INTEGER
);
CREATE INDEX sites_signal ON sites(signal_id);
CREATE INDEX port_edges_outer ON port_edges(outer_id);
CREATE INDEX port_edges_inner ON port_edges(inner_id);
CREATE INDEX scopes_parent ON scopes(parent_id);
CREATE INDEX signals_scope ON signals(scope_id);
