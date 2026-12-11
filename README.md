# muzio — a SystemVerilog RTL and waveform debugger

[![CI](https://github.com/jychenjason/muzio/actions/workflows/ci.yml/badge.svg)](https://github.com/jychenjason/muzio/actions/workflows/ci.yml)

`muzio` opens a SystemVerilog design and the waveform its simulation wrote, and links the two:

- the design hierarchy with a **Virtual Top** above all Tops and packages
- source code with the current value of each signal printed next to it
- **Trace Driver** / **Trace Load** through ports, interfaces and virtual interfaces
- **Active Driver**: which assignment gave a signal its value at the Cursor
- a waveform viewer for **VCD** and **FST**, linked to the source both ways: drag a signal from
  the source, the Signals list or the hierarchy onto the waveform, or drag a waveform row onto
  the source to jump to its declaration

It reads waveforms; it does not simulate. FSDB is not read: convert it with `fsdb2vcd`
([ADR 0002](docs/adr/0002-viewer-not-simulator-no-fsdb.md)). The words used here (Binding,
Unbound, Session, Marker…) are defined in [GLOSSARY.md](GLOSSARY.md).

## Install

Download the `.deb` or the `.tar.gz` from [Releases](https://github.com/jychenjason/muzio/releases)
(Ubuntu 24.04 or newer, Linux Mint 22, x86_64), then see **Packages** below; or build it.

## Build

Linux, with:

| Needed | Tested with |
|---|---|
| Rust (stable) | 1.100 |
| C++20 compiler, CMake ≥ 3.20 | GCC 13.3, CMake 3.28 |
| SQLite 3 headers | `libsqlite3-dev` |
| WebKitGTK 4.1 (for Tauri) | `libwebkit2gtk-4.1-dev` |

```sh
# 1. The indexer (C++; fetches slang v12.2 on first configure)
cmake -S indexer -B build/indexer -DCMAKE_BUILD_TYPE=Release
cmake --build build/indexer -j

# 2. The app
cd app/src-tauri && cargo build --release      # → target/release/muzio
```

**Packages.** `scripts/package.sh` builds both for release and writes to `dist/`:

- `muzio-<version>-linux-x86_64.tar.gz`: install for yourself, **without root**:

  ```sh
  tar xzf muzio-0.11.1-linux-x86_64.tar.gz && cd muzio-0.11.1-linux-x86_64
  ./install.sh                  # asks for the directory (Enter: ~/.local), shows where files go, asks to confirm
  ./install.sh ~/tools/muzio       # the directory given; still confirms
  ./install.sh -y [DIR]         # no questions (scripts): DIR, else ~/.local
  ./install.sh --uninstall [DIR]
  ```

  Files go to `DIR/bin` (`muzio`, `muzio-index`) and `DIR/share` (desktop entry, icon, README). It
  says so if `DIR/bin` is not in `PATH`, if the desktop menu will not see the entry, or if a
  system library is missing (WebKitGTK 4.1 and SQLite must be installed on the machine; on
  Ubuntu desktops they usually are).
- `muzio_<version>_amd64.deb`: for the whole machine, with root:
  `sudo apt install ./dist/muzio_0.11.1_amd64.deb`.

The app looks for the indexer in this order: `$MUZIO_INDEX`, `muzio-index` next to the `muzio`
executable, then `build/indexer/muzio-index` of the source tree it was built from.

## Run

From the directory your filelist's paths are relative to:

```sh
muzio -f run.f -top tb_top -wave sim.fst
```

| Option | |
|---|---|
| `-f <filelist>` | the design's files, `+incdir+`, `+define+` (as for a simulator) |
| `-top <module>` | the Top to elaborate (also `--top`) |
| `-wave <file>` | VCD or FST (also `--wave`, `-ssf`); optional: see **Load wave…** below |
| `-vtop <map>` | Scope Binding Rules, one `wave_scope design_scope` per line (`#` comments) |
| `-rc <file>` | the waveform's signals to restore, as saved by **File ▸ Save signals…** (also `-sswr`) |
| `-session <x.muzio>` | reopen a saved Session (design, waveform, rows, cursor, view) |
| `--help` | print how to use the command line, and exit (also `-h`) |
| `--version` | print the version (also in the window title and **Help ▸ About muzio…**, with the build time and commit) |

With no options, **File ▸ Open…** asks for the same things. The first open of a design runs the
indexer and caches its Design Database in `~/.cache/muzio/`; later opens of the same filelist and
Top reuse it until a source file changes (the app then marks the design **Stale** and offers to
re-index).

**RTL first, waveform later.** Leave out `-wave` (or the Open dialog's Waveform File) to browse
the design alone; rows added show `(no data)`. **File ▸ Load wave…** then loads a VCD or
FST into the open design without indexing it again: the rows shown are read from it, aliases set
by hand are kept, and **Reload wave and RTL** and the reload when the file changes on disk apply to it.
Loading another file the same way switches to it.

**Open in editor** (the source pane's title) opens the file at the line shown; the **▾** beside it
chooses the editor: one of those installed, or **Other…**, a command with `{file}` and `{line}`
(kept in `muzio.rc`). With none chosen: `MUZIO_EDITOR`, a command of the same form, else the first
editor installed.

## Use

**Menu bar.** **File**: Open… (Ctrl+O), Load wave…, Reload wave and RTL, Save signals…, Restore signals…, Save session… (Ctrl+S), Exit
(Ctrl+Q; asks first, as the window's close button does).
**Edit**: Undo, Redo, Find in source (Ctrl+F), Go to line (Ctrl+G). **View**: Source values, the
three syncs (below), Source only (Ctrl+J), the Messages or Waveform tab. A check marks what is shown: the tab, and
Find or Go to line while its box is open. **Tools**: Scope bindings…, Settings…. **Help**: About muzio… (logo, version, build time,
commit, platform, Tauri, WebKit and slang versions; **Copy** for a bug report). The
**Radix** stays on the bar beside them. What is open (filelist, Top, the Waveform File in full, the directory) is written to
Messages when it opens or a waveform is loaded.

**Hierarchy and source**
- Click an Instance to see its source and its Signals; double-click to expand it.
- The Signals pane lists the kinds chosen in its title's menu: **All**, or any of **Input**,
  **Output**, **Inout** (with `ref`), **Internal** (not a port) and **Parameter**; **Ports** and
  **Internal** pick those groups. The box under the title filters names: plain text matches
  anywhere, `*` and `?` match the whole name (`r*`, `*_q`); Esc clears it. The title shows how
  many are listed, e.g. `4/7`.
- Values at the Cursor are printed next to each signal in the source (**Cursor sync**).
- Values, in the source and the waveform alike, read as Verilog numbers in the **Radix** chosen:
  `'h1f` (no leading zeros), `'d31`, `'sd-` as `-'sd1`, `'b00011111` (every bit); a 1-bit
  value is its bit (`0`, `1`, `x`, `z`); enum values and aliases show their names. Parameters too.
- **View ▸ Selection sync**: a signal selected in the source or Signals list is selected in the
  waveform, and the other way round. **Scope sync**: selecting an Instance shows its source.

**Finding and moving around**
- **An Instance clicked in the hierarchy** (or found by name): its Signals are listed, and the
  source shows its parent's Module at the line where it is instantiated, with the parent's
  values. Double-click its name there for its own Module. A Top, a generate
  or begin-end block (`unnamedblk1`), a function and a task show their own source.
- **Instances made by a macro** (`` `U3D_DUT(a, clk_a, …) `` expanding to an instantiation) are
  shown at the line where the macro is used, not inside its definition. A **+** beside that line
  number shows, under it, what the macro expands to, with the arguments put in (its names are
  links and show values, as in the source); **−** folds it again.
- **Find in the design**: the box in the Hierarchy title, Enter. It finds Instances, generate
  blocks, packages and Signals of the whole design by name: plain text anywhere in the name, `*`
  and `?` for the whole name, and with a dot the path (`u_dut.r*`). The results are listed in
  **Messages**: click an Instance to select it, a Signal to go to its declaration (double-click
  adds it to the waveform). A single result is gone to at once.
- **Find in the source**: **Ctrl+F** (the text selected in the source, if any, is filled in);
  Enter / Shift+Enter for the next and previous match, **Aa** for case, **word** for whole
  words, Esc to close. The values printed in the source are not searched.
- **Go to a line**: **Ctrl+G** opens a box for the line number (the text being found stays in
  the find box), or type `:123` in the find box.
- **Back and forward** (**◀ ▶** in the source's title, Alt+← / Alt+→, or a mouse's side buttons):
  through the places the source showed, while tracing or otherwise.
- **Source only** (Ctrl+J, **View ▸ Source only**, or **▾** at the bottom pane's right) hides
  Messages and the Waveform for now; the same again, or the button on the status line (which
  counts what came meanwhile), brings them back.
- **Included files**: a click on the file name of an `` `include "…" `` shows that file, its names
  still those of the Instance.
- **Conditional code**: text that `` `ifdef ``, `` `ifndef ``, `` `elsif `` and `` `else `` leave out (nested too)
  is dark and has no links. In a file included several times, text is left out only if it was each time.
- **Module names** in the source (blue, dotted underline): a double-click goes to where that
  Module is instantiated; if it is instantiated in more than one place, the places are listed in
  **Messages** to choose from and the first is shown. **Instance names** (green): a
  double-click goes to the definition of the Instance's Module (into the Instance; a generate
  loop's several are listed and the first is opened).

**Messages** (the tab shown at start; adding signals brings up the waveform)
- The bottom pane's first tab, before **Waveform**: the status line's messages, errors, and the
  lists the commands above produce, with the time of each. Click an entry's line to go there.
  The tab shows how many results and warnings came while it was hidden. **status messages** off
  keeps only those; **Clear** empties it.

**Tracing**
- Select a signal and press **D** (Trace Driver) or **L** (Trace Load), or right-click it.
- The hit list shows each Final Driver or load with the Port Crossings on the way; writes and
  reads through a virtual interface are marked *virtual if* and open the class code that does
  them.
- **Active Driver**: press **A** (or right-click, or double-click a waveform row at a time). The
  Cursor goes to the signal's last change at or before that time, and muzio reads each driver's
  right-hand side from the source and works it out from the waveform's values (just before the
  change for procedural code, at the change for `assign` and `always_comb`). The driver that
  gives the new value is opened; when several do, or none can be worked out, they are listed in
  **Messages** as ✔ gives it, ? can't tell, ✘ other value. It handles literals, enum names,
  signals (with struct fields, array elements and bit selects), `~` `!`, and one kind of `+ -`
  or `& | ^`; conditions are not checked, so a reset branch that gives the same value is listed
  too.

**Waveform**

| | |
|---|---|
| add a signal | drag it from the source or Signals list, or double-click it |
| add an Instance's signals | drag the Instance from the hierarchy |
| elements of a large array | add the array: it asks for an index or a range `a:b` (arrays of more than 4096 elements) |
| jump to the declaration | drag a row onto the source, or double-click a single-bit one |
| Cursor | click; with **Snap to changes** on, a click on a signal's row puts it on that signal's nearest change in view |
| zoom to a span | drag across the waves (left button); the Cursor stays |
| Marker | **M** (at the Cursor) or Shift-click; named M1, M2… in time order on the ruler, with the time between neighbours; the readout gives the Cursor's time from the nearest |
| remove Markers | right-click the ruler: one near the pointer, or all |
| copy | Ctrl+C: the selected rows as `path = value` at the Cursor; a row's right-click menu copies its value or name, the ruler's the Cursor time |
| find a row | type part of its path, or `*` `?` wildcards, in **find row**: Enter for the next, Shift+Enter the previous |
| undo | Ctrl+Z or **↶** (adding, removing, moving and grouping rows, Marker changes); redo Ctrl+Y, Ctrl+Shift+Z or **↷** |
| zoom | Ctrl + wheel, **+** / **−**, **Fit** |
| pan | Shift + wheel |
| previous / next change | ← / →, or **◀ edge** / **edge ▶** |
| find a value | type it in **find value** (in the current radix, with or without its base: `15`, `'h15`, `8'h15`), Enter |
| cancel a long search | Esc or **Cancel** |
| select rows | click; Ctrl+click adds or takes away one, Shift+click the rows from the last one clicked |
| remove rows | select, Delete (of several rows of one signal, only those selected) |
| names without their hierarchy | **hierarchy** off beside **Signal**, or **H**; rows drag and go to their declaration as before |
| the start of a long name (names end at the right) | the scroll bar under the names column, or Shift + wheel over it |
| move rows | drag them up or down within the names column (a line shows where they go); the selected rows go together. Dragged out of the column onto the source, a row goes to its declaration |
| groups of rows | select rows, **G** (or right-click, **Group rows…**), name it: see below |
| other times when zoomed in | the scroll bar under the waves (shown unless at **Fit**): drag its thumb, click beside it for a page, or turn the wheel on it; Shift+wheel on the waves |
| the bits or elements of a vector or array, struct fields | double-click the row, or click its ▸: one dimension opens (`sig[3:0]` to `sig[0]` … `sig[3]`), and each of them in turn. An array without data of its own is added open |
| names for values (Alias) | right-click a row, **Alias…**: see below |
| draw time readout | Ctrl+Shift+F |

Reading a large file happens in the background: a row being read shows `loading NN%` and the
rest of the app keeps working.

**Reload.** **File ▸ Reload wave and RTL** reads the Waveform File again and, if a source file or
filelist changed, indexes the design again; the rows, groups, hierarchy and source stay as they
were (the steps to undo do not). A signal no longer in the design loses its row. If the RTL
cannot be indexed, the design there was stays.

**Waveform File changes.** When the simulation rewrites the file, `muzio` reloads it, and the RTL if that changed, once the file
stops changing (checked every 2 s). A view that showed the whole file grows with it. A file
that cannot be read yet (an FST still being written) keeps the old data on screen.

**Scope Binding Rules.** Waveform variables are matched to design signals by path. A
simulator's extra root scope (e.g. Verilator's `TOP.`) is detected on its own. For anything
else, such as a block-level waveform shown under its Instance in the full design, add a rule in
**Tools ▸ Scope bindings…**: the dialog lists the waveform's top scopes, and both fields complete names.
Signals without data are shown in italics as **Unbound**.

**Layout, fonts and source values.** Every pane border can be dragged (double-click one to
reset it). Each pane keeps a smallest size: the left column 180 px (the source and waveform
beside it 360 px), the hierarchy and the Signals list 60 px each, the source 140 px, the
waveform 140 px, the waveform's name column 100 px and value column 60 px (its waves 200 px),
the trace list 70 px (the source above it 100 px). **View ▸ Source values** turns the values
printed in the source on and off. **Tools ▸ Settings…** sets the font and size of the hierarchy, the
Signals list and the source, and shows the version.

These settings are kept per working directory, in its `muzio.rc`, written when you change one
and read when a design from that directory is opened.

```ini
# one `key = value` per line; muzio keeps your comments and any keys it does not know
layout.left_width = 400          # px; also layout.hierarchy_height, layout.wave_height,
                                 # layout.trace_height, layout.wave_names_width, layout.wave_values_width
font.source = Ubuntu Mono        # also font.hierarchy, font.signals
font.source.size = 15
source.values = off              # on (default) | off
signals.show = input,output      # all (default), or some of input, output, inout, internal, parameter
wave.hierarchy = off             # on (default) | off: signal names in the waveform with their path
editor = gvim +{line} {file}     # for Open in editor
wave.snap = on                   # off (default) | on: Snap to changes
```

A key left out means the default; removing every key removes the file.

**Alias.** A row can show names instead of numbers, in the waves, the value column, the source
and **find value**. An enum shows its names already. An FSM kept in parameters gets its state
names without asking: when its `case` statements list parameters of two values, or parameters
of three values are assigned to it (followed through ports and plain copies like
`assign st_o = st;`). **Alias…** on a row's right-click menu edits the names, one `value name`
per line (decimal, `0x1f`, `2'b01`, `'h1f`); **From source** offers the parameters assigned to it
or listed by its `case` statements, **Load file…** / **Save file…** read and write alias files in
the same form (`#` and `//` comments). It applies to the selected rows when the row is one of
them. An empty list shows numbers. Names set this way are saved with the session.

**Groups.** Rows can be gathered under a named group, shown as a header with its rows indented
below it; its ▾ folds it to the header. A click on the header selects its rows, a double-click
renames it, its right-click menu renames, folds, ungroups (the rows stay) or removes it with its
rows. Rows dragged onto the middle of a header go into that group, at its end; dropped between
rows they join the group there, and dropped below all rows they leave it. Dragging a header moves
the whole group. **Remove from group** on a row's menu takes it out, below the group. A group with
no rows left goes away. Groups, their names and which are folded are kept in the Session.

**Signal lists.** **File ▸ Save signals…** writes the waveform's rows and groups to an `.rc` file;
**Restore signals…** (or `muzio -rc <file>`) shows them again in place of the ones shown, with any
Waveform File: signals it does not have are left out and listed in **Messages**. It is text: `addSignal
<path>` lines, with `addGroup <name>` … `endGroup` around a group's.

**Sessions.** **File ▸ Save session…** (Ctrl+S) writes the open design, waveform, rules, rows and their groups, Cursor, Markers
and view to a `.muzio` file; reopen it with `muzio -session x.muzio`.

## Performance

Measured on a 962 MB FST (ibex, 45 M cycles, 6299 signals):

| | |
|---|---|
| open and bind | 0.45 s |
| source values at the Cursor | 40 ms (worst 70 ms) |
| one busy signal, whole file in view | 0.4 s, in the background |
| same, zoomed in | 4 ms |
| 200 / 2000 signals, whole file in view | 0.26–0.4 s / 1.9 s, in the background (was 0.5–1 s / 6.5 s) |
| the ibex core dragged in (814 rows, 1 G value changes), whole file in view | drawn 0.8–1 s later (was 2.5–3 s) |
| next edge (previous edge far back) | 3 ms (0.25 s) |
| a value that never occurs | 0.5 s, in the background |
| memory | 0.7 GB |

An FST is read only for the signals shown, on up to 16 threads: a view of much of the file is cut
into stretches of time, each read for all of its rows, so a busy clock does not hold one thread
up; a zoomed-in view shares the rows among the threads instead. 200 core signals of ibex hold
420 M value changes;
the whole-file view keeps one value per pixel, plus a mark where a signal changes several times
within the pixel. Only the values the picture keeps are decoded (the first and last change of each
pixel); the others are stepped over. The rows list makes only the rows scrolled into view, so a
Cursor click is as quick with a thousand rows as with ten. A 425 MB VCD of the same design opens in 0.3 s; VCD signals are read whole when first shown.

## Layout

| | |
|---|---|
| `indexer/` | `muzio-index`: elaborates the design with [slang](https://github.com/MikePopoloski/slang) and writes the Design Database (SQLite) |
| `crates/muzio-core/` | Design Database access, Binding, tracing, Waveform File reading, the Session |
| `app/src-tauri/` | the desktop app (Tauri): commands and background jobs |
| `app/ui/` | the user interface (HTML, canvas, no framework) |
| `third_party/fst-reader/` | fst-reader 0.17.1 with one fix: a read from a time inside the file also gets the values in effect at that time |
| `golden/` | designs and simulations the tests run on |
| `packaging/` | install script, desktop entry, and `icon-source.jpeg`, the artwork `app/src-tauri/icons/*.png` are cut from |
| `docs/adr/` | why things are the way they are |

## Test

```sh
cargo test --release -p muzio-core
```

The tests need the indexer built (step 1 above). The golden designs' waveforms are in the
repo; after changing a golden design, simulate it again with Verilator from the
`ghcr.io/vibeic/vibeic-eda` image (Docker):

```sh
golden/basic/sim.sh; golden/arrays/sim.sh; golden/locals/sim.sh; golden/alias/sim.sh
golden/ibex/fetch.sh && golden/ibex/sim.sh    # optional, not in the repo: the ibex tests skip without it
```

**UI tests** run in the real app on the golden designs, driving it through DOM events
(hierarchy, source values, adding rows, Cursor, edge and value search, radix, tracing, drag and
drop both ways, large-array elements):

```sh
scripts/ui-test.sh                    # all of app/ui-tests/*.test.js
scripts/ui-test.sh app/ui-tests/basic.test.js
```

They need a display (`$DISPLAY`, or `xvfb-run` when installed); the window shows while they
run. A test file names its design in its header; `MUZIO_UI_TEST=<file>` makes `muzio` run it after
opening and exit with its result.

**CI** ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs both on every push to
`main` and on pull requests, the UI tests on Xvfb. **Releases**: push a tag `vX.Y.Z` equal to the
version in `app/src-tauri/Cargo.toml`; [`release.yml`](.github/workflows/release.yml) runs CI,
packages, and publishes the GitHub Release with both packages.

## Not done

- Waveform expressions and analog waveforms are left for a later version. Active Driver does not
  evaluate `if`/`case` conditions or function calls.

## License

Apache License 2.0: see [LICENSE](LICENSE). `third_party/fst-reader/` keeps its own license,
in its directory; slang, fetched when the indexer is configured, is under the MIT license.
