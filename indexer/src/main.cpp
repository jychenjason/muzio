// vl-index: elaborate a SystemVerilog design with slang and write its Design Database (SQLite).
// Elaboration is best-effort: diagnostics are recorded, and whatever elaborates is indexed.
#include <cstdio>
#include <fstream>
#include <optional>
#include <sqlite3.h>
#include <sstream>
#include <string>
#include <unordered_map>

#include "slang/ast/Compilation.h"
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
                     const DefinitionSymbol* def, Db::Val target = std::nullopt) {
        auto l = loc(sym.location);
        Loc d = def ? loc(def->location) : Loc{};
        auto path = sym.getHierarchicalPath();
        // Entries of a generate-for array have no name of their own; use `name[index]` from the path.
        std::string name = sym.name.empty() ? lastSegment(path) : std::string(sym.name);
        return db.insert(
            "INSERT INTO scopes(parent_id,name,path,kind,def_name,def_file,def_line,file,line,col,"
            "target_path) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            {parent, name, path, std::string(kind),
             def ? Db::Val(std::string(def->name)) : std::nullopt, d.file, d.line, l.file, l.line,
             l.col, target});
    }

    void visitInstance(const InstanceSymbol& inst, int64_t parent) {
        auto& def = inst.getDefinition();
        int64_t id = addScope(parent, inst, kindOf(def), &def);
        visitMembers(inst.body, id, &inst.body);
    }

    void visitMembers(const Scope& scope, int64_t scopeId, const InstanceBodySymbol* body) {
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
                             conn ? Db::Val(conn->getHierarchicalPath()) : std::nullopt);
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
                case SymbolKind::Parameter:
                    addSignal(scopeId, m.as<ValueSymbol>(), "parameter", nullptr);
                    break;
                default:
                    break;
            }
        }
    }

    void visitGenerate(const GenerateBlockSymbol& gb, int64_t parent) {
        if (gb.isUninstantiated)
            return;
        int64_t id = addScope(parent, gb, "generate", nullptr);
        visitMembers(gb, id, nullptr);
    }

    void addSignal(int64_t scopeId, const ValueSymbol& v, const char* kind, const char* dir) {
        auto& type = v.getType();
        auto l = loc(v.location);
        auto path = v.getHierarchicalPath();
        int64_t sid = insertSignal(scopeId, std::nullopt, std::string(v.name), path, kind, dir,
                                   type, l);

        // Expand fixed-size unpacked arrays into element rows, as simulators dump them that way.
        auto& ct = type.getCanonicalType();
        if (ct.kind == SymbolKind::FixedSizeUnpackedArrayType) {
            auto& arr = ct.as<FixedSizeUnpackedArrayType>();
            if (arr.range.width() <= kMaxArrayElements) {
                for (int32_t i = arr.range.lower(); i <= arr.range.upper(); i++) {
                    auto suffix = "[" + std::to_string(i) + "]";
                    insertSignal(scopeId, sid, std::string(v.name) + suffix, path + suffix, kind,
                                 dir, arr.elementType, l);
                }
            }
        }
    }

    int64_t insertSignal(int64_t scopeId, Db::Val parent, std::string name, std::string path,
                         const char* kind, const char* dir, const Type& type, const Loc& l) {
        return db.insert(
            "INSERT OR IGNORE INTO signals(scope_id,parent_signal_id,name,path,kind,direction,type,"
            "width,type_id,file,line,col) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            {scopeId, parent, std::move(name), std::move(path), std::string(kind),
             dir ? Db::Val(std::string(dir)) : std::nullopt, type.toString(),
             (int64_t)type.getBitWidth(), typeId(type), l.file, l.line, l.col});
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
        std::fprintf(stderr, "vl-index: missing -o <file>\n");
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
        std::fprintf(stderr, "vl-index: wrote %s (%zu top(s), %zu error(s))\n", output->c_str(),
                     root.topInstances.size(), errors);
    }
    catch (const std::exception& e) {
        std::fprintf(stderr, "vl-index: %s\n", e.what());
        return 2;
    }
    return 0;
}
