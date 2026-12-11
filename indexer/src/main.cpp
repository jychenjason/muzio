// muzio-index: elaborate a SystemVerilog design with slang and write its Design Database (SQLite).
// Elaboration is best-effort: diagnostics are recorded, and whatever elaborates is indexed.
#include <algorithm>
#include <cstdio>
#include <fstream>
#include <map>
#include <optional>
#include <sqlite3.h>
#include <sstream>
#include <string>
#include <set>
#include <unordered_map>
#include <unordered_set>
#include <vector>

#include "slang/ast/ASTVisitor.h"
#include "slang/ast/Compilation.h"
#include "slang/ast/expressions/AssignmentExpressions.h"
#include "slang/ast/expressions/MiscExpressions.h"
#include "slang/ast/expressions/SelectExpressions.h"
#include "slang/ast/symbols/ValueSymbol.h"
#include "slang/ast/Symbol.h"
#include "slang/ast/symbols/BlockSymbols.h"
#include "slang/ast/symbols/CompilationUnitSymbols.h"
#include "slang/ast/symbols/InstanceSymbols.h"
#include "slang/ast/symbols/MemberSymbols.h"
#include "slang/ast/symbols/ParameterSymbols.h"
#include "slang/ast/symbols/PortSymbols.h"
#include "slang/ast/symbols/VariableSymbols.h"
#include "slang/ast/types/AllTypes.h"
#include "slang/diagnostics/DiagnosticEngine.h"
#include "slang/driver/Driver.h"
#include "slang/syntax/AllSyntax.h"
#include "slang/syntax/SyntaxPrinter.h"
#include "slang/syntax/SyntaxTree.h"
#include "slang/syntax/SyntaxVisitor.h"
#include "slang/text/SourceManager.h"

using namespace slang;
using namespace slang::ast;

static const char* kSchema =
#include "schema.inc"
    ;

namespace {

constexpr size_t kMaxArrayElements = 4096;

class Db {
public:
    explicit Db(const std::string& path) {
        std::remove(path.c_str());
        if (sqlite3_open(path.c_str(), &db) != SQLITE_OK)
            throw std::runtime_error("cannot open " + path);
        exec(kSchema);
        exec("BEGIN");
    }
    ~Db() {
        exec("COMMIT");
        sqlite3_close(db);
    }
    void exec(const char* sql) {
        char* err = nullptr;
        if (sqlite3_exec(db, sql, nullptr, nullptr, &err) != SQLITE_OK) {
            std::string msg = err ? err : "sqlite error";
            sqlite3_free(err);
            throw std::runtime_error(msg);
        }
    }

    // Runs one INSERT with the given values (nullopt = NULL) and returns the new rowid.
    using Val = std::optional<std::variant<int64_t, std::string>>;
    int64_t insert(const char* sql, std::initializer_list<Val> vals) {
        auto& stmt = stmts[sql];
        if (!stmt && sqlite3_prepare_v2(db, sql, -1, &stmt, nullptr) != SQLITE_OK)
            throw std::runtime_error(sqlite3_errmsg(db));
        int i = 1;
        for (auto& v : vals) {
            if (!v)
                sqlite3_bind_null(stmt, i);
            else if (auto n = std::get_if<int64_t>(&*v))
                sqlite3_bind_int64(stmt, i, *n);
            else {
                auto& s = std::get<std::string>(*v);
                sqlite3_bind_text(stmt, i, s.data(), (int)s.size(), SQLITE_TRANSIENT);
            }
            i++;
        }
        if (sqlite3_step(stmt) != SQLITE_DONE)
            throw std::runtime_error(sqlite3_errmsg(db));
        sqlite3_reset(stmt);
        sqlite3_clear_bindings(stmt);
        return sqlite3_last_insert_rowid(db);
    }

private:
    sqlite3* db = nullptr;
    std::unordered_map<const char*, sqlite3_stmt*> stmts;
};

std::string fnv1a(const std::string& data) {
    uint64_t h = 1469598103934665603ull;
    for (unsigned char c : data) {
        h ^= c;
        h *= 1099511628211ull;
    }
    char buf[17];
    std::snprintf(buf, sizeof buf, "%016llx", (unsigned long long)h);
    return buf;
}

// Hierarchical path as simulators dump it: package members use `.` (slang writes `pkg::x`).
std::string hierPath(const Symbol& sym) {
    auto p = sym.getHierarchicalPath();
    for (size_t i; (i = p.find("::")) != std::string::npos;)
        p.replace(i, 2, ".");
    return p;
}

// slang marks where the declared name goes with `$` (`logic[7:0]$[0:2]`); show it as a space.
std::string typeName(const Type& t) {
    auto s = t.toString();
    for (auto& c : s)
        if (c == '$') c = ' ';
    return s;
}

// The ranges a type is declared with, evaluated, through typedefs: the unpacked ones, `|`, the
// packed ones. `logic [W-1:0] m [2]` with W = 8 is "[0:1]|[7:0]"; an int is "|[31:0]", a packed
// struct its bits.
std::string dimsOf(const Type& type) {
    auto text = [](ConstantRange r) { return "[" + std::to_string(r.left) + ":" + std::to_string(r.right) + "]"; };
    std::string s;
    const Type* t = &type.getCanonicalType();
    while (t->kind == SymbolKind::FixedSizeUnpackedArrayType) {
        auto& a = t->as<FixedSizeUnpackedArrayType>();
        s += text(a.range);
        t = &a.elementType.getCanonicalType();
    }
    s += "|";
    for (;;) {
        if (t->kind == SymbolKind::PackedArrayType) {
            auto& a = t->as<PackedArrayType>();
            s += text(a.range);
            t = &a.elementType.getCanonicalType();
        }
        else if (t->kind == SymbolKind::EnumType)
            t = &t->as<EnumType>().baseType.getCanonicalType();
        else
            break;
    }
    if (t->isIntegral() && t->getBitWidth() > 1)
        s += text({(int32_t)t->getBitWidth() - 1, 0});
    return s;
}

// Last segment of a hierarchical path (`a.b.g_stage[0]` -> `g_stage[0]`), skipping dots in brackets.
std::string lastSegment(const std::string& path) {
    int depth = 0;
    for (size_t i = path.size(); i-- > 0;) {
        char c = path[i];
        if (c == ']') depth++;
        else if (c == '[') depth--;
        else if (c == '.' && depth == 0) return path.substr(i + 1);
    }
    return path;
}

const char* directionName(ArgumentDirection d) {
    switch (d) {
        case ArgumentDirection::In: return "in";
        case ArgumentDirection::Out: return "out";
        case ArgumentDirection::InOut: return "inout";
        case ArgumentDirection::Ref: return "ref";
    }
    return "inout";
}

class Indexer {
public:
    Indexer(Db& db, const SourceManager& sm) : db(db), sm(sm) {}

    void run(const RootSymbol& root) {
        int64_t vtop = db.insert("INSERT INTO scopes(parent_id,name,path,kind) VALUES(NULL,?,?,?)",
                                 {std::string("$virtual_top"), std::string(""),
                                  std::string("virtual_top")});
        for (auto inst : root.topInstances)
            visitInstance(*inst, vtop);
        // Packages after the Tops: simulators dump their parameters and variables too.
        for (auto pkg : root.getCompilation().getPackages()) {
            if (pkg->name == "std" || !pkg->location.valid())
                continue;
            int64_t id = addScope(vtop, *pkg, "package", nullptr);
            int unnamed = 0;
            visitMembers(*pkg, id, nullptr, hierPath(*pkg), unnamed);
        }
    }

    struct Loc {
        Db::Val file, line, col;
    };

    Loc loc(SourceLocation l) {
        if (!l.valid() || !l.buffer().valid())
            return {};
        auto orig = sm.getFullyOriginalLoc(l);
        auto path = sm.getFullPath(orig.buffer()).string();
        if (path.empty())
            return {};
        return {fileId(path), (int64_t)sm.getLineNumber(orig), (int64_t)sm.getColumnNumber(orig)};
    }

    Db::Val fileId(const std::string& path) {
        if (auto it = files.find(path); it != files.end())
            return it->second;
        std::ifstream in(path, std::ios::binary);
        std::stringstream ss;
        ss << in.rdbuf();
        int64_t id = db.insert("INSERT INTO files(path,hash) VALUES(?,?)", {path, fnv1a(ss.str())});
        files.emplace(path, id);
        return id;
    }

    // Every indexed Signal: by Hierarchical Path, and the slang symbol behind each declared one.
    std::unordered_map<std::string, int64_t> signalIds;
    // Paths of the Instances of each interface definition, and of every indexed scope.
    std::unordered_map<std::string, std::vector<std::string>> ifaceInstances;
    std::vector<std::pair<const ValueSymbol*, int64_t>> valueSignals;

private:
    Db& db;
    const SourceManager& sm;
    std::unordered_map<std::string, int64_t> files;
    std::unordered_map<const Type*, int64_t> types;

    const char* kindOf(const DefinitionSymbol& def) {
        switch (def.definitionKind) {
            case DefinitionKind::Interface: return "interface";
            case DefinitionKind::Program: return "program";
            default: return "module";
        }
    }

    int64_t addScope(int64_t parent, const Symbol& sym, const char* kind,
                     const DefinitionSymbol* def, Db::Val target = std::nullopt,
                     std::optional<std::string> atPath = std::nullopt) {
        auto l = loc(sym.location);
        Loc d = def ? loc(def->location) : Loc{};
        auto path = atPath ? *atPath : hierPath(sym);
        if (def && std::string_view(kind) == "interface")
            ifaceInstances[std::string(def->name)].push_back(path);
        // Entries of a generate-for array have no name of their own; use `name[index]` from the path.
        std::string name = sym.name.empty() ? lastSegment(path) : std::string(sym.name);
        return db.insert(
            "INSERT INTO scopes(parent_id,name,path,kind,def_name,def_file,def_line,file,line,col,"
            "target_path) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            {parent, name, path, std::string(kind),
             def ? Db::Val(std::string(def->name)) : std::nullopt, d.file, d.line, l.file, l.line,
             l.col, target});
    }

    // An Instance made by a macro: where the macro is used (not inside its definition), and the
    // instantiation as expanded.
    void addMacroExpansion(int64_t id, const InstanceSymbol& inst) {
        auto use = sm.getFullyExpandedLoc(inst.location);
        auto l = loc(use);
        db.insert("UPDATE scopes SET file=?, line=?, col=? WHERE id=?", {l.file, l.line, l.col, id});
        // The outermost macro: step out of nested expansions.
        auto at = inst.location;
        std::string macro;
        while (sm.isMacroLoc(at)) {
            if (!sm.isMacroArgLoc(at))
                macro = std::string(sm.getMacroName(at));
            at = sm.getExpansionLoc(at);
        }
        auto syntax = inst.getSyntax();
        if (!syntax)
            return;
        // The whole statement: the Module, its parameters and this Instance (with the others it lists).
        auto node = syntax->parent ? syntax->parent : syntax;
        auto text = slang::syntax::SyntaxPrinter(sm).setIncludeAllLocations(true).setIncludeComments(false).print(*node).str();
        db.insert("INSERT INTO macro_expansions(scope_id,macro,text) VALUES(?,?,?)", {id, Db::Val(macro), Db::Val(text)});
    }

    void visitInstance(const InstanceSymbol& inst, int64_t parent) {
        auto& def = inst.getDefinition();
        int64_t id = addScope(parent, inst, kindOf(def), &def);
        if (sm.isMacroLoc(inst.location))
            addMacroExpansion(id, inst);
        int unnamed = 0;
        visitMembers(inst.body, id, &inst.body, hierPath(inst), unnamed);
    }

    // Static variables declared directly in a procedural scope (a begin-end block or a function).
    static std::vector<const VariableSymbol*> staticLocals(const Scope& scope, const Symbol* skip) {
        std::vector<const VariableSymbol*> out;
        for (auto& m : scope.members())
            if (m.kind == SymbolKind::Variable && &m != skip &&
                m.as<VariableSymbol>().lifetime == VariableLifetime::Static)
                out.push_back(&m.as<VariableSymbol>());
        return out;
    }

    // `unnamed` numbers the unnamed blocks of one module that declare variables, depth first in
    // source order: `unnamedblk1`, `unnamedblk2`... as Verilator names them in Waveform Files
    // (SystemVerilog gives them no name).
    void visitMembers(const Scope& scope, int64_t scopeId, const InstanceBodySymbol* body,
                      const std::string& scopePath, int& unnamed) {
        std::unordered_map<const Symbol*, const char*> portDirs;
        if (body) {
            for (auto port : body->getPortList()) {
                if (port->kind == SymbolKind::Port) {
                    auto& p = port->as<PortSymbol>();
                    if (p.internalSymbol)
                        portDirs[p.internalSymbol] = directionName(p.direction);
                }
            }
        }

        for (auto& m : scope.members()) {
            switch (m.kind) {
                case SymbolKind::Instance:
                    visitInstance(m.as<InstanceSymbol>(), scopeId);
                    break;
                case SymbolKind::InstanceArray:
                    for (auto el : m.as<InstanceArraySymbol>().elements)
                        if (el->kind == SymbolKind::Instance)
                            visitInstance(el->as<InstanceSymbol>(), scopeId);
                    break;
                case SymbolKind::GenerateBlock:
                    visitGenerate(m.as<GenerateBlockSymbol>(), scopeId);
                    break;
                case SymbolKind::GenerateBlockArray:
                    for (auto& entry : m.as<GenerateBlockArraySymbol>().members())
                        if (entry.kind == SymbolKind::GenerateBlock)
                            visitGenerate(entry.as<GenerateBlockSymbol>(), scopeId);
                    break;
                case SymbolKind::InterfacePort: {
                    auto& ip = m.as<InterfacePortSymbol>();
                    auto conn = ip.getConnection().first;
                    addScope(scopeId, ip, "interface_port", ip.interfaceDef,
                             conn ? Db::Val(hierPath(*conn)) : std::nullopt);
                    break;
                }
                case SymbolKind::Net:
                case SymbolKind::Variable: {
                    auto& v = m.as<ValueSymbol>();
                    auto it = portDirs.find(&m);
                    addSignal(scopeId, v, m.kind == SymbolKind::Net ? "net" : "variable",
                              it == portDirs.end() ? nullptr : it->second);
                    break;
                }
                case SymbolKind::Parameter: {
                    int64_t sid = addSignal(scopeId, m.as<ValueSymbol>(), "parameter", nullptr);
                    // Its value, when it is a known integer: names for the values of a signal
                    // (FSM states kept in localparams) come from these.
                    auto& cv = m.as<ParameterSymbol>().getValue();
                    if (cv.isInteger() && !cv.integer().hasUnknown()) {
                        if (auto n = cv.integer().as<uint64_t>())
                            db.insert("INSERT OR REPLACE INTO param_values(signal_id,value) VALUES(?,?)",
                                      {sid, std::to_string(*n)});
                    }
                    break;
                }
                case SymbolKind::Subroutine: {
                    // A function's or task's static locals (not its arguments or return value).
                    auto& sub = m.as<SubroutineSymbol>();
                    auto vars = staticLocals(sub, sub.returnValVar);
                    if (vars.empty())
                        break;
                    auto path = scopePath + "." + std::string(sub.name);
                    int64_t id = addScope(scopeId, sub,
                                          sub.subroutineKind == SubroutineKind::Task ? "task" : "function",
                                          nullptr, std::nullopt, path);
                    for (auto v : vars)
                        addSignal(id, *v, "variable", nullptr, path + "." + std::string(v->name));
                    break;
                }
                case SymbolKind::StatementBlock: {
                    auto& sb = m.as<StatementBlockSymbol>();
                    bool own = !staticLocals(sb, nullptr).empty();
                    if (sb.name.empty() && !own) {
                        // A block without declarations is no scope in the waveform: what it holds
                        // belongs to the scope around it.
                        visitMembers(sb, scopeId, nullptr, scopePath, unnamed);
                        break;
                    }
                    std::string name = sb.name.empty() ? "unnamedblk" + std::to_string(++unnamed)
                                                       : std::string(sb.name);
                    auto path = scopePath + "." + name;
                    int64_t id = db.insert(
                        "INSERT INTO scopes(parent_id,name,path,kind,file,line,col) VALUES(?,?,?,?,?,?,?)",
                        {scopeId, name, path, std::string("block"), loc(sb.location).file,
                         loc(sb.location).line, loc(sb.location).col});
                    for (auto v : staticLocals(sb, nullptr))
                        addSignal(id, *v, "variable", nullptr, path + "." + std::string(v->name));
                    visitMembers(sb, id, nullptr, path, unnamed);
                    break;
                }
                default:
                    break;
            }
        }
    }

    void visitGenerate(const GenerateBlockSymbol& gb, int64_t parent) {
        if (gb.isUninstantiated)
            return;
        int64_t id = addScope(parent, gb, "generate", nullptr);
        int unnamed = 0;
        visitMembers(gb, id, nullptr, hierPath(gb), unnamed);
    }

    int64_t addSignal(int64_t scopeId, const ValueSymbol& v, const char* kind, const char* dir,
                   std::optional<std::string> atPath = std::nullopt) {
        auto& type = v.getType();
        auto l = loc(v.location);
        auto path = atPath ? *atPath : hierPath(v);
        int64_t sid = insertSignal(scopeId, std::nullopt, std::string(v.name), path, kind, dir,
                                   type, l);
        valueSignals.emplace_back(&v, sid);

        size_t budget = kMaxArrayElements;
        expand(scopeId, sid, std::string(v.name), path, kind, dir, type, l, budget);
        return sid;
    }

    // Child rows for what simulators dump piecewise: unpacked array elements (every dimension),
    // struct fields, and elements of multi-dimensional packed arrays. `budget` caps the rows.
    void expand(int64_t scopeId, int64_t parent, const std::string& name, const std::string& path,
                const char* kind, const char* dir, const Type& type, const Loc& l, size_t& budget) {
        auto& ct = type.getCanonicalType();
        auto child = [&](const std::string& suffix, const Type& t) {
            if (budget == 0)
                return;
            budget--;
            int64_t id = insertSignal(scopeId, parent, name + suffix, path + suffix, kind, dir, t, l);
            expand(scopeId, id, name + suffix, path + suffix, kind, dir, t, l, budget);
        };
        auto elements = [&](ConstantRange r, const Type& el) {
            if (r.width() > budget) {
                // Too many to list: the range, from which elements are made when asked for.
                db.insert("INSERT OR IGNORE INTO lazy_arrays(signal_id,lo,hi,elem_type,elem_width,elem_type_id) "
                          "VALUES(?,?,?,?,?,?)",
                          {parent, (int64_t)r.lower(), (int64_t)r.upper(), typeName(el),
                           (int64_t)el.getBitWidth(), typeId(el)});
                return;
            }
            for (int32_t i = r.lower(); i <= r.upper(); i++)
                child("[" + std::to_string(i) + "]", el);
        };
        if (ct.kind == SymbolKind::FixedSizeUnpackedArrayType) {
            auto& arr = ct.as<FixedSizeUnpackedArrayType>();
            elements(arr.range, arr.elementType);
        }
        else if (ct.kind == SymbolKind::PackedArrayType) {
            // Only arrays of composites (vectors, structs) are dumped per element; a plain
            // vector `logic [7:0]` is one variable.
            auto& arr = ct.as<PackedArrayType>();
            if (!arr.elementType.getCanonicalType().isScalar())
                elements(arr.range, arr.elementType);
        }
        else if (ct.kind == SymbolKind::PackedStructType || ct.kind == SymbolKind::UnpackedStructType) {
            for (auto& field : ct.as<Scope>().membersOfType<FieldSymbol>())
                child("." + std::string(field.name), field.getType());
        }
    }

    int64_t insertSignal(int64_t scopeId, Db::Val parent, std::string name, std::string path,
                         const char* kind, const char* dir, const Type& type, const Loc& l) {
        if (auto it = signalIds.find(path); it != signalIds.end())
            return it->second;
        auto key = path;
        int64_t id = db.insert(
            "INSERT OR IGNORE INTO signals(scope_id,parent_signal_id,name,path,kind,direction,type,"
            "width,type_id,file,line,col,dims) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
            {scopeId, parent, std::move(name), std::move(path), std::string(kind),
             dir ? Db::Val(std::string(dir)) : std::nullopt, typeName(type),
             (int64_t)type.getBitWidth(), typeId(type), l.file, l.line, l.col, dimsOf(type)});
        signalIds.emplace(std::move(key), id);
        return id;
    }

    // Registers enum and packed struct types so the waveform can show names and fields.
    Db::Val typeId(const Type& t) {
        auto& ct = t.getCanonicalType();
        if (!ct.isEnum() && ct.kind != SymbolKind::PackedStructType)
            return std::nullopt;
        if (auto it = types.find(&ct); it != types.end())
            return it->second;

        int64_t id = db.insert("INSERT INTO types(kind,name) VALUES(?,?)",
                               {std::string(ct.isEnum() ? "enum" : "struct"), t.toString()});
        types.emplace(&ct, id);

        int64_t ord = 0;
        if (ct.isEnum()) {
            for (auto& ev : ct.as<EnumType>().values()) {
                auto& cv = ev.getValue();
                std::string val;
                if (cv.isInteger()) {
                    if (auto n = cv.integer().as<uint64_t>())
                        val = std::to_string(*n);
                }
                db.insert("INSERT INTO type_members(type_id,ord,name,value) VALUES(?,?,?,?)",
                          {id, ord++, std::string(ev.name), val});
            }
        }
        else {
            for (auto& field : ct.as<PackedStructType>().membersOfType<FieldSymbol>()) {
                auto& ft = field.getType();
                db.insert("INSERT INTO type_members(type_id,ord,name,lsb,width,member_type_id) "
                          "VALUES(?,?,?,?,?,?)",
                          {id, ord++, std::string(field.name), (int64_t)field.bitOffset,
                           (int64_t)ft.getBitWidth(), typeId(ft)});
            }
        }
        return id;
    }
};


// ---------------------------------------------------------------------------------------------
// Trace data: where each Signal is driven or read (sites), and how ports connect Signals across
// Instances (port edges). The app follows port edges to reach the final drivers / loads.
// ---------------------------------------------------------------------------------------------
// A source position as (buffer, offset), to match references against drivers and connections.
using Pos = std::pair<uint32_t, size_t>;
Pos posOf(SourceLocation l) { return {l.buffer().getId(), l.offset()}; }

const char* procKind(ProceduralBlockKind k) {
    switch (k) {
        case ProceduralBlockKind::Initial: return "initial";
        case ProceduralBlockKind::Final: return "final";
        case ProceduralBlockKind::Always: return "always";
        case ProceduralBlockKind::AlwaysComb: return "always_comb";
        case ProceduralBlockKind::AlwaysLatch: return "always_latch";
        case ProceduralBlockKind::AlwaysFF: return "always_ff";
    }
    return "always";
}

// The Signal a value reference names, seen through modport ports.
const ValueSymbol* resolveValue(const Symbol* sym) {
    while (sym && sym->kind == SymbolKind::ModportPort)
        sym = sym->as<ModportPortSymbol>().internalSymbol;
    return sym && ValueSymbol::isKind(sym->kind) ? &sym->as<ValueSymbol>() : nullptr;
}

class TraceIndexer {
public:
    TraceIndexer(Db& db, Indexer& idx) : db(db), idx(idx) {}

    // Every assignment's left-hand side is a drive site (slang's DriverTracker merges the
    // assignments of one procedure and tracks cached instance bodies once, which a trace
    // that lists each assignment of each Instance cannot use).
    void run(const RootSymbol& root) {
        Visitor v(*this);
        for (auto inst : root.topInstances)
            inst->visit(v);
        // Classes in packages hold most Virtual Interface accesses of a class-based testbench.
        for (auto pkg : root.getCompilation().getPackages())
            if (pkg->name != "std")
                pkg->visit(v);
        resolveVirtual();
    }

private:
    Db& db;
    Indexer& idx;
    std::set<Pos> lhs;                         // positions of references that are assigned
    std::vector<std::pair<Pos, size_t>> conns; // port connection expressions: start, end offset
    std::set<std::tuple<int64_t, std::string, Pos>> seen;

    // An access through a Virtual Interface: the interface definition, the member path inside
    // it (`valid`, `cb.data` read as `data`), drive or load, and where.
    struct VirtualAccess {
        std::string def, member;
        const char* role;
        SourceLocation at;
    };
    std::vector<VirtualAccess> virtualAccesses;

    // The Instance a handle points to is chosen at run time: an access is a possible one for
    // the member of every Instance of the interface.
    void resolveVirtual() {
        for (auto& a : virtualAccesses) {
            auto it = idx.ifaceInstances.find(a.def);
            if (it == idx.ifaceInstances.end())
                continue;
            for (auto& inst : it->second)
                if (auto s = idx.signalIds.find(inst + "." + a.member); s != idx.signalIds.end())
                    site(s->second, a.role, "vif", a.at);
        }
    }

    // Member path, below `iface`, of the signal a clocking block variable is bound to.
    static std::string clockVarSignal(const ClockVarSymbol& cv, const InstanceSymbol& iface) {
        const Expression* e = cv.getInitializer();
        while (e) {
            if (e->kind == ExpressionKind::ElementSelect)
                e = &e->as<ElementSelectExpression>().value();
            else if (e->kind == ExpressionKind::RangeSelect)
                e = &e->as<RangeSelectExpression>().value();
            else
                break;
        }
        if (e && (e->kind == ExpressionKind::NamedValue || e->kind == ExpressionKind::HierarchicalValue)) {
            auto full = hierPath(e->as<ValueExpressionBase>().symbol);
            auto base = hierPath(iface) + ".";
            if (full.rfind(base, 0) == 0)
                return full.substr(base.size());
        }
        return std::string(cv.name);
    }

    // `vif.x`, `vif.cb.x`: a member access whose base is a Virtual Interface handle (slang binds
    // `x` in a stand-in Instance of the handle's interface, which is not in the hierarchy).
    bool virtualMember(const MemberAccessExpression& e, const char* role) {
        std::vector<const Symbol*> chain;
        const Expression* x = &e;
        while (x->kind == ExpressionKind::MemberAccess) {
            auto& m = x->as<MemberAccessExpression>();
            chain.push_back(&m.member);
            x = &m.value();
        }
        auto& type = x->type->getCanonicalType();
        if (type.kind != SymbolKind::VirtualInterfaceType)
            return false;
        auto& vit = type.as<VirtualInterfaceType>();
        std::string member;
        if (chain.front()->kind == SymbolKind::ClockVar) {
            // A clocking block variable stands for the signal it is bound to: its own name
            // (`output x`) or the one in its expression (`output x = other`, `= other[3:0]`).
            member = clockVarSignal(chain.front()->as<ClockVarSymbol>(), vit.iface);
        }
        else {
            for (auto it = chain.rbegin(); it != chain.rend(); ++it)
                member += (member.empty() ? "" : ".") + std::string((*it)->name);
        }
        lhs.insert(posOf(e.sourceRange.start()));
        virtualAccesses.push_back({std::string(vit.iface.getDefinition().name), member, role,
                                   e.sourceRange.start()});
        return true;
    }


    void site(int64_t sig, const char* role, const char* kind, SourceLocation at) {
        if (!seen.emplace(sig, role, posOf(at)).second)
            return;
        auto l = idx.loc(at);
        db.insert("INSERT INTO sites(signal_id,role,kind,file,line,col) VALUES(?,?,?,?,?,?)",
                  {sig, std::string(role), std::string(kind), l.file, l.line, l.col});
    }

    // Signal named by a value expression: `x`, `a.b.x`, or `arr[3]` with a constant index.
    std::optional<int64_t> signalOf(const Expression& e) {
        const Expression* base = &e;
        std::string suffix;
        if (e.kind == ExpressionKind::ElementSelect) {
            auto& sel = e.as<ElementSelectExpression>();
            base = &sel.value();
            auto c = sel.selector().getConstant();
            if (c && c->isInteger() && base->type->isUnpackedArray()) {
                if (auto n = c->integer().as<int64_t>())
                    suffix = "[" + std::to_string(*n) + "]";
            }
        }
        if (base->kind != ExpressionKind::NamedValue && base->kind != ExpressionKind::HierarchicalValue)
            return std::nullopt;
        auto sym = resolveValue(&base->as<ValueExpressionBase>().symbol);
        if (!sym)
            return std::nullopt;
        auto path = hierPath(*sym);
        if (!suffix.empty())
            if (auto it = idx.signalIds.find(path + suffix); it != idx.signalIds.end())
                return it->second;
        if (auto it = idx.signalIds.find(path); it != idx.signalIds.end())
            return it->second;
        return std::nullopt;
    }

    bool inConnection(Pos p) const {
        for (auto& [start, end] : conns)
            if (start.first == p.first && start.second <= p.second && p.second < end)
                return true;
        return false;
    }

    // The Signals written by an assignment's left-hand side (`x`, `x[3]`, `{a, b}`, `s.f`).
    void assigned(const Expression& left, const char* ctx) {
        struct Lhs : ASTVisitor<Lhs, VisitFlags::Expressions> {
            TraceIndexer& t;
            const char* ctx;
            Lhs(TraceIndexer& t, const char* ctx) : t(t), ctx(ctx) {}
            void handle(const NamedValueExpression& e) { add(e); }
            void handle(const HierarchicalValueExpression& e) { add(e); }
            void handle(const ElementSelectExpression& e) {
                if (t.signalOf(e)) add(e);
                else e.value().visit(*this);
            }
            void handle(const RangeSelectExpression& e) { e.value().visit(*this); }
            void handle(const MemberAccessExpression& e) {
                if (!t.virtualMember(e, "drive"))
                    visitDefault(e);
            }
            void add(const Expression& e) {
                auto at = e.sourceRange.start();
                t.lhs.insert(posOf(at));
                if (auto sig = t.signalOf(e))
                    t.site(*sig, "drive", ctx, at);
            }
        } v(*this, ctx);
        left.visit(v);
    }

    void reference(const Expression& e, const char* ctx) {
        auto p = posOf(e.sourceRange.start());
        if (lhs.count(p) || inConnection(p))
            return;
        if (auto sig = signalOf(e))
            site(*sig, "load", ctx, e.sourceRange.start());
    }

    // Every Signal referenced inside a port connection expression.
    struct Collect : ASTVisitor<Collect, VisitFlags::Expressions> {
        TraceIndexer& t;
        std::vector<int64_t> out;
        explicit Collect(TraceIndexer& t) : t(t) {}
        void handle(const NamedValueExpression& e) { add(e); }
        void handle(const HierarchicalValueExpression& e) { add(e); }
        // Index and range expressions select bits; they are not connected Signals.
        void handle(const ElementSelectExpression& e) {
            if (auto s = t.signalOf(e)) out.push_back(*s);
            else e.value().visit(*this);
        }
        void handle(const RangeSelectExpression& e) { e.value().visit(*this); }
        void add(const Expression& e) { if (auto s = t.signalOf(e)) out.push_back(*s); }
    };

    void connections(const InstanceSymbol& inst) {
        for (auto conn : inst.getPortConnections()) {
            if (conn->port.kind != SymbolKind::Port)
                continue; // interface ports are bound through aliases
            auto& port = conn->port.as<PortSymbol>();
            auto expr = conn->getExpression();
            if (!expr || !port.internalSymbol)
                continue;
            auto innerIt = idx.signalIds.find(hierPath(*port.internalSymbol));
            if (innerIt == idx.signalIds.end())
                continue;
            auto range = expr->sourceRange;
            conns.emplace_back(posOf(range.start()), range.end().offset());
            Collect c(*this);
            expr->visit(c);
            auto l = idx.loc(range.start());
            for (auto outer : c.out)
                db.insert("INSERT INTO port_edges(outer_id,inner_id,dir,file,line,col) VALUES(?,?,?,?,?,?)",
                          {outer, innerIt->second, std::string(directionName(port.direction)), l.file,
                           l.line, l.col});
        }
    }

    struct Visitor : ASTVisitor<Visitor, VisitFlags::AllGood> {
        TraceIndexer& t;
        const char* ctx = "other";
        explicit Visitor(TraceIndexer& t) : t(t) {}

        void handle(const InstanceSymbol& inst) {
            t.connections(inst);
            auto saved = ctx;
            ctx = "other";
            visit(inst.body);
            ctx = saved;
        }
        void handle(const ProceduralBlockSymbol& pb) {
            auto saved = std::exchange(ctx, procKind(pb.procedureKind));
            visitDefault(pb);
            ctx = saved;
        }
        void handle(const ContinuousAssignSymbol& ca) {
            auto saved = std::exchange(ctx, "assign");
            visitDefault(ca);
            ctx = saved;
        }
        void handle(const AssignmentExpression& a) {
            t.assigned(a.left(), ctx);
            visitDefault(a);
        }
        void handle(const VariableSymbol& v) { initializer(v, "initializer"); }
        // A clocking block output writes its signal (through `cb.x <= ...`, a drive of its own);
        // an input samples it.
        void handle(const ClockVarSymbol& v) {
            if (v.direction == ArgumentDirection::Out)
                return;
            if (auto init = v.getInitializer()) {
                auto saved = std::exchange(ctx, "clocking");
                init->visit(*this);
                ctx = saved;
            }
        }
        void handle(const NetSymbol& n) { initializer(n, "assign"); }
        void initializer(const ValueSymbol& v, const char* kind) {
            if (auto init = v.getInitializer()) {
                if (auto it = t.idx.signalIds.find(hierPath(v)); it != t.idx.signalIds.end())
                    t.site(it->second, "drive", kind, v.location);
                auto saved = std::exchange(ctx, kind);
                init->visit(*this);
                ctx = saved;
            }
        }
        void handle(const NamedValueExpression& e) { t.reference(e, ctx); }
        void handle(const HierarchicalValueExpression& e) { t.reference(e, ctx); }
        void handle(const MemberAccessExpression& e) {
            // Already recorded as a drive when it is an assignment's target.
            if (t.lhs.count(posOf(e.sourceRange.start())))
                return;
            if (!t.virtualMember(e, "load"))
                visitDefault(e);
        }
        void handle(const ElementSelectExpression& e) {
            if (t.signalOf(e) && e.value().kind != ExpressionKind::ElementSelect) {
                t.reference(e, ctx);
                e.selector().visit(*this);
            }
            else
                visitDefault(e);
        }
    };
};

// What the preprocessor did to the files: which file each `include names, and the text that
// conditional directives left out.
class PreprocessIndexer {
public:
    PreprocessIndexer(Db& db, Indexer& idx, const SourceManager& sm) : db(db), idx(idx), sm(sm) {}

    void run(const Compilation& comp) {
        std::map<std::string, std::string> byName; // a name as written -> the file it was found to be
        std::vector<std::pair<const syntax::IncludeDirectiveSyntax*, std::string>> unresolved;
        for (auto& tree : comp.getSyntaxTrees()) {
            for (auto id : tree->getSourceBufferIds()) {
                auto path = sm.getFullPath(id).string();
                if (path.empty())
                    continue;
                idx.fileId(path); // also a file nothing else refers to (only `define's)
                buffers[path].push_back(id);
            }
            for (auto& inc : tree->getIncludeDirectives()) {
                if (inc.buffer) {
                    auto path = sm.getFullPath(inc.buffer.id).string();
                    byName.emplace(inc.path, path);
                    include(*inc.syntax, path);
                }
                else // not read again (a `pragma once or a guard), or not found
                    unresolved.emplace_back(inc.syntax, std::string(inc.path));
            }
            Finder f(*this);
            f.node(tree->root());
        }
        for (auto& [syntax, name] : unresolved)
            if (auto it = byName.find(name); it != byName.end())
                include(*syntax, it->second);
        regions();
    }

private:
    Db& db;
    Indexer& idx;
    const SourceManager& sm;
    // Each reading of a file is a buffer of its own, with the regions left out that time.
    std::map<std::string, std::vector<BufferID>> buffers;
    std::unordered_map<uint32_t, std::vector<std::pair<size_t, size_t>>> skipped;

    void include(const syntax::IncludeDirectiveSyntax& inc, const std::string& target) {
        auto at = inc.fileName.location();
        if (target.empty() || !sm.isFileLoc(at))
            return;
        auto l = idx.loc(at);
        if (l.file)
            db.insert("INSERT OR IGNORE INTO includes(file,line,col,len,target) VALUES(?,?,?,?,?)",
                      {l.file, l.line, l.col, (int64_t)inc.fileName.rawText().size(), idx.fileId(target)});
    }

    // Conditional directives are trivia of the tokens after them.
    struct Finder {
        PreprocessIndexer& p;
        explicit Finder(PreprocessIndexer& p) : p(p) {}

        void node(const syntax::SyntaxNode& n) {
            for (uint32_t i = 0; i < n.getChildCount(); i++) {
                if (auto child = n.childNode(i))
                    node(*child);
                else if (auto t = n.childToken(i))
                    token(t);
            }
        }
        void token(parsing::Token t) {
            for (auto& trivia : t.trivia()) {
                for (auto& s : trivia.getSkippedTokens())
                    token(s);
                auto s = trivia.syntax();
                if (!s)
                    continue;
                if (auto c = s->as_if<syntax::ConditionalBranchDirectiveSyntax>())
                    branch(*c, c->expr->getLastToken(), c->disabledTokens);
                else if (auto u = s->as_if<syntax::UnconditionalBranchDirectiveSyntax>())
                    branch(*u, u->directive, u->disabledTokens);
                else
                    node(*s);
            }
        }
        // The text left out: after the directive, up to the one that ends it (slang leaves a
        // placeholder there).
        void branch(const syntax::DirectiveSyntax& d, parsing::Token last, const syntax::TokenList& out) {
            token(d.directive);
            if (out.empty())
                return;
            auto from = last.range().end(), to = out[out.size() - 1].location();
            if (p.sm.isFileLoc(from) && from.buffer() == to.buffer() && from.offset() < to.offset())
                p.skipped[from.buffer().getId()].emplace_back(from.offset(), to.offset());
        }
    };

    // Text is inactive when every reading of its file left it out: an included file's branches
    // may be taken in turns.
    void regions() {
        for (auto& [path, ids] : buffers) {
            std::map<size_t, int> delta;
            for (auto id : ids) {
                // One reading's regions may touch or nest: as a union.
                auto v = skipped[id.getId()];
                std::sort(v.begin(), v.end());
                size_t end = 0;
                for (auto [a, b] : v) {
                    a = std::max(a, end);
                    if (a >= b)
                        continue;
                    delta[a]++;
                    delta[b]--;
                    end = b;
                }
            }
            int depth = 0;
            std::optional<size_t> start;
            for (auto [at, d] : delta) {
                depth += d;
                if (depth == (int)ids.size() && !start)
                    start = at;
                else if (depth < (int)ids.size() && start) {
                    auto a = idx.loc({ids[0], *start}), b = idx.loc({ids[0], at});
                    db.insert("INSERT INTO inactive(file,line,col,end_line,end_col) VALUES(?,?,?,?,?)",
                              {a.file, a.line, a.col, b.line, b.col});
                    start.reset();
                }
            }
        }
    }
};

const char* severityName(DiagnosticSeverity s) {
    switch (s) {
        case DiagnosticSeverity::Ignored: return "ignored";
        case DiagnosticSeverity::Note: return "note";
        case DiagnosticSeverity::Warning: return "warning";
        case DiagnosticSeverity::Error: return "error";
        case DiagnosticSeverity::Fatal: return "fatal";
    }
    return "error";
}

} // namespace

int main(int argc, char** argv) {
    driver::Driver driver;
    driver.addStandardArgs();
    std::optional<std::string> output;
    driver.cmdLine.add("-o,--output", output, "Design Database file to write", "<file>");

    if (!driver.parseCommandLine(argc, argv))
        return 1;
    if (!output) {
        std::fprintf(stderr, "muzio-index: missing -o <file>\n");
        return 1;
    }
    if (!driver.processOptions())
        return 1;

    // Best-effort: missing files or parse errors are recorded, not fatal.
    bool parsedOk = driver.parseAllSources();
    auto compilation = driver.createCompilation();
    auto& root = compilation->getRoot();

    try {
        Db db(*output);
        Indexer indexer(db, *compilation->getSourceManager());
        indexer.run(root);

        TraceIndexer(db, indexer).run(root);

        PreprocessIndexer(db, indexer, *compilation->getSourceManager()).run(*compilation);

        size_t errors = 0;
        for (auto& diag : compilation->getAllDiagnostics()) {
            auto sev = driver.diagEngine.getSeverity(diag.code, diag.location);
            if (sev == DiagnosticSeverity::Ignored)
                continue;
            if (sev >= DiagnosticSeverity::Error)
                errors++;
            auto l = indexer.loc(diag.location);
            db.insert("INSERT INTO diagnostics(severity,message,file,line,col) VALUES(?,?,?,?,?)",
                      {std::string(severityName(sev)), driver.diagEngine.formatMessage(diag),
                       l.file, l.line, l.col});
        }
        db.insert("INSERT INTO meta(key,value) VALUES(?,?)",
                  {std::string("schema_version"), std::string("1")});
        db.insert("INSERT INTO meta(key,value) VALUES(?,?)",
                  {std::string("parsed_ok"), std::string(parsedOk ? "1" : "0")});
        std::fprintf(stderr, "muzio-index: wrote %s (%zu top(s), %zu error(s))\n", output->c_str(),
                     root.topInstances.size(), errors);
    }
    catch (const std::exception& e) {
        std::fprintf(stderr, "muzio-index: %s\n", e.what());
        return 2;
    }
    return 0;
}
