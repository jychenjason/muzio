# muzio

A debug environment for SystemVerilog designs that links an elaborated design's source and hierarchy with simulation waveforms, so a signal can be followed between code and time.

## Inputs

**Filelist**:
The compile description of a design (`.f`): source files, include directories, defines and library paths.
_Avoid_: project file, file set

**Top**:
The root module the design is elaborated from, usually the testbench top.
_Avoid_: root, main

**Waveform File**:
A recorded simulation result (VCD or FST) holding value changes over time for dumped signals.
_Avoid_: dump, trace file, wave DB

## Design

**Design Database**:
The elaborated view of a design built from a Filelist and a Top: its instances, signals and their connections.
_Avoid_: netlist, model, KDB

**Virtual Top**:
A synthetic root node that holds every Top of a design, so the hierarchy always has exactly one root.
_Avoid_: $root, super top

**Module**:
A design unit definition in source; one Module may be instantiated many times.
_Avoid_: block, cell

**Instance**:
One occurrence of a Module (or interface) in the elaborated hierarchy, identified by its Hierarchical Path.
_Avoid_: module (when meaning an occurrence), node

**Hierarchical Path**:
The dot-separated name that uniquely identifies an Instance or Signal from the Top, e.g. `tb.dut.u_fifo.wr_ptr`.
_Avoid_: full name, scope name

**Signal**:
A net or variable belonging to one specific Instance, identified by its Hierarchical Path.
_Avoid_: wire (as a general term), net (as a general term)

**Binding**:
The correspondence between a Hierarchical Path in the Design Database and the scope or signal name in a Waveform File.
_Avoid_: mapping, link

**Scope Binding Rule**:
A user-defined rule that attaches a scope of a Waveform File to an Instance of the Design Database, e.g. a block-level waveform placed under its Instance in a full-chip design.
_Avoid_: vtop mapping, prefix mapping

**Unbound**:
A Signal or Instance that exists in the Design Database but has no Binding to the Waveform File (not dumped, or names differ).
_Avoid_: missing, unmapped

## Tracing

**Trace Driver**:
Finding every source location that assigns a value to a Signal, following port connections across Instances.
_Avoid_: fan-in, backtrace

**Trace Load**:
Finding every source location that reads a Signal, following port connections across Instances.
_Avoid_: fan-out, forward trace

**Final Driver**:
An assignment or declaration initializer that writes a Signal; Trace Driver stops there. A port is never a Final Driver: a trace crosses it.
_Avoid_: source, origin

**Port Crossing**:
One step of a trace through a port connection into a parent or child Instance, kept so the path from the traced Signal to the Final Driver or load can be shown.
_Avoid_: hop, via

**Virtual Interface Access**:
A read or write of an interface Signal from class code through a `virtual` interface handle. The handle is bound to an Instance only at run time, so a trace lists the access for that Signal in every Instance of the interface, marked as possible; the class code itself is not traced further.
_Avoid_: vif driver (it may be a load), testbench driver

**Active Driver**:
The one driver of a Signal that produced its value at a given time.
_Avoid_: current driver

## Waveform

**Cursor**:
The single selected simulation time shared by every view.
_Avoid_: marker (a Marker is an extra, named time point)

**Marker**:
An extra, named time point kept alongside the Cursor, used to measure time between events.
_Avoid_: bookmark

**Alias**:
Names shown for a Signal's values instead of numbers, such as the states of an FSM kept in parameters.
_Avoid_: value map, mnemonic

**Group**:
A named set of waveform rows, shown together under a header that can be folded. A row is in at
most one group; a group with no rows left goes away.
_Avoid_: folder, bundle

**Macro Expansion**:
What a macro use that makes an Instance reads as, with its arguments put in. The Instance is
placed at the macro's use; the expansion is shown under that line on request.
_Avoid_: preprocessed text

**Stale**:
The state of a Design Database whose source files have changed since it was built.
_Avoid_: outdated, dirty

**Session**:
The saved working state of the app (loaded inputs, waveform signal list, groups, radix, Cursor and Markers) that can be restored later.
_Avoid_: rc file, workspace

**Annotation**:
A Signal's value at the Cursor, shown inline in the source view.
_Avoid_: value overlay
