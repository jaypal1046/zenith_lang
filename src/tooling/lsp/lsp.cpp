#include "lsp/lsp.h"
#include "frontend/lexer.h"
#include "frontend/parser.h"
#include "frontend/semantic.h"
#include "frontend/formatter.h"
#include "ast/ast.h"
#include <iostream>
#include <sstream>
#include <string>
#include <vector>
#include <unordered_map>
#include <memory>
#include <algorithm>
#include <cctype>
#include <charconv>

#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

// ============================================================================
// LIGHTWEIGHT JSON PARSER FOR LSP MESSAGES
// ============================================================================

enum class JsonType { Null, Bool, Number, String, Array, Object };

struct JsonValue {
    JsonType type = JsonType::Null;
    bool bool_val = false;
    double num_val = 0.0;
    std::string str_val;
    std::vector<std::shared_ptr<JsonValue>> arr_val;
    std::unordered_map<std::string, std::shared_ptr<JsonValue>> obj_val;

    bool hasKey(const std::string& key) const {
        if (type != JsonType::Object) return false;
        return obj_val.find(key) != obj_val.end();
    }

    const JsonValue& operator[](const std::string& key) const {
        static JsonValue null_val;
        if (type != JsonType::Object) return null_val;
        auto it = obj_val.find(key);
        if (it != obj_val.end() && it->second) return *(it->second);
        return null_val;
    }

    const JsonValue& operator[](size_t index) const {
        static JsonValue null_val;
        if (type != JsonType::Array || index >= arr_val.size()) return null_val;
        if (arr_val[index]) return *(arr_val[index]);
        return null_val;
    }
};

class JsonParser {
private:
    std::string_view json;
    size_t pos = 0;

    void skipWhitespace() {
        while (pos < json.length() && (json[pos] == ' ' || json[pos] == '\t' || json[pos] == '\r' || json[pos] == '\n')) {
            pos++;
        }
    }

    char peek() {
        skipWhitespace();
        if (pos >= json.length()) return '\0';
        return json[pos];
    }

    char get() {
        skipWhitespace();
        if (pos >= json.length()) return '\0';
        return json[pos++];
    }

public:
    explicit JsonParser(std::string_view s) : json(s) {}

    JsonValue parseValue() {
        char c = peek();
        if (c == '"') return parseString();
        if (c == '{') return parseObject();
        if (c == '[') return parseArray();
        if (c == 't' || c == 'f') return parseBool();
        if (c == 'n') return parseNull();
        if (c == '-' || std::isdigit(c)) return parseNumber();
        return JsonValue{};
    }

    JsonValue parseNull() {
        get(); // n
        get(); // u
        get(); // l
        get(); // l
        return JsonValue{};
    }

    JsonValue parseBool() {
        char c = get();
        JsonValue val;
        val.type = JsonType::Bool;
        if (c == 't') {
            get(); // r
            get(); // u
            get(); // e
            val.bool_val = true;
        } else {
            get(); // a
            get(); // l
            get(); // s
            get(); // e
            val.bool_val = false;
        }
        return val;
    }

    JsonValue parseNumber() {
        size_t start = pos;
        if (json[pos] == '-') pos++;
        while (pos < json.length() && (std::isdigit(json[pos]) || json[pos] == '.' || json[pos] == 'e' || json[pos] == 'E' || json[pos] == '+' || json[pos] == '-')) {
            pos++;
        }
        std::string num_str(json.substr(start, pos - start));
        JsonValue val;
        val.type = JsonType::Number;
        try {
            val.num_val = std::stod(num_str);
        } catch (...) {
            val.num_val = 0;
        }
        return val;
    }

    JsonValue parseString() {
        get(); // consume '"'
        std::string res;
        while (pos < json.length() && json[pos] != '"') {
            if (json[pos] == '\\') {
                pos++;
                if (pos < json.length()) {
                    char esc = json[pos++];
                    if (esc == 'n') res += '\n';
                    else if (esc == 'r') res += '\r';
                    else if (esc == 't') res += '\t';
                    else if (esc == '\\') res += '\\';
                    else if (esc == '"') res += '"';
                    else res += esc;
                }
            } else {
                res += json[pos++];
            }
        }
        if (pos < json.length()) pos++; // consume '"'
        JsonValue val;
        val.type = JsonType::String;
        val.str_val = res;
        return val;
    }

    JsonValue parseArray() {
        get(); // consume '['
        JsonValue val;
        val.type = JsonType::Array;
        if (peek() == ']') {
            get(); // consume ']'
            return val;
        }
        while (true) {
            val.arr_val.push_back(std::make_shared<JsonValue>(parseValue()));
            char c = peek();
            if (c == ',') {
                get(); // consume ','
            } else if (c == ']') {
                get(); // consume ']'
                break;
            } else {
                break;
            }
        }
        return val;
    }

    JsonValue parseObject() {
        get(); // consume '{'
        JsonValue val;
        val.type = JsonType::Object;
        if (peek() == '}') {
            get(); // consume '}'
            return val;
        }
        while (true) {
            JsonValue key_val = parseString();
            std::string key = key_val.str_val;
            get(); // consume ':'
            val.obj_val[key] = std::make_shared<JsonValue>(parseValue());
            char c = peek();
            if (c == ',') {
                get(); // consume ','
            } else if (c == '}') {
                get(); // consume '}'
                break;
            } else {
                break;
            }
        }
        return val;
    }
};

// ============================================================================
// LSP AST HOVER SEARCH ENGINE
// ============================================================================

void findNodeAt(ASTNode* node, int line, int col, ASTNode*& best) {
    if (!node) return;
    
    // Check if this node starts on the targeted line and at/before the targeted column
    if (node->line == line && node->column <= col) {
        if (!best || node->column > best->column) {
            best = node;
        }
    }
    
    // Recurse into child nodes based on concrete types
    if (auto* prog = dynamic_cast<ProgramNode*>(node)) {
        for (const auto& s : prog->statements) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* var = dynamic_cast<VarDeclNode*>(node)) {
        findNodeAt(var->initializer.get(), line, col, best);
    }
    else if (auto* class_decl = dynamic_cast<ClassDeclNode*>(node)) {
        for (const auto& arg : class_decl->primary_constructor_args) findNodeAt(arg.get(), line, col, best);
        for (const auto& f : class_decl->fields) findNodeAt(f.get(), line, col, best);
        for (const auto& m : class_decl->methods) findNodeAt(m.get(), line, col, best);
    }
    else if (auto* interface_decl = dynamic_cast<InterfaceDeclNode*>(node)) {
        for (const auto& m : interface_decl->methods) findNodeAt(m.get(), line, col, best);
    }
    else if (auto* fn = dynamic_cast<FunctionNode*>(node)) {
        for (const auto& p : fn->parameters) findNodeAt(p.get(), line, col, best);
        for (const auto& s : fn->body) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* if_stmt = dynamic_cast<IfStmtNode*>(node)) {
        findNodeAt(if_stmt->condition.get(), line, col, best);
        for (const auto& s : if_stmt->then_branch) findNodeAt(s.get(), line, col, best);
        for (const auto& s : if_stmt->else_branch) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* while_stmt = dynamic_cast<WhileStmtNode*>(node)) {
        findNodeAt(while_stmt->condition.get(), line, col, best);
        for (const auto& s : while_stmt->body) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* return_stmt = dynamic_cast<ReturnStmtNode*>(node)) {
        findNodeAt(return_stmt->expression.get(), line, col, best);
    }
    else if (auto* set_state = dynamic_cast<SetStateStmtNode*>(node)) {
        for (const auto& s : set_state->body) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* await_expr = dynamic_cast<AwaitExprNode*>(node)) {
        findNodeAt(await_expr->expression.get(), line, col, best);
    }
    else if (auto* try_expr = dynamic_cast<TryExprNode*>(node)) {
        findNodeAt(try_expr->expression.get(), line, col, best);
    }
    else if (auto* match_expr = dynamic_cast<MatchExprNode*>(node)) {
        findNodeAt(match_expr->subject.get(), line, col, best);
        for (const auto& arm : match_expr->arms) {
            findNodeAt(arm.body.get(), line, col, best);
        }
    }
    else if (auto* lambda = dynamic_cast<LambdaNode*>(node)) {
        for (const auto& p : lambda->parameters) findNodeAt(p.get(), line, col, best);
        for (const auto& s : lambda->body) findNodeAt(s.get(), line, col, best);
    }
    else if (auto* ui = dynamic_cast<UIComponentNode*>(node)) {
        for (const auto& child : ui->children) findNodeAt(child.get(), line, col, best);
        for (const auto& arg : ui->named_args) findNodeAt(arg.second.get(), line, col, best);
    }
    else if (auto* binary = dynamic_cast<BinaryExprNode*>(node)) {
        findNodeAt(binary->left.get(), line, col, best);
        findNodeAt(binary->right.get(), line, col, best);
    }
    else if (auto* unary = dynamic_cast<UnaryExprNode*>(node)) {
        findNodeAt(unary->expression.get(), line, col, best);
    }
    else if (auto* opt = dynamic_cast<OptionExprNode*>(node)) {
        findNodeAt(opt->value.get(), line, col, best);
    }
    else if (auto* res = dynamic_cast<ResultExprNode*>(node)) {
        findNodeAt(res->value.get(), line, col, best);
    }
    else if (auto* list_lit = dynamic_cast<ListLiteralNode*>(node)) {
        for (const auto& elem : list_lit->elements) findNodeAt(elem.get(), line, col, best);
    }
    else if (auto* map_lit = dynamic_cast<MapLiteralNode*>(node)) {
        for (const auto& entry : map_lit->entries) {
            findNodeAt(entry.first.get(), line, col, best);
            findNodeAt(entry.second.get(), line, col, best);
        }
    }
    else if (auto* prop = dynamic_cast<PropertyAccessNode*>(node)) {
        findNodeAt(prop->object.get(), line, col, best);
    }
    else if (auto* call = dynamic_cast<FunctionCallNode*>(node)) {
        for (const auto& arg : call->arguments) findNodeAt(arg.get(), line, col, best);
    }
    else if (auto* call = dynamic_cast<MethodCallNode*>(node)) {
        findNodeAt(call->object.get(), line, col, best);
        for (const auto& arg : call->arguments) findNodeAt(arg.get(), line, col, best);
    }
}

// ============================================================================
// LSP STATE STORAGE AND DRIVER
// ============================================================================

static std::unordered_map<std::string, std::shared_ptr<ProgramNode>> ast_cache;
static std::unordered_map<std::string, std::string> text_cache;

void sendResponse(const std::string& response_json) {
    std::cout << "Content-Length: " << response_json.length() << "\r\n\r\n" << response_json << std::flush;
}

static std::filesystem::path fileUriPath(const std::string& uri) {
    constexpr std::string_view scheme = "file://";
    if (uri.compare(0, scheme.size(), scheme) != 0) return {};
    const std::string_view encoded(uri.data() + scheme.size(), uri.size() - scheme.size());
    if (encoded.empty()) return {};
    std::string path;
    for (size_t i = 0; i < encoded.size(); ++i) {
        if (encoded[i] == '%' && i + 2 < encoded.size()) {
            unsigned value = 0;
            const char* end = encoded.data() + i + 3;
            const auto parsed = std::from_chars(encoded.data() + i + 1, end, value, 16);
            if (parsed.ptr == end && parsed.ec == std::errc{}) {
                path += static_cast<char>(value);
                i += 2;
                continue;
            }
        }
        path += encoded[i];
    }
#ifdef _WIN32
    if (path.size() >= 3 && path[0] == '/' && path[2] == ':') path.erase(0, 1);
#endif
    if (encoded.front() != '/') path.insert(0, "//");
    return std::filesystem::u8path(path).lexically_normal();
}

static std::string escapeDiagnosticJson(const std::string& text) {
    std::string escaped;
    for (char c : text) {
        switch (c) {
            case '"': escaped += "\\\""; break;
            case '\\': escaped += "\\\\"; break;
            case '\n': escaped += "\\n"; break;
            case '\r': escaped += "\\r"; break;
            case '\t': escaped += "\\t"; break;
            default: escaped += c; break;
        }
    }
    return escaped;
}

void publishDiagnostics(const std::string& uri, const std::string& content) {
    text_cache[uri] = content;
    const auto path = fileUriPath(uri);
    std::string diagnostics;
    const auto report = [&](const std::string& message, int line, int column) {
        if (!diagnostics.empty()) diagnostics += ',';
        const auto lsp_line = std::to_string(std::max(0, line - 1));
        const auto lsp_col = std::max(0, column - 1);
        diagnostics += "{\"range\":{\"start\":{\"line\":" + lsp_line +
            ",\"character\":" + std::to_string(lsp_col) + "},\"end\":{\"line\":" + lsp_line +
            ",\"character\":" + std::to_string(lsp_col + 1) +
            "}},\"severity\":1,\"message\":\"" + escapeDiagnosticJson(message) + "\"}";
    };

    try {
        Lexer lexer(content);
        Parser parser(lexer.tokenize(), true);
        auto ast = parser.parseProgram();
        if (!path.empty()) resolveProjectImports(*ast, path);
        SemanticAnalyzer analyzer([&](const std::string& message, const ASTNode* node, const std::string& imported) {
            if (imported.empty()) report(message, node ? node->line : 1, node ? node->column : 1);
        });
        analyzer.setSourcePath(path.u8string());
        analyzer.analyze(ast.get());
        // Editor positions here belong to the active file.
        auto& statements = ast->statements;
        statements.erase(std::remove_if(statements.begin(), statements.end(), [](const auto& stmt) {
            return !stmt->imported_from.empty();
        }), statements.end());
        ast_cache[uri] = std::move(ast);
    } catch (const ParseError& error) {
        ast_cache.erase(uri);
        if (error.import_line > 0) {
            report(error.source.u8string() + " at line " + std::to_string(error.line) + ": " + error.what(),
                   error.import_line, error.import_column);
        } else {
            report(error.what(), error.line, error.column);
        }
    }

    sendResponse("{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\""
        + escapeDiagnosticJson(uri) + "\",\"diagnostics\":[" + diagnostics + "]}}");
}

void handleHover(const std::string& id_str, const std::string& uri, int line_0, int col_0) {
    int target_line = line_0 + 1;
    int target_col = col_0 + 1;
    
    std::string hover_text = "";
    
    auto it = ast_cache.find(uri);
    if (it != ast_cache.end() && it->second) {
        ASTNode* best = nullptr;
        findNodeAt(it->second.get(), target_line, target_col, best);
        
        if (best) {
            if (auto* ident = dynamic_cast<IdentifierNode*>(best)) {
                std::string type = ident->type_hint;
                if (type.empty()) type = "Unknown";
                hover_text = "(variable) " + type + " " + ident->name;
            }
            else if (auto* var = dynamic_cast<VarDeclNode*>(best)) {
                std::string type = var->type ? Formatter::typeText(var->type.get()) : "Auto";
                hover_text = "(variable) " + type + " " + var->var_name;
            }
            else if (auto* fn = dynamic_cast<FunctionNode*>(best)) {
                std::string type = Formatter::typeText(fn->return_type.get());
                hover_text = "(function) " + type + " " + fn->function_name + "(";
                for (size_t i = 0; i < fn->parameters.size(); ++i) {
                    auto* p = fn->parameters[i].get();
                    if (p->type && !p->type->is_inferred) hover_text += Formatter::typeText(p->type.get()) + " ";
                    hover_text += p->var_name;
                    if (p->initializer) hover_text += " = ...";
                    if (i < fn->parameters.size() - 1) hover_text += ", ";
                }
                hover_text += ")";
            }
            else if (auto* class_decl = dynamic_cast<ClassDeclNode*>(best)) {
                hover_text = "class " + class_decl->class_name;
            }
            else if (auto* ui = dynamic_cast<UIComponentNode*>(best)) {
                hover_text = "UI Component " + ui->component_type;
            }
        }
    }
    
    // Format JSON response
    std::string resp;
    if (hover_text.empty()) {
        resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
    } else {
        // Escape text
        std::string escaped;
        for (char c : hover_text) {
            if (c == '"') escaped += "\\\"";
            else if (c == '\\') escaped += "\\\\";
            else if (c == '\n') escaped += "\\n";
            else escaped += c;
        }
        resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":{\"contents\":{\"kind\":\"markdown\",\"value\":\"" + escaped + "\"}}}";
    }
    sendResponse(resp);
}

// ============================================================================
// LSP GO-TO-DEFINITION ENGINE
// ============================================================================

struct DefinitionLocation {
    std::string uri;
    int line = 0;   // 0-indexed
    int col = 0;    // 0-indexed
};

DefinitionLocation findDefinitionForSymbol(const std::string& symbol_name, ProgramNode* program) {
    DefinitionLocation result;
    
    // Search through all statements to find where this symbol is defined
    for (const auto& stmt : program->statements) {
        if (auto* var_decl = dynamic_cast<VarDeclNode*>(stmt.get())) {
            if (var_decl->var_name == symbol_name) {
                result.line = var_decl->line - 1;  // Convert to 0-indexed
                result.col = var_decl->column;
                return result;
            }
        }
        else if (auto* fn = dynamic_cast<FunctionNode*>(stmt.get())) {
            if (fn->function_name == symbol_name) {
                result.line = fn->line - 1;
                result.col = fn->column;
                return result;
            }
        }
        else if (auto* class_decl = dynamic_cast<ClassDeclNode*>(stmt.get())) {
            if (class_decl->class_name == symbol_name) {
                result.line = class_decl->line - 1;
                result.col = class_decl->column;
                return result;
            }
        }
        else if (auto* interface_decl = dynamic_cast<InterfaceDeclNode*>(stmt.get())) {
            if (interface_decl->interface_name == symbol_name) {
                result.line = interface_decl->line - 1;
                result.col = interface_decl->column;
                return result;
            }
        }
    }
    
    return result;
}

void handleDefinition(const std::string& id_str, const std::string& uri, int line_0, int col_0) {
    int target_line = line_0 + 1;
    int target_col = col_0 + 1;
    
    auto it = ast_cache.find(uri);
    if (it == ast_cache.end() || !it->second) {
        std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
        sendResponse(resp);
        return;
    }
    
    ASTNode* best = nullptr;
    findNodeAt(it->second.get(), target_line, target_col, best);
    
    std::string symbol_name;
    if (auto* ident = dynamic_cast<IdentifierNode*>(best)) {
        symbol_name = ident->name;
    }
    
    if (symbol_name.empty()) {
        std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
        sendResponse(resp);
        return;
    }
    
    DefinitionLocation def_loc = findDefinitionForSymbol(symbol_name, it->second.get());
    
    std::string resp;
    if (def_loc.uri.empty() && def_loc.line == 0 && def_loc.col == 0) {
        // No definition found in current file - could be builtin or external
        resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
    } else {
        resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":[";
        resp += "{\"uri\":\"" + uri + "\",";
        resp += "\"range\":{\"start\":{\"line\":" + std::to_string(def_loc.line) + ",\"character\":" + std::to_string(def_loc.col) + "},";
        resp += "\"end\":{\"line\":" + std::to_string(def_loc.line) + ",\"character\":" + std::to_string(def_loc.col + symbol_name.length()) + "}}";
        resp += "}]}";
    }
    sendResponse(resp);
}

// ============================================================================
// LSP DOCUMENT FORMATTING ENGINE
// ============================================================================

void handleFormatting(const std::string& id_str, const std::string& uri) {
    auto text_it = text_cache.find(uri);
    auto ast_it = ast_cache.find(uri);
    
    if (text_it == text_cache.end() || ast_it == ast_cache.end() || !ast_it->second) {
        std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
        sendResponse(resp);
        return;
    }
    
    std::string original_text = text_it->second;
    ProgramNode* ast = ast_it->second.get();
    
    // Use the existing Formatter to format the AST
    Formatter formatter;
    std::string formatted_text = formatter.format(ast);
    
    // If no changes needed, return empty edits
    if (formatted_text == original_text) {
        std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":[]}";
        sendResponse(resp);
        return;
    }
    
    // Calculate the full document range
    size_t line_count = 0;
    for (char c : original_text) {
        if (c == '\n') {
            line_count++;
        }
    }
    // Account for the last line (may not end with newline)
    if (!original_text.empty() && original_text.back() != '\n') {
        line_count++;
    }
    
    // Return a single text edit that replaces the entire document
    std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":[";
    resp += "{\"range\":{\"start\":{\"line\":0,\"character\":0},";
    resp += "\"end\":{\"line\":" + std::to_string(line_count) + ",\"character\":0},";
    resp += "\"newText\":\"";
    
    // Escape the formatted text for JSON
    for (char c : formatted_text) {
        if (c == '"') resp += "\\\"";
        else if (c == '\\') resp += "\\\\";
        else if (c == '\n') resp += "\\n";
        else if (c == '\r') resp += "\\r";
        else if (c == '\t') resp += "\\t";
        else resp += c;
    }
    resp += "\"}]}";
    
    sendResponse(resp);
}

// ============================================================================
// LSP COMPLETION ENGINE
// ============================================================================

void handleCompletion(const std::string& id_str, const std::string& uri, int line_0, int col_0) {
    (void)line_0; (void)col_0;

    // Static Zenith keyword completions
    static const std::vector<std::pair<std::string,std::string>> keywords = {
        {"class",      "keyword"},  {"interface",  "keyword"},
        {"import",     "keyword"},  {"return",     "keyword"},
        {"if",         "keyword"},  {"else",       "keyword"},
        {"while",      "keyword"},  {"for",        "keyword"},
        {"setState",   "keyword"},  {"await",      "keyword"},
        {"async",      "keyword"},  {"match",      "keyword"},
        {"try",        "keyword"},  {"catch",      "keyword"},
        // Built-in types
        {"String",     "type"},     {"Int",        "type"},
        {"Float",      "type"},     {"Bool",       "type"},
        {"Void",       "type"},     {"List",       "type"},
        {"Map",        "type"},     {"Future",     "type"},
        {"Option",     "type"},     {"Result",     "type"},
        // Stdlib
        {"println",    "function"}, {"print",      "function"}, {"log", "function"},
        {"httpGet",    "function"}, {"httpPost",   "function"},
        {"gcStats",    "function"},
        // UI components
        {"Column",     "component"},{"Row",        "component"},
        {"Text",       "component"},{"Button",     "component"},
        {"Card",       "component"},{"Container",  "component"},
        {"TextField",  "component"},{"Image",      "component"},
        {"Video",      "component"},{"Scrolling",  "component"},
        {"Checkbox",   "component"},{"Slider",     "component"},
        {"Toggle",     "component"},{"Dropdown",   "component"},
    };

    // Item kind mapping for LSP protocol:
    // 1=Text 2=Method 3=Function 6=Variable 9=Module 14=Keyword 7=Constructor 15=Snippet
    auto kindOf = [](const std::string& k) -> int {
        if (k == "keyword")   return 14;
        if (k == "type")      return 7;
        if (k == "function")  return 3;
        if (k == "component") return 9;
        return 6;
    };

    std::string items_json = "[";
    bool first = true;

    auto emit = [&](const std::string& label, const std::string& cat, const std::string& detail) {
        if (!first) items_json += ",";
        first = false;
        items_json += "{";
        items_json += "\"label\":\"" + label + "\",";
        items_json += "\"kind\":" + std::to_string(kindOf(cat)) + ",";
        items_json += "\"detail\":\"" + detail + "\",";
        items_json += "\"insertText\":\"" + label + "\"";
        items_json += "}";
    };

    for (const auto& kw : keywords) {
        emit(kw.first, kw.second, kw.second);
    }

    // Add live symbols from AST cache
    auto it = ast_cache.find(uri);
    if (it != ast_cache.end() && it->second) {
        for (const auto& stmt : it->second->statements) {
            if (auto* cls = dynamic_cast<ClassDeclNode*>(stmt.get())) {
                emit(cls->class_name, "type", "class " + cls->class_name);
                for (const auto& m : cls->methods) {
                    emit(m->function_name, "function", "method " + m->function_name);
                }
            } else if (auto* fn = dynamic_cast<FunctionNode*>(stmt.get())) {
                emit(fn->function_name, "function", "function " + fn->function_name);
            } else if (auto* var = dynamic_cast<VarDeclNode*>(stmt.get())) {
                emit(var->var_name, "function", "variable " + var->var_name);
            }
        }
    }

    items_json += "]";

    std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":{";
    resp += "\"isIncomplete\":false,";
    resp += "\"items\":" + items_json;
    resp += "}}";
    sendResponse(resp);
}

void runLspServer() {
#ifdef _WIN32
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stdin), _O_BINARY);
#endif
    std::string line;
    while (true) {
        int content_length = 0;
        
        // Read headers
        while (std::getline(std::cin, line)) {
            if (!line.empty() && line.back() == '\r') {
                line.pop_back();
            }
            if (line.empty()) {
                break;
            }
            if (line.rfind("Content-Length:", 0) == 0) {
                try {
                    content_length = std::stoi(line.substr(15));
                } catch (...) {
                    content_length = 0;
                }
            }
        }
        
        if (content_length <= 0) {
            if (std::cin.eof()) {
                break;
            }
            continue;
        }
        
        // Read JSON body
        std::string body(content_length, '\0');
        std::cin.read(&body[0], content_length);
        
        // Parse JSON message
        JsonParser parser(body);
        JsonValue val = parser.parseValue();
        
        if (val.type != JsonType::Object) {
            continue;
        }
        
        std::string id_str = "null";
        if (val.hasKey("id")) {
            const auto& id_val = val["id"];
            if (id_val.type == JsonType::Number) {
                id_str = std::to_string((int)id_val.num_val);
            } else if (id_val.type == JsonType::String) {
                id_str = "\"" + id_val.str_val + "\"";
            }
        }
        
        std::string method = val["method"].str_val;
        
        if (method == "initialize") {
            std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":{\"capabilities\":{";
            resp += "\"textDocumentSync\":1,";        // Full sync
            resp += "\"hoverProvider\":true,";
            resp += "\"completionProvider\":{\"triggerCharacters\":[\".\",\" \",\"(\",\":\"]},";
            resp += "\"definitionProvider\":true,";
            resp += "\"documentFormattingProvider\":true";
            resp += "}}}";
            sendResponse(resp);
        }
        else if (method == "initialized") {
            // Client acknowledgement — no response needed
        }
        else if (method == "textDocument/didOpen") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            std::string text = val["params"]["textDocument"]["text"].str_val;
            publishDiagnostics(uri, text);
        }
        else if (method == "textDocument/didChange") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            std::string text = val["params"]["contentChanges"][0]["text"].str_val;
            publishDiagnostics(uri, text);
        }
        else if (method == "textDocument/didSave") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            // Re-run diagnostics on save
            if (val["params"].hasKey("text")) {
                std::string text = val["params"]["text"].str_val;
                publishDiagnostics(uri, text);
            }
        }
        else if (method == "textDocument/didClose") {
            const auto& uri = val["params"]["textDocument"]["uri"].str_val;
            text_cache.erase(uri);
            ast_cache.erase(uri);
            sendResponse("{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{\"uri\":\""
                + escapeDiagnosticJson(uri) + "\",\"diagnostics\":[]}}");
        }
        else if (method == "textDocument/hover") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            int hover_line = (int)val["params"]["position"]["line"].num_val;
            int hover_char = (int)val["params"]["position"]["character"].num_val;
            handleHover(id_str, uri, hover_line, hover_char);
        }
        else if (method == "textDocument/definition") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            int def_line = (int)val["params"]["position"]["line"].num_val;
            int def_char = (int)val["params"]["position"]["character"].num_val;
            handleDefinition(id_str, uri, def_line, def_char);
        }
        else if (method == "textDocument/formatting") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            handleFormatting(id_str, uri);
        }
        else if (method == "textDocument/completion") {
            std::string uri = val["params"]["textDocument"]["uri"].str_val;
            int comp_line = (int)val["params"]["position"]["line"].num_val;
            int comp_char = (int)val["params"]["position"]["character"].num_val;
            handleCompletion(id_str, uri, comp_line, comp_char);
        }
        else if (method == "shutdown") {
            std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id_str + ",\"result\":null}";
            sendResponse(resp);
        }
        else if (method == "exit") {
            break;
        }
    }
}
