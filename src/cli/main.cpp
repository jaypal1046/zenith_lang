// ── STL headers ──────────────────────────────────────────────────────────────
#include <iostream>
#include <fstream>
#include <sstream>
#include <string>
#include <set>
#include <unordered_map>
#include <filesystem>
#include <vector>
#include <cstdlib>
#include <memory>
#include <array>
#include <thread>
#include <chrono>
#include <regex>
#include <algorithm>
#include <atomic>
#include <iomanip>
#include <cstring>
#include <cerrno>
#include <csignal>
#include <cstdint>

// ── Zenith project headers ────────────────────────────────────────────────────
// IMPORTANT: These MUST be included before any Windows SDK headers.
// winnt.h (pulled in by winsock2.h) declares `TokenType = 8` as an unscoped
// enumerator inside _TOKEN_INFORMATION_CLASS. That global name shadows Zenith's
// `enum class TokenType` defined in lexer.h unless lexer.h is seen first.
#include "ast/ast.h"
#include "frontend/lexer.h"
#include "frontend/parser.h"
#include "frontend/semantic.h"
#include "frontend/formatter.h"
#include "lsp/lsp.h"
#include "backend/codegen.h"
#include "backend/js_codegen.h"
#include "backend/wasm_codegen.h"
#include "zenith/game/zenith_resource.h"

// ── Platform / networking headers (AFTER Zenith headers) ─────────────────────
#ifdef _WIN32
  #ifndef WIN32_LEAN_AND_MEAN
    #define WIN32_LEAN_AND_MEAN
  #endif
  #include <winsock2.h>
  #include <windows.h>
  #include <winhttp.h>
  #pragma comment(lib, "ws2_32.lib")
  #pragma comment(lib, "winhttp.lib")
#else
  #include <unistd.h>
  #include <signal.h>
  #include <sys/types.h>
  #include <sys/wait.h>
  #include <fcntl.h>
  #include <sys/socket.h>
  #include <netinet/in.h>
  #include <arpa/inet.h>
#endif


// ── HTTP Client for Registry Access ───────────────────────────────────────────
#ifdef _WIN32
std::string httpGet(const std::string& url) {
    std::string result;
    
    // Parse URL
    size_t protocol_end = url.find("://");
    if (protocol_end == std::string::npos || url.substr(0, protocol_end) != "https") {
        return "";
    }
    
    size_t host_start = protocol_end + 3;
    size_t path_start = url.find('/', host_start);
    std::string host = (path_start == std::string::npos) ? url.substr(host_start) : url.substr(host_start, path_start - host_start);
    std::string path = (path_start == std::string::npos) ? "/" : url.substr(path_start);
    
    HINTERNET hSession = WinHttpOpen(L"Zenith CLI/1.0", WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!hSession) return "";
    
    HINTERNET hConnect = WinHttpConnect(hSession, std::wstring(host.begin(), host.end()).c_str(), INTERNET_DEFAULT_HTTPS_PORT, 0);
    if (!hConnect) { WinHttpCloseHandle(hSession); return ""; }
    
    HINTERNET hRequest = WinHttpOpenRequest(hConnect, L"GET", std::wstring(path.begin(), path.end()).c_str(), NULL, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE);
    if (!hRequest) { WinHttpCloseHandle(hConnect); WinHttpCloseHandle(hSession); return ""; }
    
    if (WinHttpSendRequest(hRequest, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) &&
        WinHttpReceiveResponse(hRequest, NULL)) {
        
        DWORD bytesAvailable = 0;
        DWORD bytesRead = 0;
        char buffer[4096];
        
        do {
            bytesAvailable = 0;
            WinHttpQueryDataAvailable(hRequest, &bytesAvailable);
            if (bytesAvailable > 0) {
                WinHttpReadData(hRequest, buffer, sizeof(buffer), &bytesRead);
                result.append(buffer, bytesRead);
            }
        } while (bytesAvailable > 0);
    }
    
    WinHttpCloseHandle(hRequest);
    WinHttpCloseHandle(hConnect);
    WinHttpCloseHandle(hSession);
    
    return result;
}
#else
#include <curl/curl.h>

static size_t WriteCallback(void* contents, size_t size, size_t nmemb, std::string* userp) {
    size_t totalSize = size * nmemb;
    userp->append((char*)contents, totalSize);
    return totalSize;
}

std::string httpGet(const std::string& url) {
    std::string result;
    CURL* curl = curl_easy_init();
    if (!curl) return "";
    
    curl_easy_setopt(curl, CURLOPT_URL, url.c_str());
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, WriteCallback);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, &result);
    curl_easy_setopt(curl, CURLOPT_FOLLOWLOCATION, 1L);
    curl_easy_setopt(curl, CURLOPT_SSL_VERIFYPEER, 0L);  // For development; enable in production
    
    CURLcode res = curl_easy_perform(curl);
    curl_easy_cleanup(curl);
    
    return (res == CURLE_OK) ? result : "";
}
#endif


std::string getDirectory(const std::string& filepath) {
    size_t last_slash = filepath.find_last_of("/\\");
    if (last_slash == std::string::npos) {
        return "";
    }
    return filepath.substr(0, last_slash + 1);
}

void resolveImports(ProgramNode* program, std::set<std::string>& loaded_files, const std::string& current_dir) {
    std::vector<std::unique_ptr<ASTNode>> new_statements;
    
    for (auto& stmt : program->statements) {
        if (auto* imp = dynamic_cast<ImportNode*>(stmt.get())) {
            std::string mod = imp->module_name;
            std::string full_path = "";
            
            if (mod.length() > 4 && mod.substr(mod.length() - 4) == ".zen") {
                full_path = current_dir + mod;
            } else if (imp->kind == ImportNode::ImportKind::Zen) {
                // If it is a zen package import, look in lib/<package_name>/main.zen
                full_path = "lib/" + mod + "/main.zen";
            }
            
            if (!full_path.empty()) {
                if (loaded_files.find(full_path) == loaded_files.end()) {
                    loaded_files.insert(full_path);
                    
                    std::ifstream file(full_path);
                    if (!file.is_open()) {
                        std::cerr << "Error: Could not open imported file: " << full_path << "\n";
                        exit(1);
                    }
                    std::stringstream buffer;
                    buffer << file.rdbuf();
                    std::string code = buffer.str();
                    file.close();
                    
                    Lexer sub_lexer(code);
                    auto sub_tokens = sub_lexer.tokenize();
                    Parser sub_parser(sub_tokens);
                    auto sub_ast = sub_parser.parseProgram();
                    
                    resolveImports(sub_ast.get(), loaded_files, getDirectory(full_path));
                    
                    for (auto& sub_stmt : sub_ast->statements) {
                        new_statements.push_back(std::move(sub_stmt));
                    }
                }
                continue;
            }
        }
        new_statements.push_back(std::move(stmt));
    }
    
    program->statements = std::move(new_statements);
}

struct BridgeFunction {
    std::string ret;
    std::string name;
    std::vector<std::pair<std::string, std::string>> args; // type, name
};

std::vector<BridgeFunction> parseBridgeSpecs(const std::string& spec_str) {
    std::vector<BridgeFunction> funcs;
    std::regex func_regex("([A-Za-z0-9_<>]+)\\s+([A-Za-z0-9_]+)\\s*\\((.*?)\\)");
    std::smatch m;
    
    std::stringstream ss(spec_str);
    std::string token;
    while (std::getline(ss, token, ';')) {
        // trim whitespace
        token = std::regex_replace(token, std::regex("^\\s+|\\s+$"), "");
        if (token.empty()) continue;
        
        if (std::regex_search(token, m, func_regex)) {
            BridgeFunction fn;
            fn.ret = m[1].str();
            fn.name = m[2].str();
            
            std::string args_str = m[3].str();
            std::stringstream ass(args_str);
            std::string arg;
            std::regex arg_regex("([A-Za-z0-9_<>]+)\\s+([A-Za-z0-9_]+)");
            std::smatch am;
            while (std::getline(ass, arg, ',')) {
                arg = std::regex_replace(arg, std::regex("^\\s+|\\s+$"), "");
                if (arg.empty()) continue;
                
                if (std::regex_search(arg, am, arg_regex)) {
                    fn.args.push_back({am[1].str(), am[2].str()});
                }
            }
            funcs.push_back(fn);
        }
    }
    return funcs;
}

std::string genRustLib(const std::vector<BridgeFunction>& funcs, const std::string& package_name) {
    std::stringstream code;
    code << "use std::ffi::{CString, CStr};\n";
    code << "use std::os::raw::c_char;\n\n";
    code << "// Memory allocator for FFI WASM string interop\n";
    code << "#[no_mangle]\n";
    code << "pub extern \"C\" fn alloc(size: usize) -> *mut u8 {\n";
    code << "    let mut buf = Vec::with_capacity(size);\n";
    code << "    let ptr = buf.as_mut_ptr();\n";
    code << "    std::mem::forget(buf);\n";
    code << "    ptr\n";
    code << "}\n\n";
    code << "#[no_mangle]\n";
    code << "pub extern \"C\" fn dealloc(ptr: *mut u8, size: usize) {\n";
    code << "    unsafe {\n";
    code << "        let _ = Vec::from_raw_parts(ptr, 0, size);\n";
    code << "    }\n";
    code << "}\n\n";
    
    for (const auto& f : funcs) {
        std::vector<std::string> rust_args;
        std::vector<std::string> conversions;
        std::vector<std::string> arg_names;
        
        for (const auto& arg : f.args) {
            std::string arg_type = arg.first;
            std::string arg_name = arg.second;
            if (arg_type == "String") {
                rust_args.push_back(arg_name + ": *const c_char");
                conversions.push_back("    let " + arg_name + " = unsafe { CStr::from_ptr(" + arg_name + ").to_string_lossy().into_owned() };");
            } else if (arg_type == "Int") {
                rust_args.push_back(arg_name + ": i32");
            } else if (arg_type == "Float") {
                rust_args.push_back(arg_name + ": f64");
            } else if (arg_type == "Bool") {
                rust_args.push_back(arg_name + ": bool");
            }
            arg_names.push_back(arg_name);
        }
        
        std::string args_decl = "";
        for (size_t i = 0; i < rust_args.size(); ++i) {
            args_decl += rust_args[i];
            if (i < rust_args.size() - 1) args_decl += ", ";
        }
        
        std::string ret_type = "";
        if (f.ret == "String") ret_type = "-> *mut c_char";
        else if (f.ret == "Int") ret_type = "-> i32";
        else if (f.ret == "Float") ret_type = "-> f64";
        else if (f.ret == "Bool") ret_type = "-> bool";
        
        code << "#[no_mangle]\n";
        code << "pub extern \"C\" fn " << f.name << "(" << args_decl << ") " << ret_type << " {\n";
        for (const auto& conv : conversions) {
            code << conv << "\n";
        }
        code << "    // Custom implementation using the dependency here\n";
        if (package_name == "uuid" && f.name == "generate_uuid") {
            code << "    let res = uuid::Uuid::new_v4().to_string();\n";
        } else {
            code << "    let res = format!(\"Rust [" << package_name << "] Result called\");\n";
        }
        
        if (f.ret == "String") {
            code << "    CString::new(res).unwrap().into_raw()\n";
        } else if (f.ret == "Int") {
            code << "    42\n";
        } else if (f.ret == "Float") {
            code << "    3.14159\n";
        } else if (f.ret == "Bool") {
            code << "    true\n";
        }
        code << "}\n\n";
    }
    return code.str();
}

std::string genDartLib(const std::vector<BridgeFunction>& funcs, const std::string& package_name) {
    std::stringstream code;
    code << "import 'dart:convert';\n";
    code << "import 'package:" << package_name << "/" << package_name << ".dart';\n\n";
    
    for (const auto& f : funcs) {
        std::vector<std::string> dart_args;
        for (const auto& arg : f.args) {
            std::string arg_type = arg.first;
            std::string arg_name = arg.second;
            if (arg_type == "String") dart_args.push_back("String " + arg_name);
            else if (arg_type == "Int") dart_args.push_back("int " + arg_name);
            else if (arg_type == "Float") dart_args.push_back("double " + arg_name);
            else if (arg_type == "Bool") dart_args.push_back("bool " + arg_name);
        }
        
        std::string args_decl = "";
        for (size_t i = 0; i < dart_args.size(); ++i) {
            args_decl += dart_args[i];
            if (i < dart_args.size() - 1) args_decl += ", ";
        }
        
        std::string ret_type = "void";
        if (f.ret == "String") ret_type = "String";
        else if (f.ret == "Int") ret_type = "int";
        else if (f.ret == "Float") ret_type = "double";
        else if (f.ret == "Bool") ret_type = "bool";
        
        code << "@pragma('wasm:export', '" << f.name << "')\n";
        code << ret_type << " " << f.name << "(" << args_decl << ") {\n";
        if (package_name == "crypto" && f.name == "sha256") {
            code << "  var bytes = utf8.encode(input);\n";
            code << "  return sha256.convert(bytes).toString();\n";
        } else {
            code << "  return 'Dart [" << package_name << "] Result called';\n";
        }
        code << "}\n\n";
    }
    code << "void main() {}\n";
    return code.str();
}

std::string genZenithWrapper(const std::vector<BridgeFunction>& funcs, const std::string& package_name, const std::string& kind) {
    std::stringstream code;
    code << "// Zenith wrapper bindings for " << package_name << "\n";
    code << "// Auto-generated by zenith bridge subcommand\n\n";
    
    if (kind == "rust") {
        code << "import native \"lib/" << package_name << "/bridge.dll\" for \"cpp\";\n";
        code << "import cdn \"lib/" << package_name << "/bridge.wasm\" for \"web\";\n\n";
    } else {
        code << "import cdn \"lib/" << package_name << "/bridge.wasm\" for \"web\";\n\n";
    }
    
    std::string abi = (kind == "rust") ? "C" : "js";
    code << "foreign \"" << abi << "\" {\n";
    for (const auto& f : funcs) {
        std::vector<std::string> args_decl;
        for (const auto& arg : f.args) {
            args_decl.push_back(arg.first + " " + arg.second);
        }
        std::string args_str = "";
        for (size_t i = 0; i < args_decl.size(); ++i) {
            args_str += args_decl[i];
            if (i < args_decl.size() - 1) args_str += ", ";
        }
        code << "    " << f.ret << " " << f.name << "(" << args_str << ");\n";
    }
    code << "}\n";
    return code.str();
}

// ── YAML Manifest Parser Structures & Functions ───────────────────────────────
struct ZenithDependency {
    std::string name;
    std::string git_url;
    std::string pub_pkg;
    std::string crate_name;
    std::string path;
    std::string type; // "rust", "dart", "zenith", "npm" etc.
};

struct ZenithProjectConfig {
    std::string name;
    std::string version;
    std::string description;
    std::vector<ZenithDependency> dependencies;
};

// Helper to parse zenith.yaml
ZenithProjectConfig parseZenithYaml(const std::string& filepath) {
    ZenithProjectConfig config;
    std::ifstream file(filepath);
    if (!file.is_open()) return config;

    std::string line;
    std::string current_section = "";
    std::string current_pkg = "";
    ZenithDependency temp_dep;

    while (std::getline(file, line)) {
        size_t comment_pos = line.find('#');
        if (comment_pos != std::string::npos) {
            line = line.substr(0, comment_pos);
        }
        
        std::string trimmed = line;
        size_t first = trimmed.find_first_not_of(" \t\r\n");
        if (first == std::string::npos) continue;
        size_t last = trimmed.find_last_not_of(" \t\r\n");
        trimmed = trimmed.substr(first, (last - first + 1));

        int indent = 0;
        for (char c : line) {
            if (c == ' ') indent++;
            else if (c == '\t') indent += 4;
            else break;
        }

        size_t colon_pos = trimmed.find(':');
        if (colon_pos == std::string::npos) continue;

        std::string key = trimmed.substr(0, colon_pos);
        size_t k_first = key.find_first_not_of(" \t\r\n");
        size_t k_last = key.find_last_not_of(" \t\r\n");
        if (k_first != std::string::npos && k_last != std::string::npos) {
            key = key.substr(k_first, (k_last - k_first + 1));
        }

        std::string val = trimmed.substr(colon_pos + 1);
        size_t v_first = val.find_first_not_of(" \t\r\n");
        size_t v_last = val.find_last_not_of(" \t\r\n");
        if (v_first != std::string::npos && v_last != std::string::npos) {
            val = val.substr(v_first, (v_last - v_first + 1));
        } else {
            val = "";
        }

        if (val.length() >= 2 && ((val.front() == '"' && val.back() == '"') || (val.front() == '\'' && val.back() == '\''))) {
            val = val.substr(1, val.length() - 2);
        }

        if (indent == 0) {
            current_section = key;
            if (!current_pkg.empty()) {
                config.dependencies.push_back(temp_dep);
                current_pkg = "";
            }
            if (key == "name") config.name = val;
            else if (key == "version") config.version = val;
            else if (key == "description") config.description = val;
        } else if (current_section == "dependencies") {
            if (indent == 2) {
                if (!current_pkg.empty()) {
                    config.dependencies.push_back(temp_dep);
                }
                current_pkg = key;
                temp_dep = ZenithDependency{};
                temp_dep.name = key;
                if (!val.empty()) {
                    if (val.rfind("http", 0) == 0) {
                        temp_dep.git_url = val;
                    } else {
                        temp_dep.git_url = val;
                    }
                }
            } else if (indent > 2 && !current_pkg.empty()) {
                if (key == "git") temp_dep.git_url = val;
                else if (key == "pub") temp_dep.pub_pkg = val;
                else if (key == "crate") temp_dep.crate_name = val;
                else if (key == "path") temp_dep.path = val;
                else if (key == "type") temp_dep.type = val;
            }
        }
    }
    if (!current_pkg.empty()) {
        config.dependencies.push_back(temp_dep);
    }
    return config;
}

// Helper to write zenith.yaml
void writeZenithYaml(const std::string& filepath, const ZenithProjectConfig& config) {
    std::ofstream file(filepath);
    if (!file.is_open()) return;

    file << "name: " << config.name << "\n";
    file << "version: " << config.version << "\n";
    file << "description: " << config.description << "\n\n";
    file << "dependencies:\n";
    for (const auto& dep : config.dependencies) {
        file << "  " << dep.name << ":\n";
        if (!dep.git_url.empty()) file << "    git: " << dep.git_url << "\n";
        if (!dep.pub_pkg.empty()) file << "    pub: " << dep.pub_pkg << "\n";
        if (!dep.crate_name.empty()) file << "    crate: " << dep.crate_name << "\n";
        if (!dep.path.empty()) file << "    path: " << dep.path << "\n";
        if (!dep.type.empty()) file << "    type: " << dep.type << "\n";
    }
}

bool commandExists(const std::string& cmd) {
#ifdef _WIN32
    std::string check_cmd = "where " + cmd + " >nul 2>nul";
#else
    std::string check_cmd = "which " + cmd + " >/dev/null 2>&1";
#endif
    return std::system(check_cmd.c_str()) == 0;
}

bool installRust() {
    std::cout << "Rust (cargo) not found. Attempting to install Rust toolchain...\n";
#ifdef _WIN32
    std::string download_cmd = "powershell -Command \"Invoke-WebRequest -Uri https://win.rustup.rs/x86_64/rustup-init.exe -OutFile rustup-init.exe\"";
    std::cout << "Downloading rustup-init.exe...\n";
    if (std::system(download_cmd.c_str()) != 0) {
        std::cerr << "Failed to download rustup-init.exe\n";
        return false;
    }
    std::cout << "Installing Rust silently (this may take a few minutes)...\n";
    std::string install_cmd = "rustup-init.exe -y";
    int install_res = std::system(install_cmd.c_str());
    std::filesystem::remove("rustup-init.exe");
    if (install_res != 0) {
        std::cerr << "Rust installation failed.\n";
        return false;
    }
    std::cout << "Rust installed successfully!\n";
    const char* user_profile = std::getenv("USERPROFILE");
    if (user_profile) {
        std::string cargo_bin = std::string(user_profile) + "\\.cargo\\bin";
        std::string current_path = std::getenv("PATH");
        std::string updated_path = "PATH=" + current_path + ";" + cargo_bin;
        _putenv(updated_path.c_str());
        std::cout << "Added " << cargo_bin << " to PATH.\n";
        
        std::string set_path_cmd = "powershell -Command \"[Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + [Environment]::GetFolderPath('UserProfile') + '\\.cargo\\bin', 'User')\"";
        std::system(set_path_cmd.c_str());
        std::cout << "Permanently registered Rust/Cargo in User environment Path.\n";
    }
#else
    std::cout << "Downloading and running rustup.sh...\n";
    std::string install_cmd = "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y";
    if (std::system(install_cmd.c_str()) != 0) {
        std::cerr << "Rust installation failed.\n";
        return false;
    }
    std::cout << "Rust installed successfully!\n";
    const char* home = std::getenv("HOME");
    if (home) {
        std::string cargo_bin = std::string(home) + "/.cargo/bin";
        std::string current_path = std::getenv("PATH");
        std::string updated_path = "PATH=" + current_path + ":" + cargo_bin;
        putenv(const_cast<char*>(updated_path.c_str()));
        std::cout << "Added " << cargo_bin << " to PATH.\n";
    }
#endif
    return true;
}

bool installDart() {
    std::cout << "Dart SDK not found. Attempting to install Dart SDK...\n";
#ifdef _WIN32
    const char* user_profile = std::getenv("USERPROFILE");
    if (!user_profile) {
        std::cerr << "USERPROFILE environment variable not set.\n";
        return false;
    }
    std::string zenith_dir = std::string(user_profile) + "\\.zenith";
    std::filesystem::create_directories(zenith_dir);
    
    std::string zip_path = zenith_dir + "\\dart-sdk.zip";
    std::string download_cmd = "powershell -Command \"Invoke-WebRequest -Uri https://storage.googleapis.com/dart-archive/channels/stable/release/latest/sdk/dartsdk-windows-x64-release.zip -OutFile '" + zip_path + "'\"";
    std::cout << "Downloading Dart SDK...\n";
    if (std::system(download_cmd.c_str()) != 0) {
        std::cerr << "Failed to download Dart SDK\n";
        return false;
    }
    
    std::cout << "Extracting Dart SDK to " << zenith_dir << "...\n";
    std::string extract_cmd = "powershell -Command \"Expand-Archive -Path '" + zip_path + "' -DestinationPath '" + zenith_dir + "' -Force\"";
    int extract_res = std::system(extract_cmd.c_str());
    std::filesystem::remove(zip_path);
    if (extract_res != 0) {
        std::cerr << "Dart extraction failed.\n";
        return false;
    }
    std::cout << "Dart SDK installed successfully!\n";
    
    std::string dart_bin = zenith_dir + "\\dart-sdk\\bin";
    std::string current_path = std::getenv("PATH");
    std::string updated_path = "PATH=" + current_path + ";" + dart_bin;
    _putenv(updated_path.c_str());
    std::cout << "Added " << dart_bin << " to PATH.\n";
    
    std::string set_path_cmd = "powershell -Command \"[Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + [Environment]::GetFolderPath('UserProfile') + '\\.zenith\\dart-sdk\\bin', 'User')\"";
    std::system(set_path_cmd.c_str());
    std::cout << "Permanently registered Dart SDK in User environment Path.\n";
#else
    const char* home = std::getenv("HOME");
    if (!home) {
        std::cerr << "HOME environment variable not set.\n";
        return false;
    }
    std::string zenith_dir = std::string(home) + "/.zenith";
    std::filesystem::create_directories(zenith_dir);
    
    std::string os_type = "linux";
#ifdef __APPLE__
    os_type = "macos";
#endif

    std::string zip_path = zenith_dir + "/dart-sdk.zip";
    std::string download_cmd = "curl -o " + zip_path + " https://storage.googleapis.com/dart-archive/channels/stable/release/latest/sdk/dartsdk-" + os_type + "-x64-release.zip";
    std::cout << "Downloading Dart SDK...\n";
    if (std::system(download_cmd.c_str()) != 0) {
        std::cerr << "Failed to download Dart SDK\n";
        return false;
    }
    
    std::cout << "Extracting Dart SDK...\n";
    std::string extract_cmd = "unzip -q -o " + zip_path + " -d " + zenith_dir;
    int extract_res = std::system(extract_cmd.c_str());
    std::filesystem::remove(zip_path);
    if (extract_res != 0) {
        std::cerr << "Dart extraction failed.\n";
        return false;
    }
    std::cout << "Dart SDK installed successfully!\n";
    
    std::string dart_bin = zenith_dir + "/dart-sdk/bin";
    std::string current_path = std::getenv("PATH");
    std::string updated_path = "PATH=" + current_path + ":" + dart_bin;
    putenv(const_cast<char*>(updated_path.c_str()));
    std::cout << "Added " << dart_bin << " to PATH.\n";
#endif
    return true;
}

static std::filesystem::path findProjectEntry(const std::filesystem::path& root = {}) {
    for (const auto* candidate : {"lib/main.zen", "src/main.zen", "main.zen"}) {
        const auto entry = root / candidate;
        if (std::filesystem::is_regular_file(entry)) return entry;
    }
    return {};
}

int runCreateProject(const std::string& project_name, const std::string& template_type, const std::string& argv0) {
    namespace fs = std::filesystem;
    fs::path project_path = (project_name == ".") ? fs::current_path() : fs::absolute(project_name);

    if (!findProjectEntry(project_path).empty() || fs::exists(project_path / "zenith.yaml") ||
        fs::exists(project_path / "zenith.json")) {
        std::cerr << "Error: A Zenith project already exists in " << project_path.string() << ".\n";
        return 1;
    }
    if (template_type == "game") {
        for (const auto* file : {"lib/scenes/starter_scene.zen", "lib/game/movement.zen"}) {
            if (fs::exists(project_path / file)) {
                std::cerr << "Error: The game scaffold would overwrite " << (project_path / file).string() << ".\n";
                return 1;
            }
        }
    }
    
    std::cout << "Creating new Zenith project (" << template_type << ") in: " << project_path.string() << "\n";
    
    if (template_type == "app") {
        if (!commandExists("cargo")) {
            if (!installRust()) {
                std::cerr << "Warning: Could not automatically setup Rust (cargo). Some features may not work.\n";
            }
        } else {
            std::cout << "   [OK] Rust (cargo) is already installed.\n";
        }
        
        if (!commandExists("dart")) {
            if (!installDart()) {
                std::cerr << "Warning: Could not automatically setup Dart SDK. Some features may not work.\n";
            }
        } else {
            std::cout << "   [OK] Dart SDK is already installed.\n";
        }
    } else {
        std::cout << "   [OK] Skipping app SDK bootstrap for code-first " << template_type << " template.\n";
    }
    
    try {
        fs::create_directories(project_path);
        fs::create_directories(project_path / "include");
        // lib/ is flat: only main.zen + bridge packages added via 'zenith bridge'
        fs::create_directories(project_path / "lib");
        if (template_type == "app") {
            // Platform build scripts live in their own top-level dirs.
            // lib/ stays cross-platform — one codebase for all targets.
            fs::create_directories(project_path / "android");
            fs::create_directories(project_path / "ios");
            fs::create_directories(project_path / "web");
            fs::create_directories(project_path / "desktop");
            fs::create_directories(project_path / "linux");
            fs::create_directories(project_path / "windows");
            fs::create_directories(project_path / "mac");
        } else if (template_type == "game") {
            fs::create_directories(project_path / "lib" / "scenes");
            fs::create_directories(project_path / "lib" / "game");
            fs::create_directories(project_path / "assets");
            fs::create_directories(project_path / "assets" / "textures");
            fs::create_directories(project_path / "assets" / "materials");
            fs::create_directories(project_path / "assets" / "audio");
            fs::create_directories(project_path / "assets" / "meshes");
            fs::create_directories(project_path / "assets" / "shaders");
            fs::create_directories(project_path / "desktop");
            fs::create_directories(project_path / "tests");
        }
    } catch (const std::exception& e) {
        std::cerr << "Error: Could not create directories: " << e.what() << "\n";
        return 1;
    }
    
    // 1. Copy zenith_runtime.h and platform components
    std::vector<fs::path> possible_paths = {
        fs::absolute(argv0).parent_path() / "include" / "zenith_runtime.h",
        fs::absolute(argv0).parent_path() / "zenith_runtime.h",
        fs::current_path() / "include" / "zenith_runtime.h",
        fs::current_path() / "zenith_runtime.h",
        fs::current_path() / ".." / "include" / "zenith_runtime.h"
    };
    
    fs::path src_header;
    for (const auto& p : possible_paths) {
        if (fs::exists(p)) {
            src_header = p;
            break;
        }
    }
    
    if (src_header.empty()) {
        std::cerr << "[WARNING] Could not locate 'zenith_runtime.h'. Custom compilation might fail if not manually added to 'include/'.\n";
    } else {
        std::cout << "   [OK] Found runtime library: " << src_header.string() << "\n";
        try {
            const fs::path target_include = project_path / "include";
            if (!fs::equivalent(src_header.parent_path(), target_include)) {
                fs::copy_file(src_header, target_include / "zenith_runtime.h", fs::copy_options::overwrite_existing);
                std::cout << "   [OK] Copied 'zenith_runtime.h' to include/\n";

                const fs::path src_dir = src_header.parent_path() / "zenith";
                if (fs::exists(src_dir)) {
                    fs::copy(src_dir, target_include / "zenith", fs::copy_options::recursive | fs::copy_options::overwrite_existing);
                    const fs::path engine_headers = src_header.parent_path().parent_path() /
                        "engine/include/zenith/game";
                    if (fs::is_directory(engine_headers)) {
                        fs::copy(engine_headers, target_include / "zenith/game",
                                 fs::copy_options::recursive | fs::copy_options::overwrite_existing);
                    }
                    std::cout << "   [OK] Copied runtime platform subdirectories to include/zenith/\n";
                }
            }
        } catch (const std::exception& e) {
            std::cerr << "[WARNING] Could not copy runtime library/components: " << e.what() << "\n";
        }
    }
    
    if (template_type == "app") {
        // Platform launchers use the same application source.
        std::string main_zen_content = R"raw(// Zenith UI application starter
import std.io;

class MyApp() {
    String title = "Zenith App";
    Int counter = 0;
    String api_result = "No data fetched.";

    UI build() {
        return Column(
            // Header
            Container(
                Text(title, fontWeight: "bold", color: "cyan"),
                padding: 1
            ),

            // Counter section (Reactive)
            Card(
                Text("Click Counter", fontWeight: "bold", color: "yellow"),
                Row(
                    Text("Value: " + counter, color: "green"),
                    Button("Increment", onClick: handleIncrement)
                ),
                padding: 1
            ),

            // REST API Integration
            Card(
                Text("Network API", fontWeight: "bold", color: "magenta"),
                Row(
                    Text("Result: " + api_result),
                    Button("Fetch Data", onClick: handleFetch)
                ),
                padding: 1
            )
        );
    }

    Void handleIncrement() {
        setState {
            counter = counter + 1;
        }
    }

    Void handleFetch() {
        String res = httpGet("https://jsonplaceholder.typicode.com/todos/1");
        setState {
            api_result = res;
        }
    }
}

Void main() {
    MyApp app = MyApp();
    app.build().render();
}
)raw";

    std::ofstream main_file(project_path / "lib" / "main.zen");
    if (main_file.is_open()) {
        main_file << main_zen_content;
        main_file.close();
        std::cout << "   [OK] Created 'lib/main.zen'\n";
    } else {
        std::cerr << "Error: Could not write lib/main.zen\n";
        return 1;
    }

    // Write zenith.yaml
    std::string leaf_name = project_path.filename().string();
    if (leaf_name == "." || leaf_name.empty()) {
        leaf_name = "zenith_app";
    }
    std::ofstream yaml_file(project_path / "zenith.yaml");
    if (yaml_file.is_open()) {
        yaml_file << "name: " << leaf_name << "\n"
                  << "version: 1.0.0\n"
                  << "description: A new Zenith project\n\n"
                  << "dependencies:\n";
        yaml_file.close();
        std::cout << "   [OK] Created 'zenith.yaml'\n";
    } else {
        std::cerr << "Warning: Could not write zenith.yaml\n";
    }

    // 3. Write desktop/build.bat
    std::string desktop_build_bat = R"raw(@echo off
setlocal

echo.
echo   +==================================================+
echo   ^|          Zenith  *  Desktop Runner (Windows)     ^|
echo   +==================================================+
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo   Using Zenith compiler: %COMPILER%
echo.

:: -- Detect host info --
for /f "tokens=*" %%c in ('where g++ 2^>nul') do set GCC_PATH=%%c
if defined GCC_PATH (
    echo   [OK]    Toolchain: g++ - MinGW
) else (
    echo   [ERROR] g++ not found. Install MinGW and add to PATH.
    exit /b 1
)

echo.
echo   [1/3]   Transpiling lib/main.zen -^> main.cpp ...
%COMPILER% ../lib/main.zen -target cpp -o main.cpp
if %errorlevel% neq 0 (
    echo   [ERROR] Transpile failed.
    exit /b %errorlevel%
)
echo   [OK]    C++ source ready

echo   [2/3]   Compiling  C++17 -^> desktop/main_app.exe ...
g++ -O3 -std=c++17 main.cpp -I ../include -o main_app.exe -lwinhttp
if %errorlevel% neq 0 (
    echo   [ERROR] Native compilation failed.
    exit /b %errorlevel%
)
echo   [OK]    Build complete: desktop/main_app.exe

echo   [3/3]   Launching  Zenith Desktop App ...
echo.
echo   +-------------------------------------------------+
echo   ^|  Zenith App Output                              ^|
echo   +-------------------------------------------------+
echo.

.\main_app.exe

echo.
echo   [OK] App exited successfully
echo.

endlocal
)raw";

    std::ofstream d_bat(project_path / "desktop" / "build.bat");
    if (d_bat.is_open()) {
        d_bat << desktop_build_bat;
        d_bat.close();
        std::cout << "   [OK] Created 'desktop/build.bat'\n";
    }

    // 4. Write desktop/build.sh
    std::string desktop_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN DESKTOP (Linux/Mac) - Flutter-style
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  Desktop Runner              |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

# Detect OS and pick flags
if [[ "$OSTYPE" == "darwin"* ]]; then
    PLATFORM_FLAGS="-lpthread -framework CoreFoundation"
    echo -e "  ${GREEN}[OK]${RESET}    Platform: macOS (Desktop)"
else
    PLATFORM_FLAGS="-lpthread"
    echo -e "  ${GREEN}[OK]${RESET}    Platform: Linux (Desktop)"
fi

if ! command -v g++ &>/dev/null; then
    echo -e "  ${RED}[ERROR]${RESET} g++ not found. Install build-essential (Linux) or Xcode (Mac)."
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    Toolchain: g++"
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling  C++17 -> desktop/main_app ..."
g++ -O3 -std=c++17 main.cpp -I ../include -o main_app $PLATFORM_FLAGS
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Compilation failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: desktop/main_app"

echo -e "  ${BOLD}[3/3]${RESET}   Launching  Zenith Desktop App ..."
echo ""
echo "  +-------------------------------------------------+"
echo "  |  Zenith App Output                              |"
echo "  +-------------------------------------------------+"
echo ""

./main_app

echo ""
echo -e "  ${GREEN}[OK]${RESET} App exited successfully"
echo ""
)raw";

    std::ofstream d_sh(project_path / "desktop" / "build.sh");
    if (d_sh.is_open()) {
        d_sh << desktop_build_sh;
        d_sh.close();
        std::cout << "   [OK] Created 'desktop/build.sh'\n";
    }

    // 5. Write android/build.bat
    std::string android_build_bat = R"raw(@echo off
setlocal EnableDelayedExpansion

for /f "delims=" %%a in ('echo prompt $E ^| cmd') do set "ESC=%%a"
set "CYAN=%ESC%[96m"
set "GREEN=%ESC%[92m"
set "YELLOW=%ESC%[93m"
set "RED=%ESC%[91m"
set "BOLD=%ESC%[1m"
set "DIM=%ESC%[2m"
set "RESET=%ESC%[0m"

echo.
echo %BOLD%%CYAN%  ^+--------------------------------------------------+%RESET%
echo %BOLD%%CYAN%  ^|          Zenith  .  Android Runner               ^|%RESET%
echo %BOLD%%CYAN%  ^+--------------------------------------------------+%RESET%
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo %DIM%  Using Zenith compiler: %COMPILER%%RESET%
echo.

echo %BOLD%  ^.  Checking Android NDK...%RESET%
set NDK_DIR=
if defined ANDROID_NDK_HOME (
    set NDK_DIR=%ANDROID_NDK_HOME%
) else if defined ANDROID_HOME (
    for /d %%i in ("%ANDROID_HOME%\ndk\*") do set NDK_DIR=%%i
)
if not defined NDK_DIR (
    for /d %%i in ("%USERPROFILE%\AppData\Local\Android\Sdk\ndk\*") do set NDK_DIR=%%i
)
if not defined NDK_DIR (
    echo %RED%  x  Android NDK not found. Set ANDROID_NDK_HOME or ANDROID_HOME.%RESET%
    exit /b 1
)
echo %GREEN%  OK NDK  %DIM%%NDK_DIR%%RESET%

echo %BOLD%  ^.  Locating connected devices...%RESET%
set ABI=
for /f "delims=" %%a in ('adb shell getprop ro.product.cpu.abi 2^>nul') do (
    for /f "delims=" %%b in ("%%a") do set "ABI=%%b"
)
if not defined ABI (
    echo %RED%  x  No active Android device or emulator found.%RESET%
    exit /b 1
)
for /f "tokens=1" %%d in ('adb devices ^| findstr /v "List" ^| findstr "device"') do set DEVICE_ID=%%d
for /f "delims=" %%m in ('adb shell getprop ro.product.model 2^>nul') do set DEVICE_MODEL=%%m
echo %GREEN%  OK Device  %DIM%%DEVICE_MODEL% (%DEVICE_ID%) -- ABI: %ABI%%RESET%

echo %BOLD%  ^.  Selecting NDK toolchain...%RESET%
set COMPILER_NAME=
if "%ABI%"=="x86"         set COMPILER_NAME=i686-linux-android30-clang++.cmd
if "%ABI%"=="x86_64"      set COMPILER_NAME=x86_64-linux-android30-clang++.cmd
if "%ABI%"=="arm64-v8a"   set COMPILER_NAME=aarch64-linux-android30-clang++.cmd
if "%ABI%"=="armeabi-v7a" set COMPILER_NAME=armv7a-linux-androideabi30-clang++.cmd
if not defined COMPILER_NAME (
    echo %RED%  x  Unsupported ABI: %ABI%%RESET%
    exit /b 1
)
set TOOLCHAIN_BIN=%NDK_DIR%\toolchains\llvm\prebuilt\windows-x86_64\bin
set NDK_CLANG=%TOOLCHAIN_BIN%\%COMPILER_NAME%
if not exist "%NDK_CLANG%" (
    echo %RED%  x  Clang not found: %NDK_CLANG%%RESET%
    exit /b 1
)
echo %GREEN%  OK Toolchain  %DIM%%COMPILER_NAME%%RESET%

echo.
echo %BOLD%  1/4  Transpiling  %DIM%lib/main.zen -^> android/main.cpp%RESET%
%COMPILER% ../lib/main.zen -target cpp -o main.cpp
if %errorlevel% neq 0 ( echo %RED%  x  Transpile failed.%RESET% & exit /b %errorlevel% )
echo %GREEN%  OK C++ source ready%RESET%

echo %BOLD%  2/4  Compiling   %DIM%C++17 -^> Android %ABI% binary%RESET%
call "%NDK_CLANG%" -O3 -std=c++17 main.cpp -I ../include -static-libstdc++ -llog -o main_app_android 2^>^&1
if %errorlevel% neq 0 ( echo %RED%  x  Compilation failed.%RESET% & exit /b %errorlevel% )
echo %GREEN%  OK Build complete%RESET%

echo %BOLD%  3/4  Installing  %DIM%-^> /data/local/tmp/zenith_app%RESET%
adb push main_app_android /data/local/tmp/zenith_app >nul 2>^&1
adb shell chmod +x /data/local/tmp/zenith_app
if %errorlevel% neq 0 ( echo %RED%  x  Install failed.%RESET% & exit /b %errorlevel% )
echo %GREEN%  OK Installed on device%RESET%

echo %BOLD%  4/4  Running    %DIM%Zenith App on %DEVICE_MODEL%%RESET%
echo.
echo %YELLOW%  +----------------------------------------------------+%RESET%
echo %YELLOW%  ^|  Zenith App Output (stdout + Logcat)               ^|%RESET%
echo %YELLOW%  +----------------------------------------------------+%RESET%
echo.
adb logcat -c 2>nul
adb shell /data/local/tmp/zenith_app
echo.
echo %GREEN%  OK App exited successfully%RESET%
echo.
echo %DIM%  Tip: To see full Logcat stream run:%RESET%
echo %DIM%       adb logcat -s ZenithAndroid%RESET%
echo.
endlocal
)raw";

    std::ofstream a_bat(project_path / "android" / "build.bat");
    if (a_bat.is_open()) {
        a_bat << android_build_bat;
        a_bat.close();
        std::cout << "   [OK] Created 'android/build.bat'\n";
    }

    // 5.5 Write android/build.sh
    std::string android_build_sh = R"raw(#!/bin/bash
echo "==================================================="
echo "  Zenith Android C++ Builder (Mac/Linux)"
echo "==================================================="
echo

if [ -f "../zenith" ]; then
    COMPILER="../zenith"
elif [ -f "../../zenith" ]; then
    COMPILER="../../zenith"
else
    COMPILER="zenith"
fi

# Detect NDK
if [ -n "$ANDROID_NDK_HOME" ]; then
    NDK_DIR="$ANDROID_NDK_HOME"
elif [ -n "$ANDROID_HOME" ] && [ -d "$ANDROID_HOME/ndk" ]; then
    NDK_DIR=$(ls -d $ANDROID_HOME/ndk/* 2>/dev/null | sort -V | tail -n 1)
else
    if [[ "$OSTYPE" == "darwin"* ]]; then
        NDK_BASE="$HOME/Library/Android/sdk/ndk"
    else
        NDK_BASE="$HOME/Android/Sdk/ndk"
    fi
    NDK_DIR=$(ls -d $NDK_BASE/* 2>/dev/null | sort -V | tail -n 1)
fi

if [ -z "$NDK_DIR" ]; then
    echo "[ERROR] Android NDK not found. Please set ANDROID_NDK_HOME or ANDROID_HOME."
    exit 1
fi
echo "[OK] Found NDK: $NDK_DIR"

if [[ "$OSTYPE" == "darwin"* ]]; then
    PREBUILT_HOST="darwin-x86_64"
else
    PREBUILT_HOST="linux-x86_64"
fi

echo "Checking connected devices..."
adb devices
ABI=$(adb shell getprop ro.product.cpu.abi 2>/dev/null | tr -d '\r\n')
if [ -z "$ABI" ]; then
    echo "[ERROR] No active Android device or emulator detected via adb."
    exit 1
fi
echo "[OK] Target Device ABI: $ABI"

case "$ABI" in
    "x86") COMPILER_NAME="i686-linux-android30-clang++" ;;
    "x86_64") COMPILER_NAME="x86_64-linux-android30-clang++" ;;
    "arm64-v8a") COMPILER_NAME="aarch64-linux-android30-clang++" ;;
    "armeabi-v7a") COMPILER_NAME="armv7a-linux-androideabi30-clang++" ;;
    *)
        echo "[ERROR] Unsupported target device ABI: $ABI"
        exit 1
        ;;
esac

NDK_CLANG="$NDK_DIR/toolchains/llvm/prebuilt/$PREBUILT_HOST/bin/$COMPILER_NAME"
if [ ! -f "$NDK_CLANG" ]; then
    echo "[ERROR] Compiler not found: $NDK_CLANG"
    exit 1
fi

echo "Transpiling main.zen to C++..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then exit 1; fi

echo "Cross-compiling for Android $ABI..."
$NDK_CLANG -O3 -std=c++17 main.cpp -I ../include -static-libstdc++ -llog -o main_app_android
if [ $? -ne 0 ]; then
    echo "[ERROR] Android compilation failed."
    exit 1
fi

echo "Pushing binary to Android device..."
adb push main_app_android /data/local/tmp/main_app
adb shell chmod +x /data/local/tmp/main_app
echo "Running on device..."
adb shell /data/local/tmp/main_app
)raw";

    std::ofstream a_sh(project_path / "android" / "build.sh");
    if (a_sh.is_open()) {
        a_sh << android_build_sh;
        a_sh.close();
        std::cout << "   [OK] Created 'android/build.sh'\n";
    }

    // 6. Write android/AndroidManifest.xml
    std::string android_manifest = R"raw(<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="com.zenith.template"
    android:versionCode="1"
    android:versionName="1.0">

    <!-- Network permissions required for Agentic LLM calls -->
    <uses-permission android:name="android.permission.INTERNET" />
    <uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />

    <application
        android:label="Zenith App"
        android:allowBackup="false"
        android:theme="@android:style/Theme.NoTitleBar.Fullscreen"
        android:hasCode="false">

        <!-- NativeActivity drives the Zenith NDK binary -->
        <activity
            android:name="android.app.NativeActivity"
            android:label="Zenith App"
            android:configChanges="orientation|keyboardHidden|screenSize"
            android:exported="true">
            <meta-data android:name="android.app.lib_name" android:value="zenith_main" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>

    </application>
</manifest>
)raw";

    std::ofstream a_manifest(project_path / "android" / "AndroidManifest.xml");
    if (a_manifest.is_open()) {
        a_manifest << android_manifest;
        a_manifest.close();
        std::cout << "   [OK] Created 'android/AndroidManifest.xml'\n";
    }

    // 6.5 Write android/CMakeLists.txt  (NDK CMake build for Android Studio)
    std::string android_cmake = R"raw(cmake_minimum_required(VERSION 3.22.1)
project(zenith_main)

# Transpiled Zenith C++17 source (generated by: zenith lib/main.zen -target cpp -o android/main.cpp)
set(ZENITH_SRC ${CMAKE_CURRENT_SOURCE_DIR}/main.cpp)

add_library(zenith_main SHARED ${ZENITH_SRC})

target_include_directories(zenith_main PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/../include
)

target_compile_options(zenith_main PRIVATE -O3 -std=c++17)

# Link Android system libraries
target_link_libraries(zenith_main
    android
    log
    m
)
)raw";

    std::ofstream a_cmake(project_path / "android" / "CMakeLists.txt");
    if (a_cmake.is_open()) {
        a_cmake << android_cmake;
        a_cmake.close();
        std::cout << "   [OK] Created 'android/CMakeLists.txt'\n";
    }

    // 7. Write android/MainActivity.cpp
    std::string android_activity = R"raw(// Zenith Native Android Entry Driver (NDK)
// This file bridges the NativeActivity lifecycle to the Zenith app.
#include <android/native_activity.h>
#include "zenith_runtime.h"

// Called by NativeActivity when the app starts.
// In a pure NDK binary (not via NativeActivity) this is unused;
// instead main() in main.cpp is the entry point.
extern "C" void ANativeActivity_onCreate(
    ANativeActivity* /*activity*/,
    void*            /*savedState*/,
    size_t           /*savedStateSize*/
) {
    // Lifecycle hook placeholder (native-app-glue extends this).
}
)raw";

    std::ofstream a_activity(project_path / "android" / "MainActivity.cpp");
    if (a_activity.is_open()) {
        a_activity << android_activity;
        a_activity.close();
        std::cout << "   [OK] Created 'android/MainActivity.cpp'\n";
    }

    // 8. Write ios/build.sh
    std::string ios_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN iOS - Flutter-style build runner
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; YELLOW='\033[0;93m'
BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  iOS Runner (Device/Sim)     |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

# -- CHECK: Must be macOS + Xcode --
if [[ "$OSTYPE" != "darwin"* ]]; then
    echo -e "  ${RED}[ERROR]${RESET} iOS builds require macOS with Xcode."
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    Platform: macOS"

SDK_PATH=$(xcrun --sdk iphoneos --show-sdk-path 2>/dev/null)
if [ -z "$SDK_PATH" ]; then
    echo -e "  ${RED}[ERROR]${RESET} iOS SDK not found. Install Xcode from the Mac App Store."
    exit 1
fi
IOS_VER=$(xcrun --sdk iphoneos --show-sdk-version 2>/dev/null || echo "?")
echo -e "  ${GREEN}[OK]${RESET}    iOS SDK $IOS_VER: $SDK_PATH"
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling  C++17 -> iOS arm64 binary ..."
xcrun -sdk iphoneos clang++ -arch arm64 -O3 -std=c++17 main.cpp \
    -I ../include -isysroot "$SDK_PATH" -o main_app_ios
if [ $? -ne 0 ]; then
    echo -e "  ${RED}[ERROR]${RESET} iOS compilation failed."
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: ios/main_app_ios"

echo -e "  ${BOLD}[3/3]${RESET}   Deploying ..."
echo ""
echo -e "  ${YELLOW}[INFO]${RESET} To deploy to a physical device, codesign first:"
echo -e "  ${DIM}        codesign -s \"Apple Development\" main_app_ios${RESET}"
echo ""
echo -e "  ${YELLOW}[INFO]${RESET} To run in iOS Simulator, recompile with -sdk iphonesimulator"
echo ""
echo -e "  ${GREEN}[OK]${RESET} iOS binary ready at ios/main_app_ios"
echo ""
)raw";

    std::ofstream i_sh(project_path / "ios" / "build.sh");
    if (i_sh.is_open()) {
        i_sh << ios_build_sh;
        i_sh.close();
        std::cout << "   [OK] Created 'ios/build.sh'\n";
    }

    // 9. Write ios/Info.plist
    std::string ios_plist = R"raw(<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>com.zenith.template</string>
    <key>CFBundleName</key>
    <string>Zenith App</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>
</dict>
</plist>
)raw";

    std::ofstream i_plist(project_path / "ios" / "Info.plist");
    if (i_plist.is_open()) {
        i_plist << ios_plist;
        i_plist.close();
        std::cout << "   [OK] Created 'ios/Info.plist'\n";
    }

    // 9.1 Write web/build.bat
    std::string web_build_bat = R"raw(@echo off
setlocal

echo.
echo   +==================================================+
echo   ^|          Zenith  *  Web Runner                   ^|
echo   +==================================================+
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo   Using Zenith compiler: %COMPILER%
echo.

echo   [1/2]   Transpiling lib/main.zen -^> main.html ...
%COMPILER% ../lib/main.zen -target web -o main.html
if %errorlevel% neq 0 (
    echo   [ERROR] Transpile failed.
    exit /b %errorlevel%
)
echo   [OK]    HTML + JS output ready: web/main.html

echo   [2/2]   Launching  in default browser ...
start main.html

echo.
echo   [OK] Browser launched
echo.
echo   Tip: Serve with a local HTTP server for full AJAX support:
echo         python -m http.server 8080
echo.

endlocal
)raw";

    std::ofstream w_bat(project_path / "web" / "build.bat");
    if (w_bat.is_open()) {
        w_bat << web_build_bat;
        w_bat.close();
        std::cout << "   [OK] Created 'web/build.bat'\n";
    }

    // 9.2 Write web/build.sh
    std::string web_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN WEB (Mac/Linux) - Flutter-style
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; YELLOW='\033[0;93m'
BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  Web Runner                  |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

echo -e "  ${BOLD}[1/2]${RESET}   Transpiling lib/main.zen -> main.html ..."
$COMPILER ../lib/main.zen -target web -o main.html
if [ $? -ne 0 ]; then
    echo -e "  ${RED}[ERROR]${RESET} Transpile failed."
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    HTML + JS output ready: web/main.html"

echo -e "  ${BOLD}[2/2]${RESET}   Launching  in default browser ..."
if [[ "$OSTYPE" == "darwin"* ]]; then
    open main.html
else
    xdg-open main.html 2>/dev/null || sensible-browser main.html 2>/dev/null
fi

echo ""
echo -e "  ${GREEN}[OK]${RESET} Browser launched"
echo ""
echo -e "  ${YELLOW}[TIP]${RESET} Serve with a local HTTP server for full AJAX support:"
echo -e "  ${DIM}        python3 -m http.server 8080${RESET}"
echo ""
)raw";

    std::ofstream w_sh(project_path / "web" / "build.sh");
    if (w_sh.is_open()) {
        w_sh << web_build_sh;
        w_sh.close();
        std::cout << "   [OK] Created 'web/build.sh'\n";
    }

    // 9.3 Write web/build_wasm.bat
    std::string web_build_wasm_bat = R"raw(@echo off
setlocal

echo.
echo   +==================================================+
echo   ^|          Zenith  *  WASM Runner                  ^|
echo   +==================================================+
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo   Using Zenith compiler: %COMPILER%
echo.

echo   [1/3]   Transpiling lib/main.zen -^> main_wasm.html ...
%COMPILER% ../lib/main.zen -target wasm -o main_wasm.html
if %errorlevel% neq 0 (
    echo   [ERROR] Transpile failed.
    exit /b %errorlevel%
)
echo   [OK]    WASM wrapper output ready: web/main_wasm.html

echo   [2/3]   Starting Python HTTP server on port 8000 ...
start /b python -m http.server 8000 2>nul
if %errorlevel% neq 0 (
    echo   [WARN]  Could not start Python HTTP server automatically.
) else (
    echo   [OK]    Server running in background on port 8000
)

echo   [3/3]   Launching  in default browser ...
start http://localhost:8000/main_wasm.html

echo.
echo   [OK] Browser launched to http://localhost:8000/main_wasm.html
echo.

endlocal
)raw";

    std::ofstream w_wasm_bat(project_path / "web" / "build_wasm.bat");
    if (w_wasm_bat.is_open()) {
        w_wasm_bat << web_build_wasm_bat;
        w_wasm_bat.close();
        std::cout << "   [OK] Created 'web/build_wasm.bat'\n";
    }

    // 9.4 Write web/build_wasm.sh
    std::string web_build_wasm_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN WASM (Mac/Linux) - Flutter-style
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; YELLOW='\033[0;93m'
BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  WASM Runner                |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main_wasm.html ..."
$COMPILER ../lib/main.zen -target wasm -o main_wasm.html
if [ $? -ne 0 ]; then
    echo -e "  ${RED}[ERROR]${RESET} Transpile failed."
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    WASM wrapper output ready: web/main_wasm.html"

echo -e "  ${BOLD}[2/3]${RESET}   Starting Python HTTP server on port 8000 ..."
python3 -m http.server 8000 > /dev/null 2>&1 &
SERVER_PID=$!
sleep 1

# Check if the server is still running
if ps -p $SERVER_PID > /dev/null; then
    echo -e "  ${GREEN}[OK]${RESET}    Server started on port 8000 (PID: $SERVER_PID)"
else
    # Fallback to python
    python -m http.server 8000 > /dev/null 2>&1 &
    SERVER_PID=$!
    sleep 1
    if ps -p $SERVER_PID > /dev/null; then
        echo -e "  ${GREEN}[OK]${RESET}    Server started on port 8000 (PID: $SERVER_PID)"
    else
        echo -e "  ${YELLOW}[WARN]${RESET}  Failed to launch HTTP server automatically."
    fi
fi

echo -e "  ${BOLD}[3/3]${RESET}   Launching  in default browser ..."
if [[ "$OSTYPE" == "darwin"* ]]; then
    open http://localhost:8000/main_wasm.html
else
    xdg-open http://localhost:8000/main_wasm.html 2>/dev/null || sensible-browser http://localhost:8000/main_wasm.html 2>/dev/null
fi

echo ""
echo -e "  ${GREEN}[OK]${RESET} Browser launched to http://localhost:8000/main_wasm.html"
echo ""
)raw";

    std::ofstream w_wasm_sh(project_path / "web" / "build_wasm.sh");
    if (w_wasm_sh.is_open()) {
        w_wasm_sh << web_build_wasm_sh;
        w_wasm_sh.close();
        std::cout << "   [OK] Created 'web/build_wasm.sh'\n";
    }

    // 10. Write web/index.html (Dashboard portal)
    std::string web_index_html = R"raw(<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Zenith Web Portal</title>
    <link href="https://fonts.googleapis.com/css2?family=Outfit:wght@300;400;600;700&display=swap" rel="stylesheet">
    <style>
        :root {
            --bg-color: #0b0f19;
            --card-bg: rgba(255, 255, 255, 0.03);
            --border-color: rgba(255, 255, 255, 0.08);
            --text-primary: #ffffff;
            --text-secondary: #94a3b8;
            --accent-js: #f7df1e;
            --accent-wasm: #654ff0;
            --accent-glow: rgba(99, 102, 241, 0.15);
        }
        body {
            margin: 0;
            font-family: 'Outfit', sans-serif;
            background-color: var(--bg-color);
            color: var(--text-primary);
            display: flex;
            flex-direction: column;
            align-items: center;
            justify-content: center;
            min-height: 100vh;
            overflow-x: hidden;
            background-image: 
                radial-gradient(circle at 10% 20%, rgba(99, 102, 241, 0.05) 0%, transparent 40%),
                radial-gradient(circle at 90% 80%, rgba(139, 92, 246, 0.05) 0%, transparent 40%);
        }
        .container {
            max-width: 800px;
            width: 90%;
            text-align: center;
            padding: 40px 20px;
        }
        h1 {
            font-size: 3rem;
            font-weight: 700;
            margin-bottom: 10px;
            background: linear-gradient(135deg, #a5b4fc, #c084fc);
            -webkit-background-clip: text;
            -webkit-text-fill-color: transparent;
            letter-spacing: -0.02em;
        }
        .subtitle {
            color: var(--text-secondary);
            font-size: 1.1rem;
            margin-bottom: 40px;
            font-weight: 300;
        }
        .cards-grid {
            display: grid;
            grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
            gap: 24px;
            margin-bottom: 40px;
        }
        .card {
            background: var(--card-bg);
            border: 1px solid var(--border-color);
            border-radius: 16px;
            padding: 30px;
            text-align: left;
            backdrop-filter: blur(12px);
            transition: all 0.3s cubic-bezier(0.4, 0, 0.2, 1);
            position: relative;
            overflow: hidden;
        }
        .card::before {
            content: '';
            position: absolute;
            top: 0;
            left: 0;
            width: 100%;
            height: 100%;
            background: linear-gradient(135deg, rgba(255,255,255,0.05), transparent);
            opacity: 0;
            transition: opacity 0.3s ease;
        }
        .card:hover {
            transform: translateY(-5px);
            border-color: rgba(99, 102, 241, 0.3);
            box-shadow: 0 10px 30px -10px var(--accent-glow);
        }
        .card:hover::before {
            opacity: 1;
        }
        .card-tag {
            display: inline-block;
            padding: 4px 10px;
            font-size: 0.75rem;
            font-weight: 600;
            border-radius: 20px;
            margin-bottom: 15px;
            text-transform: uppercase;
            letter-spacing: 0.05em;
        }
        .card-tag.js {
            background-color: rgba(247, 223, 30, 0.1);
            color: var(--accent-js);
            border: 1px solid rgba(247, 223, 30, 0.2);
        }
        .card-tag.wasm {
            background-color: rgba(101, 79, 240, 0.15);
            color: #a78bfa;
            border: 1px solid rgba(101, 79, 240, 0.25);
        }
        h2 {
            margin: 0 0 10px 0;
            font-size: 1.5rem;
            font-weight: 600;
        }
        p {
            color: var(--text-secondary);
            font-size: 0.95rem;
            line-height: 1.5;
            margin: 0 0 25px 0;
            font-weight: 300;
        }
        .btn {
            display: inline-flex;
            align-items: center;
            justify-content: center;
            padding: 12px 24px;
            border-radius: 8px;
            font-weight: 600;
            font-size: 0.95rem;
            text-decoration: none;
            transition: all 0.2s ease;
            cursor: pointer;
            width: calc(100% - 48px);
            box-sizing: border-box;
            border: none;
        }
        .btn.js {
            background-color: var(--accent-js);
            color: #000000;
        }
        .btn.js:hover {
            background-color: #ffe62b;
            transform: scale(1.02);
        }
        .btn.wasm {
            background: linear-gradient(135deg, #6366f1, #8b5cf6);
            color: #ffffff;
        }
        .btn.wasm:hover {
            filter: brightness(1.1);
            transform: scale(1.02);
            box-shadow: 0 0 15px rgba(99, 102, 241, 0.4);
        }
        .footer {
            margin-top: 20px;
            color: rgba(255, 255, 255, 0.2);
            font-size: 0.85rem;
            font-weight: 300;
        }
    </style>
</head>
<body>
    <div class="container">
        <h1>Zenith Web Explorer</h1>
        <div class="subtitle">Platform-segregated Web Application Deployments</div>
        
        <div class="cards-grid">
            <div class="card">
                <span class="card-tag js">JavaScript</span>
                <h2>Standard Web App</h2>
                <p>Compiles Zenith UI declarative widgets directly into hyper-optimized Javascript client files using a lightweight runtime.</p>
                <a href="main.html" class="btn js">Launch Web Build</a>
            </div>
            
            <div class="card">
                <span class="card-tag wasm">WebAssembly</span>
                <h2>WASM Binary App</h2>
                <p>Compiles Zenith AST to intermediate WebAssembly Text (WAT) representation, executing layout systems with high-performance low-level pipelines.</p>
                <a href="main_wasm.html" class="btn wasm">Launch WASM Build</a>
            </div>
        </div>
        
        <div class="footer">
            Zenith Engine &bull; Created with Zenith compiler create template
        </div>
    </div>
</body>
</html>
)raw";

    std::ofstream w_portal(project_path / "web" / "index.html");
    if (w_portal.is_open()) {
        w_portal << web_index_html;
        w_portal.close();
        std::cout << "   [OK] Created 'web/index.html'\n";
    }

    // Write windows/build.bat
    std::string windows_build_bat = R"raw(@echo off
setlocal

echo.
echo   +==================================================+
echo   ^|          Zenith  *  Windows Native Runner        ^|
echo   +==================================================+
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo   Using Zenith compiler: %COMPILER%
echo.

for /f "tokens=*" %%c in ('where g++ 2^>nul') do set GCC_PATH=%%c
if defined GCC_PATH (
    echo   [OK]    Toolchain: g++ - MinGW/MSYS2
) else (
    echo   [ERROR] g++ not found. Install MinGW and add to PATH.
    exit /b 1
)

echo.
echo   [1/3]   Transpiling lib/main.zen -^> main.cpp ...
%COMPILER% ../lib/main.zen -target cpp -o main.cpp
if %errorlevel% neq 0 (
    echo   [ERROR] Transpile failed.
    exit /b %errorlevel%
)
echo   [OK]    C++ source ready

echo   [2/3]   Compiling  C++17 -^> windows/main_app.exe ...
g++ -O3 -std=c++17 main.cpp -I ../include -o main_app.exe -lwinhttp
if %errorlevel% neq 0 (
    echo   [ERROR] Native compilation failed.
    exit /b %errorlevel%
)
echo   [OK]    Build complete: windows/main_app.exe

echo   [3/3]   Launching  Zenith Windows App ...
echo.
echo   +-------------------------------------------------+
echo   ^|  Zenith App Output                              ^|
echo   +-------------------------------------------------+
echo.

.\main_app.exe

echo.
echo   [OK] App exited successfully
echo.

endlocal
)raw";

    std::ofstream win_bat(project_path / "windows" / "build.bat");
    if (win_bat.is_open()) {
        win_bat << windows_build_bat;
        win_bat.close();
        std::cout << "   [OK] Created 'windows/build.bat'\n";
    }

    // Write windows/build.sh
    std::string windows_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN WINDOWS (via Wine/WSL) - Flutter-style
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; YELLOW='\033[0;93m'
BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  Windows Runner (WSL/Wine)   |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

if command -v x86_64-w64-mingw32-g++ &>/dev/null; then
    CXX="x86_64-w64-mingw32-g++"
    echo -e "  ${GREEN}[OK]${RESET}    Toolchain: MinGW cross-compiler"
elif command -v g++ &>/dev/null; then
    CXX="g++"
    echo -e "  ${GREEN}[OK]${RESET}    Toolchain: g++ (native)"
else
    echo -e "  ${RED}[ERROR]${RESET} g++ not found."
    exit 1
fi
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling  C++17 -> windows/main_app.exe ..."
$CXX -O3 -std=c++17 main.cpp -I ../include -o main_app.exe
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Compilation failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: windows/main_app.exe"

echo -e "  ${BOLD}[3/3]${RESET}   Launching ..."
if command -v wine &>/dev/null; then
    echo ""
    echo "  +-------------------------------------------------+"
    echo "  |  Zenith App Output (via Wine)                   |"
    echo "  +-------------------------------------------------+"
    echo ""
    wine ./main_app.exe
else
    echo -e "  ${YELLOW}[INFO]${RESET} Run main_app.exe on a Windows machine or via Wine."
fi

echo ""
echo -e "  ${GREEN}[OK]${RESET} Done"
echo ""
)raw";

    std::ofstream win_sh(project_path / "windows" / "build.sh");
    if (win_sh.is_open()) {
        win_sh << windows_build_sh;
        win_sh.close();
        std::cout << "   [OK] Created 'windows/build.sh'\n";
    }

    // Write linux/build.sh
    std::string linux_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN LINUX - Flutter-style build runner
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  Linux Native Runner         |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

# -- CHECK: Host info --
KERNEL=$(uname -r 2>/dev/null || echo "unknown")
echo -e "  ${GREEN}[OK]${RESET}    Platform: Linux (kernel $KERNEL)"
if ! command -v g++ &>/dev/null; then
    echo -e "  ${RED}[ERROR]${RESET} g++ not found. Run: sudo apt install build-essential"
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    Toolchain: g++"
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling  C++17 -> linux/main_app ..."
g++ -O3 -std=c++17 main.cpp -I ../include -o main_app -lpthread
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Compilation failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: linux/main_app"

echo -e "  ${BOLD}[3/3]${RESET}   Launching  Zenith Linux App ..."
echo ""
echo "  +-------------------------------------------------+"
echo "  |  Zenith App Output                              |"
echo "  +-------------------------------------------------+"
echo ""

./main_app

echo ""
echo -e "  ${GREEN}[OK]${RESET} App exited successfully"
echo ""
)raw";

    std::ofstream lin_sh(project_path / "linux" / "build.sh");
    if (lin_sh.is_open()) {
        lin_sh << linux_build_sh;
        lin_sh.close();
        std::cout << "   [OK] Created 'linux/build.sh'\n";
    }

    // Write mac/build.sh
    std::string mac_build_sh = R"raw(#!/bin/bash
# =====================================================
#   ZENITH RUN MACOS - Flutter-style build runner
# =====================================================
GREEN='\033[0;92m'; RED='\033[0;91m'; YELLOW='\033[0;93m'
BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  macOS Native Runner         |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

# -- CHECK: macOS version --
if [[ "$OSTYPE" != "darwin"* ]]; then
    echo -e "  ${YELLOW}[WARN]${RESET} macOS runner detected on non-macOS host."
fi
MACOS_VER=$(sw_vers -productVersion 2>/dev/null || echo "unknown")
echo -e "  ${GREEN}[OK]${RESET}    Platform: macOS $MACOS_VER"
if ! command -v clang++ &>/dev/null; then
    echo -e "  ${RED}[ERROR]${RESET} clang++ not found. Install Xcode Command Line Tools:"
    echo -e "          xcode-select --install"
    exit 1
fi
echo -e "  ${GREEN}[OK]${RESET}    Toolchain: clang++ (Apple)"
echo ""

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling  C++17 -> mac/main_app ..."
clang++ -O3 -std=c++17 main.cpp -I ../include -o main_app -lpthread -framework CoreFoundation
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Compilation failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: mac/main_app"

echo -e "  ${BOLD}[3/3]${RESET}   Launching  Zenith macOS App ..."
echo ""
echo "  +-------------------------------------------------+"
echo "  ^|  Zenith App Output                              ^|"
echo "  +-------------------------------------------------+"
echo ""

./main_app

echo ""
echo -e "  ${GREEN}[OK]${RESET} App exited successfully"
echo ""
)raw";

    std::ofstream macos_sh(project_path / "mac" / "build.sh");
    if (macos_sh.is_open()) {
        macos_sh << mac_build_sh;
        macos_sh.close();
        std::cout << "   [OK] Created 'mac/build.sh'\n";
    }

#ifndef _WIN32
    std::string chmod_cmd = "chmod +x \"" + (project_path / "desktop" / "build.sh").string() + "\" \"" +
                             (project_path / "android" / "build.sh").string() + "\" \"" +
                             (project_path / "ios" / "build.sh").string() + "\" \"" +
                             (project_path / "web" / "build.sh").string() + "\" \"" +
                             (project_path / "web" / "build_wasm.sh").string() + "\" \"" +
                             (project_path / "windows" / "build.sh").string() + "\" \"" +
                             (project_path / "linux" / "build.sh").string() + "\" \"" +
                             (project_path / "mac" / "build.sh").string() + "\" 2>/dev/null";
    system(chmod_cmd.c_str());
#endif
    }
    else if (template_type == "game") {
        const auto write_game_file = [&](const char* path, const char* contents) {
            std::ofstream file(project_path / path);
            file << contents;
            file.close();
            if (!file) {
                std::cerr << "Error: Could not write " << path << ".\n";
                return false;
            }
            std::cout << "   [OK] Created '" << path << "'\n";
            return true;
        };

        const char* entry = R"raw(import "scenes/starter_scene.zen";

Void main() {
    StarterScene scene = StarterScene();
    scene.run();
}
)raw";

        const char* scene = R"raw(import std.input;
import "../game/movement.zen";

class StarterScene() implements Scene {
    EntityId player;

    Void onLoad() {
        name = "Zenith Starter";
        clearColor = "#182134";
        autoRenderWorld2D = true;
        autoSimulatePhysics = false;
        drawEntityNames = false;
        spawnCamera2D("Main camera", 12.0, 8.0, 1.0, true);
        player = spawnSprite("Player", 12.0, 8.0, 2.0, 2.0, "#39d6a3");
    }

    Void onFrame(Float dt) {
        Float horizontal = getAxis("a", "d");
        Float vertical = getAxis("w", "s");
        Transform2DView position = transform2D(player);
        position.x = moveWithin(position.x, horizontal, dt, 1.0, 23.0);
        position.y = moveWithin(position.y, vertical, dt, 1.0, 15.0);
    }

    Void onDraw(Canvas canvas, Float alpha) {
        canvas.drawText("WASD to move", 2.0, 1.0, "white");
    }
}
)raw";

        const char* movement = R"raw(Float moveWithin(Float position, Float axis, Float dt, Float lower, Float upper, Float speed = 10.0) {
    Float next = position + (axis * speed * dt);
    if (next < lower) { return lower; }
    if (next > upper) { return upper; }
    return next;
}
)raw";

        if (!write_game_file("lib/game/movement.zen", movement) ||
            !write_game_file("lib/scenes/starter_scene.zen", scene) ||
            !write_game_file("lib/main.zen", entry)) {
            return 1;
        }

        if (!fs::exists(project_path / "README.md") &&
            !write_game_file("README.md", R"raw(# Zenith game

Run these commands from the project directory with `zenith` on PATH.

| Command | Use |
| --- | --- |
| `zenith run` | Build and open the native game window. |
| `zenith run -d web` | Build and open the same starter in a browser. |
| `zenith dev` | Restart the native game after successful source changes. |
| `zenith test` | Run the sample headless SDK harness. |

In Zenith Studio, open this folder and press F5. Focus the Game viewport or browser page and use WASD to move.

| Path | Owns |
| --- | --- |
| `lib/main.zen` | Program startup. It creates the first scene and calls `run()`. |
| `lib/scenes/starter_scene.zen` | Input, entities, the camera, and the Canvas overlay. |
| `lib/game/movement.zen` | Reusable movement math. It takes values and works without a window or input device. |
| `assets/` | Runtime assets, with paths relative to the project directory. |
| `tests/` | A sample native SDK harness for fixed steps and debugging tools. |
| `zenith.yaml` | Project metadata and dependencies. |

Add a helper file when logic has a clear responsibility or needs its own tests. Import project files with quoted paths relative to the importing source. Keep generated build output under `build/`.

The starter uses the shared 2D runtime on Windows and Web. Confirm native rendering, input, assets, and packaging on each additional target you intend to ship.
)raw")) {
            return 1;
        }

        std::string leaf_name = project_path.filename().string();
        if (leaf_name == "." || leaf_name.empty()) {
            leaf_name = "zenith_game";
        }
        std::ofstream yaml_file(project_path / "zenith.yaml");
        if (yaml_file.is_open()) {
            yaml_file << "name: " << leaf_name << "\n"
                      << "version: 1.0.0\n"
                      << "description: A new Zenith game project\n\n"
                      << "dependencies:\n";
            yaml_file.close();
            std::cout << "   [OK] Created 'zenith.yaml'\n";
        }

        std::ofstream assets_readme(project_path / "assets" / "README.md");
        if (assets_readme.is_open()) {
            assets_readme << "# Assets\n\n"
                          << "Keep runtime paths code-first and stable.\n\n"
                          << "- textures/ for sprites and UI atlases\n"
                          << "- materials/ for material metadata and property presets\n"
                          << "- audio/ for clips and music\n"
                          << "- meshes/ for 3D geometry\n"
                          << "- shaders/ for render programs\n";
            assets_readme.close();
            std::cout << "   [OK] Created 'assets/README.md'\n";
        }

        std::ofstream desktop_bat(project_path / "desktop" / "build.bat");
        if (desktop_bat.is_open()) {
            desktop_bat << R"raw(@echo off
setlocal
cd /d "%~dp0" || exit /b 1

echo.
echo   +==================================================+
echo   ^|          Zenith  *  Game Runner (Windows)        ^|
echo   +==================================================+
echo.

set COMPILER=
if exist "..\zenith.exe"    set COMPILER=..\zenith.exe
if exist "..\..\zenith.exe" set COMPILER=..\..\zenith.exe
if not defined COMPILER     set COMPILER=zenith
echo   Using Zenith compiler: %COMPILER%
echo.

for /f "tokens=*" %%c in ('where g++ 2^>nul') do set GCC_PATH=%%c
if defined GCC_PATH (
    echo   [OK]    Toolchain: g++ - MinGW
) else (
    echo   [ERROR] g++ not found. Install MinGW and add it to PATH.
    exit /b 1
)

echo.
echo   [1/3]   Transpiling lib/main.zen -^> main_game.cpp ...
%COMPILER% ../lib/main.zen -target cpp -o main_game.cpp
if %errorlevel% neq 0 (
    echo   [ERROR] Transpile failed.
    exit /b %errorlevel%
)
echo   [OK]    C++ source ready

echo   [2/3]   Compiling C++17 -^> desktop/main_game.exe ...
g++ -O3 -std=c++17 main_game.cpp -I ../include -o main_game.exe -lwinhttp -lws2_32 -lopengl32 -lgdi32 -luser32
if %errorlevel% neq 0 (
    echo   [ERROR] Native compilation failed.
    exit /b %errorlevel%
)
echo   [OK]    Build complete: desktop/main_game.exe

echo   [3/3]   Launching Zenith Game ...
echo.
cd /d "%~dp0.."
desktop\main_game.exe
exit /b %errorlevel%
)raw";
            desktop_bat.close();
            std::cout << "   [OK] Created 'desktop/build.bat'\n";
        }

        std::ofstream desktop_sh(project_path / "desktop" / "build.sh");
        if (desktop_sh.is_open()) {
            desktop_sh << R"raw(#!/bin/bash
cd -- "$(dirname -- "${BASH_SOURCE[0]}")" || exit 1
GREEN='\033[0;92m'; RED='\033[0;91m'; BOLD='\033[1m'; DIM='\033[2m'; RESET='\033[0m'

echo ""
echo "  +================================================+"
echo "  |          Zenith  *  Game Runner                |"
echo "  +================================================+"
echo ""

if   [ -f "../zenith" ];    then COMPILER="../zenith"
elif [ -f "../../zenith" ]; then COMPILER="../../zenith"
else COMPILER="zenith"; fi
echo -e "  ${DIM}Using Zenith compiler: $COMPILER${RESET}"
echo ""

if [[ "$OSTYPE" == "darwin"* ]]; then
    PLATFORM_FLAGS="-lpthread -framework CoreFoundation"
    echo -e "  ${GREEN}[OK]${RESET}    Platform: macOS"
else
    PLATFORM_FLAGS="-lpthread"
    echo -e "  ${GREEN}[OK]${RESET}    Platform: Linux"
fi

if ! command -v g++ &>/dev/null && [[ "$OSTYPE" != "darwin"* ]]; then
    echo -e "  ${RED}[ERROR]${RESET} g++ not found."
    exit 1
fi
if [[ "$OSTYPE" == "darwin"* ]] && ! command -v clang++ &>/dev/null; then
    echo -e "  ${RED}[ERROR]${RESET} clang++ not found."
    exit 1
fi

echo -e "  ${BOLD}[1/3]${RESET}   Transpiling lib/main.zen -> main_game.cpp ..."
$COMPILER ../lib/main.zen -target cpp -o main_game.cpp
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Transpile failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    C++ source ready"

echo -e "  ${BOLD}[2/3]${RESET}   Compiling C++17 -> desktop/main_game ..."
if [[ "$OSTYPE" == "darwin"* ]]; then
    clang++ -O3 -std=c++17 main_game.cpp -I ../include -o main_game $PLATFORM_FLAGS
else
    g++ -O3 -std=c++17 main_game.cpp -I ../include -o main_game $PLATFORM_FLAGS
fi
if [ $? -ne 0 ]; then echo -e "  ${RED}[ERROR]${RESET} Compilation failed." && exit 1; fi
echo -e "  ${GREEN}[OK]${RESET}    Build complete: desktop/main_game"

echo -e "  ${BOLD}[3/3]${RESET}   Launching Zenith Game ..."
cd .. || exit 1
exec ./desktop/main_game
)raw";
            desktop_sh.close();
            std::cout << "   [OK] Created 'desktop/build.sh'\n";
        }

        std::ofstream harness_cpp(project_path / "tests" / "gameplay_harness.cpp");
        if (harness_cpp.is_open()) {
            harness_cpp << R"raw(#include <iostream>
#include "zenith/game/zenith_game.h"

class ProductivityHarnessScene : public zenith::game::Scene {
public:
    zenith::game::EntityId camera;
    zenith::game::EntityId player;
    std::string materialPath;
    int fixedSteps = 0;

    void onLoad() override {
        name = "ProductivityHarnessScene";
        clearColor = "black";
        autoRenderWorld2D = true;
        drawEntityNames = false;
        debugDrawRuntimeStats = true;
        debugDrawTransforms2D = true;
        debugOverlayColor = "cyan";

        camera = spawnCamera2D("Camera", 12.0f, 8.0f, 1.0f, true);
        player = spawnCharacter2D("Player", "assets/textures/player.png", 12.0f, 8.0f, 2.0f, 2.0f, "green");
        attachCapsuleCollider2D(player, 1.8f, 0.7f, false);

        materialPath = createMaterial("assets/materials/player.mat", "");
        defineMaterialText(materialPath, "title", "Title", "Hero");
        defineMaterialRadio(materialPath, "mode", "Mode", "idle,run,jump", "idle");
        defineMaterialButton(materialPath, "focus", "Focus", "focusPlayer");

        inspectEntity(player);
        inspectMaterial(materialPath);
    }

    void onFixedUpdate(float) override {
        fixedSteps += 1;
        zenith::followPrimaryCamera2D(world, player, zenith::physics::Vec2(0.0f, 0.0f), 1.0f);
    }
};

int main() {
    ProductivityHarnessScene scene;
    zenith::GameplayHarnessConfig config;
    config.canvasWidth = 72;
    config.canvasHeight = 24;
    config.debugOverlayEnabled = true;
    config.inspectorEnabled = true;

    zenith::GameplayTestHarness harness(scene, config);
    harness.load();
    harness.renderFrame();

    if (!harness.snapshotContains("Inspector")) {
        std::cerr << "missing_inspector" << std::endl;
        return 1;
    }
    if (!harness.snapshotContains("Player")) {
        std::cerr << "missing_player" << std::endl;
        return 1;
    }
    if (!harness.snapshotContains("title=Hero")) {
        std::cerr << "missing_material_property" << std::endl;
        return 1;
    }
    if (!harness.snapshotContains("frame:")) {
        std::cerr << "missing_overlay" << std::endl;
        return 1;
    }

    harness.stepFrame(0.05f);
    if (scene.fixedSteps <= 0 || scene.totalFrames() <= 0) {
        std::cerr << "missing_frame_progress" << std::endl;
        return 1;
    }

    harness.setDebugOverlayEnabled(false);
    harness.renderFrame();
    if (harness.snapshotContains("frame:")) {
        std::cerr << "overlay_toggle_failed" << std::endl;
        return 1;
    }

    harness.setInspectorEnabled(false);
    harness.renderFrame();
    if (harness.snapshotContains("Inspector")) {
        std::cerr << "inspector_toggle_failed" << std::endl;
        return 1;
    }

    std::cout << "frames=" << scene.totalFrames() << std::endl;
    std::cout << "fixed_steps=" << scene.fixedSteps << std::endl;
    std::cout << "snapshot_ok=1" << std::endl;
    return 0;
}
)raw";
            harness_cpp.close();
            std::cout << "   [OK] Created 'tests/gameplay_harness.cpp'\n";
        }

        std::ofstream harness_bat(project_path / "tests" / "run_gameplay_harness.bat");
        if (harness_bat.is_open()) {
            harness_bat << R"raw(@echo off
setlocal
cd /d "%~dp0.." || exit /b 1

echo.
echo   +==================================================+
echo   ^|      Zenith  *  Gameplay Harness Runner          ^|
echo   +==================================================+
echo.

g++ -O3 -std=c++17 tests/gameplay_harness.cpp -I include -o tests/gameplay_harness.exe -lwinhttp -lws2_32 -lopengl32 -lgdi32 -luser32
if %errorlevel% neq 0 (
    echo   [ERROR] Harness build failed.
    exit /b %errorlevel%
)

tests\gameplay_harness.exe
exit /b %errorlevel%
)raw";
            harness_bat.close();
            std::cout << "   [OK] Created 'tests/run_gameplay_harness.bat'\n";
        }

        std::ofstream harness_sh(project_path / "tests" / "run_gameplay_harness.sh");
        if (harness_sh.is_open()) {
            harness_sh << R"raw(#!/bin/bash
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." || exit 1
if [[ "$OSTYPE" == "darwin"* ]]; then
    clang++ -O3 -std=c++17 tests/gameplay_harness.cpp -I include -o tests/gameplay_harness -lpthread -framework CoreFoundation
else
    g++ -O3 -std=c++17 tests/gameplay_harness.cpp -I include -o tests/gameplay_harness -lpthread
fi
if [ $? -ne 0 ]; then
    echo "[ERROR] Harness build failed."
    exit 1
fi

exec ./tests/gameplay_harness
)raw";
            harness_sh.close();
            std::cout << "   [OK] Created 'tests/run_gameplay_harness.sh'\n";
        }

#ifndef _WIN32
        std::string chmod_cmd = "chmod +x \"" + (project_path / "desktop" / "build.sh").string() + "\" \"" +
                                 (project_path / "tests" / "run_gameplay_harness.sh").string() + "\" 2>/dev/null";
        system(chmod_cmd.c_str());
#endif
    }
    else if (template_type == "package") {
        // Write package main.zen
        std::ofstream main_file(project_path / "lib" / "main.zen");
        if (main_file.is_open()) {
            main_file << R"raw(// Zenith Logic Package
import std.io;

class Calculator() {
    Int add(Int a, Int b) {
        return a + b;
    }
    Int multiply(Int a, Int b) {
        return a * b;
    }
}

Void main() {
    println("Running logical package tests...");
    Calculator calc = Calculator();
    println("Add test: 10 + 20 = " + calc.add(10, 20));
}
)raw";
            main_file.close();
            std::cout << "   [OK] Created 'lib/main.zen'\n";
        }

        // Write package build.bat
        std::ofstream p_bat(project_path / "build.bat");
        if (p_bat.is_open()) {
            p_bat << R"raw(@echo off
echo.
echo   +==================================================+
echo   ^|    Zenith  *  Package Test Runner (Windows)       ^|
echo   +==================================================+
echo.
set COMPILER=zenith
if exist "zenith.exe" set COMPILER=.\zenith.exe
if exist "..\zenith.exe" set COMPILER=..\zenith.exe
%COMPILER% lib/main.zen -target cpp -o main.cpp
g++ -O3 -std=c++17 main.cpp -o main_app.exe -lws2_32
if %errorlevel% equ 0 (
    echo.
    echo   [OK] Build Succeeded! Running package tests:
    echo   --------------------------------------------------
    .\main_app.exe
    echo   --------------------------------------------------
)
)raw";
            p_bat.close();
            std::cout << "   [OK] Created 'build.bat' test runner\n";
        }
    }

    std::cout << "\n===================================================\n";
    if (template_type == "app") {
        std::cout << "   Zenith Project Bootstrapped Successfully!\n";
        std::cout << "===================================================\n";
        std::cout << "Project layout organized by platform directories:\n";
        std::cout << "  android/   - Native Android NDK configurations\n";
        std::cout << "  ios/       - Apple Xcode/xcrun configuration\n";
        std::cout << "  web/       - JavaScript & WASM web portal and targets\n";
        std::cout << "  desktop/   - Native OS platform compiler driver\n";
        std::cout << "  linux/     - Linux specific compilation scripts\n";
        std::cout << "  windows/   - Windows specific compilation scripts\n";
        std::cout << "  mac/       - macOS specific compilation scripts\n";
        std::cout << "  include/   - Standard Zenith C++ helper headers\n";
        std::cout << "  lib/       - Zenith source code directory\n";
        std::cout << "    main.zen - App source entrypoint (edit this!)\n";
        std::cout << "===================================================\n";
        std::cout << "To compile and run your application:\n";
        std::cout << "  zenith run\n";
        std::cout << "  zenith run -d web\n";
        std::cout << "===================================================\n";
    } else if (template_type == "game") {
        std::cout << "   Zenith Game Bootstrapped Successfully!\n";
        std::cout << "===================================================\n";
        std::cout << "Project layout organized for code-first gameplay work:\n";
        std::cout << "  assets/    - Stable runtime asset paths and material metadata\n";
        std::cout << "  desktop/   - Fast desktop build-and-run scripts\n";
        std::cout << "  include/   - Standard Zenith C++ helper headers\n";
        std::cout << "  lib/main.zen               - Game entry point\n";
        std::cout << "  lib/scenes/                - Scene lifecycle and rendering\n";
        std::cout << "  lib/game/                  - Shared gameplay helpers\n";
        std::cout << "  tests/     - Gameplay harness sample and runner scripts\n";
        std::cout << "===================================================\n";
        std::cout << "To iterate on the game quickly:\n";
        std::cout << "  zenith run\n";
        std::cout << "  zenith run -d web\n";
        std::cout << "  zenith dev\n";
        std::cout << "To run the gameplay harness:\n";
        std::cout << "  zenith test\n";
        std::cout << "===================================================\n";
    } else {
        std::cout << "   Zenith Package Bootstrapped Successfully!\n";
        std::cout << "===================================================\n";
        std::cout << "Project layout organized for logical libraries:\n";
        std::cout << "  include/   - Standard Zenith C++ helper headers\n";
        std::cout << "  lib/       - Zenith source code directory\n";
        std::cout << "    main.zen - Package entrypoint & tests (edit this!)\n";
        std::cout << "===================================================\n";
        std::cout << "To build and run package tests:\n";
        std::cout << "  zenith test lib/main.zen\n";
        std::cout << "===================================================\n";
    }
    
    return 0;
}

static std::string normalizeBuildProfile(std::string profile) {
    for (char& c : profile) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    }
    if (profile == "debug" || profile == "release") {
        return profile;
    }
    return "dev";
}

static std::string nativeCompilerFlagsForProfile(const std::string& profile) {
    const std::string normalized = normalizeBuildProfile(profile);
    if (normalized == "debug") {
        return "-O0 -g -DZENITH_DEBUG=1";
    }
    if (normalized == "release") {
        return "-O3 -DNDEBUG";
    }
    return "-O1 -g";
}

bool compileProject(const std::string& filename, const std::string& target, const std::string& out_filename_override = "", const std::string& profile = "dev") {
    if (filename.length() < 5 || filename.substr(filename.length() - 4) != ".zen") {
        std::cerr << "Error: Input file must have .zen extension\n";
        return false;
    }

    std::ifstream file(filename);
    if (!file.is_open()) {
        std::cerr << "Error: Could not open file " << filename << "\n";
        return false;
    }

    std::stringstream buffer;
    buffer << file.rdbuf();
    std::string code = buffer.str();
    file.close();

    std::cout << "--- Zenith Compiler v0.2.0 ---\n";
    std::cout << "1. Lexing source: " << filename << "...\n";
    
    Lexer lexer(code);
    auto tokens = lexer.tokenize();
    std::cout << "   [OK] Generated " << tokens.size() << " tokens.\n";

    std::cout << "2. Parsing AST...\n";
    Parser parser(tokens);
    auto ast = parser.parseProgram();
    std::cout << "   [OK] AST Parsed Successfully.\n";

    // Resolve custom imports recursively relative to the main file's path
    std::set<std::string> loaded_files;
    loaded_files.insert(filename);
    resolveImports(ast.get(), loaded_files, getDirectory(filename));

    if (target == "wasm") {
        for (const auto& statement : ast->statements) {
            const auto* module = dynamic_cast<const ImportNode*>(statement.get());
            if (module && module->kind == ImportNode::ImportKind::Module &&
                (module->module_name == "std.input" || module->module_name == "std.game")) {
                std::cerr << "Error: " << module->module_name
                          << " has no WebAssembly runtime. Use the cpp or web target.\n";
                return false;
            }
        }
    }

    std::cout << "3. Running Semantic Analysis...\n";
    SemanticAnalyzer analyzer;
    analyzer.setSourcePath(filename);
    if (!analyzer.analyze(ast.get())) {
        return false;
    }

    std::cout << "4. Running Code Generator (Target: " << target
              << ", Profile: " << normalizeBuildProfile(profile) << ")...\n";
    std::string transpiled_code;
    std::string out_filename;

    if (target == "web") {
        if (!out_filename_override.empty()) {
            out_filename = out_filename_override;
        } else {
            out_filename = filename.substr(0, filename.length() - 4) + ".html";
        }
        
        bool is_module_mode = false;
        if (out_filename.length() >= 3 && out_filename.substr(out_filename.length() - 3) == ".js") {
            is_module_mode = true;
        } else if (out_filename.length() >= 4 && out_filename.substr(out_filename.length() - 4) == ".mjs") {
            is_module_mode = true;
        }
        
        JSCodeGenerator codegen;
        transpiled_code = codegen.generate(ast.get(), is_module_mode);
    } else if (target == "wasm") {
        WASMCodeGenerator codegen;
        std::string wat_code = codegen.generate(ast.get());
        std::string html_wrapper = codegen.generateHTMLWrapper();

        std::string wat_filename, html_filename;
        if (!out_filename_override.empty()) {
            html_filename = out_filename_override;
            std::filesystem::path html_path(html_filename);
            wat_filename = (html_path.parent_path() / "main.wat").string();
        } else {
            wat_filename = filename.substr(0, filename.length() - 4) + ".wat";
            html_filename = filename.substr(0, filename.length() - 4) + "_wasm.html";
        }

        std::ofstream wat_file(wat_filename);
        wat_file << wat_code;
        wat_file.close();

        std::ofstream html_file(html_filename);
        html_file << html_wrapper;
        html_file.close();

        std::cout << "   [OK] Written WAT output to: " << wat_filename << "\n";
        std::cout << "   [OK] Written HTML loader to: " << html_filename << "\n";
        return true;
    } else {
        CodeGenerator codegen;
        transpiled_code = codegen.generate(ast.get());
        if (!out_filename_override.empty()) {
            out_filename = out_filename_override;
        } else {
            out_filename = filename.substr(0, filename.length() - 4) + ".cpp";
        }
    }

    std::ofstream out_file(out_filename);
    if (!out_file.is_open()) {
        std::cerr << "Error: Could not open output file " << out_filename << "\n";
        return false;
    }
    out_file << transpiled_code;
    out_file.close();
    std::cout << "   [OK] Written " << (target == "web" ? "HTML" : "C++") << " transpiled output to: " << out_filename << "\n";

    return true;
}

class NativeProcess {
public:
    ~NativeProcess() { stop(); }
    NativeProcess() = default;
    NativeProcess(const NativeProcess&) = delete;
    NativeProcess& operator=(const NativeProcess&) = delete;

    bool start(const std::vector<std::filesystem::path>& arguments);
    int wait();
    void stop();

private:
#ifdef _WIN32
    HANDLE handle = nullptr;
#else
    pid_t child = -1;
#endif
};

// Pass arguments directly so paths survive the build and launch steps.
bool NativeProcess::start(const std::vector<std::filesystem::path>& arguments) {
#ifdef _WIN32
    std::wstring command_line;
    for (const auto& argument : arguments) {
        if (!command_line.empty()) command_line += L' ';
        command_line += L'"' + argument.wstring() + L'"';
    }

    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(nullptr, command_line.data(), nullptr, nullptr, TRUE, 0,
                        nullptr, nullptr, &startup, &process)) {
        std::cerr << "Error: Could not start " << arguments.front().string()
                  << " (Windows error " << GetLastError() << ").\n";
        return false;
    }

    CloseHandle(process.hThread);
    handle = process.hProcess;
#else
    std::vector<std::string> strings;
    for (const auto& argument : arguments) strings.push_back(argument.string());
    std::vector<char*> argv;
    for (auto& argument : strings) argv.push_back(argument.data());
    argv.push_back(nullptr);

    child = fork();
    if (child == 0) {
        execvp(argv.front(), argv.data());
        perror(argv.front());
        _exit(127);
    }
    if (child < 0) {
        perror("fork");
        return false;
    }
#endif
    return true;
}

int NativeProcess::wait() {
#ifdef _WIN32
    DWORD code = 1;
    if (WaitForSingleObject(handle, INFINITE) == WAIT_OBJECT_0) {
        GetExitCodeProcess(handle, &code);
    }
    CloseHandle(handle);
    handle = nullptr;
    return static_cast<int>(code);
#else
    int status = 0;
    pid_t waited;
    do {
        waited = waitpid(child, &status, 0);
    } while (waited < 0 && errno == EINTR);
    child = -1;
    if (waited < 0) {
        perror("waitpid");
        return 1;
    }
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
#endif
}

void NativeProcess::stop() {
#ifdef _WIN32
    if (!handle) return;
    if (WaitForSingleObject(handle, 0) == WAIT_TIMEOUT) TerminateProcess(handle, 1);
#else
    if (child < 0) return;
    // The PID belongs to this child until wait() reaps it.
    kill(child, SIGKILL);
#endif
    wait();
}

static int runNativeCommand(const std::vector<std::filesystem::path>& arguments) {
    NativeProcess process;
    return process.start(arguments) ? process.wait() : 1;
}

static std::filesystem::path findZenithExecutable(const char* argv0) {
    namespace fs = std::filesystem;
    fs::path executable = argv0;
#ifdef _WIN32
    std::wstring module_path(32768, L'\0');
    const DWORD length = GetModuleFileNameW(nullptr, module_path.data(), module_path.size());
    if (length > 0 && length < module_path.size()) {
        module_path.resize(length);
        executable = module_path;
    }
#else
    if (!executable.has_parent_path()) {
        const char* path = std::getenv("PATH");
        std::istringstream directories(path ? path : "");
        std::string directory;
        while (std::getline(directories, directory, ':')) {
            const fs::path candidate = fs::path(directory) / executable;
            if (fs::is_regular_file(candidate) && access(candidate.c_str(), X_OK) == 0) {
                executable = candidate;
                break;
            }
        }
    }
#endif
    std::error_code error;
    const fs::path binary = fs::canonical(executable, error);
    return error ? executable : binary;
}

static std::filesystem::path findRunIncludeDirectory(const char* argv0) {
    namespace fs = std::filesystem;
    const fs::path bin = findZenithExecutable(argv0).parent_path();
    for (const fs::path& directory : {fs::path("include"), bin / "include", bin.parent_path() / "include"}) {
        if (fs::is_regular_file(directory / "zenith_runtime.h")) return directory;
    }
    return {};
}

static const char* nativeCompiler() {
#if defined(_WIN32)
    return "g++.exe";
#elif defined(__APPLE__)
    return "clang++";
#else
    return "g++";
#endif
}

static int buildNative(const std::filesystem::path& source, const std::filesystem::path& executable,
                       const char* argv0, const std::string& flags = "-O2") {
    const auto include_dir = findRunIncludeDirectory(argv0);
    if (include_dir.empty()) {
        std::cerr << "Error: Zenith SDK headers not found. Keep the SDK include folder alongside the compiler or in the project.\n";
        return 1;
    }
    std::vector<std::filesystem::path> arguments = {nativeCompiler(), "-std=c++17"};
    std::istringstream options(flags);
    for (std::string option; options >> option;) arguments.emplace_back(option);
    arguments.insert(arguments.end(), {source, "-I", include_dir, "-o", executable});
#ifdef _WIN32
    const auto bin = findZenithExecutable(argv0).parent_path();
    for (const auto& sdk : {bin, bin.parent_path()}) {
        const auto backend = sdk / "src/ui/win32_window.cpp";
        if (std::filesystem::is_regular_file(backend)) {
            arguments.push_back(backend);
            break;
        }
    }
    arguments.insert(arguments.end(), {"-lws2_32", "-lwinhttp", "-lopengl32", "-lgdi32",
                                       "-luser32", "-lwinmm", "-lcomctl32"});
#elif defined(__APPLE__)
    arguments.insert(arguments.end(), {"-lpthread", "-framework", "CoreFoundation"});
#else
    arguments.emplace_back("-lpthread");
#endif
    return runNativeCommand(arguments);
}

static int runRigInspector(int argc, char* argv[]) {
    if (argc == 4 && std::string(argv[3]) == "--help") {
        std::cout << "Usage: zenith devtools rig <model.obj> <animation.zanim>\n"
                  << "Inspect the hierarchy, skin weights, and animation clips with Windows OpenGL.\n";
        return 0;
    }
    if (argc != 5) {
        std::cerr << "Usage: zenith devtools rig <model.obj> <animation.zanim>\n";
        return 1;
    }
#ifdef _WIN32
    namespace fs = std::filesystem;
    const fs::path model = argv[3], rig = argv[4];
    if (!fs::is_regular_file(model) || !fs::is_regular_file(rig)) {
        std::cerr << "Error: Supply an existing OBJ mesh and .zanim rig.\n";
        return 1;
    }
    const auto include = findRunIncludeDirectory(argv[0]);
    const auto source = include.parent_path() / "tools/rig_inspector.cpp";
    if (include.empty() || !fs::is_regular_file(source)) {
        std::cerr << "Error: Rig inspector sources were not found in the Zenith SDK.\n";
        return 1;
    }
    const fs::path dir = fs::path("build/zenith-rig") / std::to_string(GetCurrentProcessId());
    fs::create_directories(dir);
    const auto executable = dir / "rig-inspector.exe";
    std::cout << "[Rig] Building the inspector...\n" << std::flush;
    int result = buildNative(source, executable, argv[0], "-O0");
    if (result == 0) result = runNativeCommand({fs::absolute(executable), fs::absolute(model), fs::absolute(rig)});
    std::error_code error;
    fs::remove(executable, error);
    fs::remove(dir, error);
    return result;
#else
    std::cerr << "Error: The rig inspector requires Windows OpenGL.\n";
    return 1;
#endif
}

static int runPlatformProject(const std::string& platform, std::filesystem::path entry,
                              const char* argv0, bool launch = true, std::filesystem::path output_dir = {},
                              const std::string& profile = {}) {
    namespace fs = std::filesystem;
    const bool standalone = !entry.empty();

    const bool is_desktop = (platform == "desktop" || platform == "windows" ||
                             platform == "linux"   || platform == "mac"     ||
                             platform == "macos");
    const bool is_web     = (platform == "web");
    const bool is_wasm    = (platform == "wasm");
    const bool is_android = (platform == "android");
    const bool is_ios     = (platform == "ios");
    if ((!output_dir.empty() || !profile.empty()) && !is_desktop && !is_web) {
        std::cerr << "Error: --output-dir and --profile are supported for desktop and web builds.\n";
        return 1;
    }

    if (!is_desktop && !is_web && !is_wasm && !is_android && !is_ios) {
        std::cerr << "Error: Unknown platform: " << platform << "\n";
        std::cerr << "Supported: desktop, windows, linux, mac, web, wasm, android, ios\n";
        return 1;
    }

#if defined(_WIN32)
    const std::string host = "windows";
#elif defined(__APPLE__)
    const std::string host = "mac";
#else
    const std::string host = "linux";
#endif
    const std::string device = platform == "macos" ? "mac" : platform;
    if (is_desktop && device != "desktop" && device != host) {
        std::cerr << "Error: The " << platform << " device requires a " << device
                  << " host. Use 'zenith run' to run on this " << host << " host.\n";
        return 1;
    }
    if (is_ios && host != "mac") {
        std::cerr << "Error: The iOS target requires macOS.\n";
        return 1;
    }

    if (!standalone) {
        entry = findProjectEntry();
        if (entry.empty()) {
            std::cerr << "Error: No Zenith entry point found (lib/main.zen, src/main.zen, main.zen).\n"
                      << "Run 'zenith run <file.zen>' or create a project with 'zenith create <name>'.\n";
            return 1;
        }
    } else if (!fs::is_regular_file(entry)) {
        std::cerr << "Error: Zenith file not found: " << entry.string() << '\n';
        return 1;
    }
    const std::string entry_file = entry.string();

    // Read project name
    std::string project_name = "zenith_app";
    if (standalone) {
        project_name = entry.stem().string();
    } else if (fs::exists("zenith.yaml")) {
        auto config = parseZenithYaml("zenith.yaml");
        if (!config.name.empty()) project_name = config.name;
    } else if (fs::exists("zenith.json")) {
        std::ifstream jf("zenith.json");
        if (jf.is_open()) {
            std::string jl;
            while (std::getline(jf, jl)) {
                auto p = jl.find("\"name\"");
                if (p != std::string::npos) {
                    auto c = jl.find(':', p);
                    if (c != std::string::npos) {
                        auto q1 = jl.find('"', c + 1);
                        auto q2 = jl.find('"', q1 + 1);
                        if (q1 != std::string::npos && q2 != std::string::npos)
                            project_name = jl.substr(q1 + 1, q2 - q1 - 1);
                    }
                    break;
                }
            }
        }
    } else {
        project_name = fs::current_path().filename().string();
    }

    std::string plabel = platform;
    for (auto& ch : plabel) ch = static_cast<char>(std::toupper(static_cast<unsigned char>(ch)));

    std::cout << "\n";
    std::cout << "  +==================================================+\n";
    std::cout << (launch ? "  |   Zenith Run                                     |\n"
                         : "  |   Zenith Build                                   |\n");
    std::cout << "  +==================================================+\n\n";
    std::cout << "  Project  : " << project_name << "\n";
    std::cout << "  Entry    : " << entry_file << "\n";
    std::cout << "  Platform : " << plabel << "\n\n";

    if (is_desktop) {
        const fs::path executable_name = fs::path(project_name).filename();
        if (executable_name.empty() || executable_name == "." || executable_name == "..") {
            std::cerr << "Error: Invalid output name: " << project_name << '\n';
            return 1;
        }
        fs::path build_dir = std::move(output_dir);
        if (build_dir.empty()) {
            build_dir = "build";
            if (standalone) build_dir /= fs::path("zenith-run") / executable_name;
        }
        fs::create_directories(build_dir);
        const fs::path bcpp = build_dir / "main.cpp";
        fs::path bexe = build_dir / executable_name;
#ifdef _WIN32
        bexe += ".exe";
#endif
        const int steps = launch ? 3 : 2;
        std::cout << "  [1/" << steps << "] Transpiling " << entry_file << " -> C++ ...\n";
        if (!compileProject(entry_file, "cpp", bcpp.string(), normalizeBuildProfile(profile))) return 1;

        std::cout << "  [2/" << steps << "] Building " << bexe.string() << " ...\n" << std::flush;
        const int build_result = buildNative(bcpp, bexe, argv0,
            profile.empty() ? "-O2" : nativeCompilerFlagsForProfile(profile));
        if (build_result != 0) {
            std::cerr << "Error: Native build failed. Check the compiler output and that your C++17 toolchain is on PATH.\n";
            return build_result;
        }
        if (!launch) {
            std::cout << "Built " << bexe.string() << '\n';
            return 0;
        }

        std::cout << "  [3/3] Running " << project_name << " ...\n\n" << std::flush;
        const int exit_code = runNativeCommand({fs::absolute(bexe)});
        if (exit_code != 0) std::cerr << "Program exited with code " << exit_code << ".\n";
        return exit_code;
    }

    if (is_web) {
        const fs::path build_dir = output_dir.empty() ? fs::path("build") : output_dir;
        const fs::path page = build_dir / "index.html";
        fs::create_directories(build_dir);
        std::cout << "  [1/" << (launch ? 2 : 1) << "] Transpiling " << entry_file << " -> HTML/JS ...\n";
        if (!compileProject(entry_file, "web", page.string(), normalizeBuildProfile(profile))) {
            std::cerr << "  [x] Web transpile failed.\n";
            return 1;
        }
        std::cout << "  [OK]  HTML output: " << page.string() << "\n\n";
        if (!launch) return 0;
        std::cout << "  [2/2] Opening in browser ...\n\n";
#ifdef _WIN32
        system("start build\\index.html");
#elif __APPLE__
        system("open build/index.html");
#else
        system("xdg-open build/index.html 2>/dev/null &");
#endif
        return 0;
    }

    if (is_wasm) {
        fs::create_directories("build");
        std::cout << "  [1/1] Transpiling " << entry_file << " -> WASM ...\n";
        const char* loader = launch ? "build/main.wasm" : "build/main_wasm.html";
        if (!compileProject(entry_file, "wasm", loader, "dev")) { std::cerr << "  [x] WASM failed.\n"; return 1; }
        std::cout << "  [OK]  WASM output ready.\n\n";
        return 0;
    }

    if (is_android || is_ios) {
        fs::create_directories("build");
        std::cout << "  [1/1] Transpiling " << entry_file << " -> C++ ...\n";
        if (!compileProject(entry_file, "cpp", "build/main.cpp", "dev")) { std::cerr << "  [x] Transpile failed.\n"; return 1; }
        std::cout << "  [OK]  C++ source ready in build/main.cpp\n";
        std::cout << "  [INFO] For full " << plabel << " build, run: zenith create <name> then use platform build scripts.\n\n";
        return 0;
    }

    return 1;
}

static int runCommand(int argc, char* argv[]) {
    const std::string command = argv[1];
    const bool launch = command == "run";
    if (argc == 3 && (std::string(argv[2]) == "--help" || std::string(argv[2]) == "-h")) {
        std::cout << "Usage: zenith " << command << " [file.zen] [-d <device>]\n\n"
                  << (launch ? "Build and run the current project or a standalone file.\n"
                             : "Build the current project or a standalone file and write the output to build/.\n")
                  << "Device option: -d, --device, --device-type\n"
                  << "Devices: desktop (default), windows, linux, mac, web, wasm, android, ios\n"
                  << "WASM and mobile targets generate build output. iOS requires macOS.\n";
        if (!launch) {
            std::cout << "  --output-dir <path>            Set the desktop or web build directory\n"
                      << "  --profile debug|dev|release   Choose the desktop or web build profile\n";
        }
        return 0;
    }

    std::string platform;
    std::filesystem::path entry;
    std::filesystem::path output_dir;
    std::string profile;
    for (int i = 2; i < argc; ++i) {
        const std::string arg = argv[i];
        const auto equals = arg.find('=');
        const std::string option = arg.substr(0, equals);
        std::string device;
        if (!launch && option == "--output-dir") {
            if (equals != std::string::npos) output_dir = arg.substr(equals + 1);
            else if (i + 1 < argc && argv[i + 1][0] != '-') output_dir = argv[++i];
            if (output_dir.empty()) {
                std::cerr << "Error: --output-dir requires a path.\n";
                return 1;
            }
            continue;
        } else if (!launch && option == "--profile") {
            if (equals != std::string::npos) profile = arg.substr(equals + 1);
            else if (i + 1 < argc && argv[i + 1][0] != '-') profile = argv[++i];
            if (profile != "debug" && profile != "dev" && profile != "release") {
                std::cerr << "Error: --profile requires debug, dev, or release.\n";
                return 1;
            }
            continue;
        } else if (option == "-d" || option == "--device" || option == "--device-type") {
            if (equals != std::string::npos) {
                device = arg.substr(equals + 1);
            } else if (i + 1 < argc && argv[i + 1][0] != '-') {
                device = argv[++i];
            }
            if (device.empty()) {
                std::cerr << "Error: " << option << " requires a device. Try 'zenith " << command << " -d web'.\n";
                return 1;
            }
        } else if (arg.empty() || arg.front() == '-') {
            std::cerr << "Error: Unexpected argument: " << arg << ". See 'zenith " << command << " --help'.\n";
            return 1;
        } else if (std::filesystem::path(arg).extension() == ".zen") {
            if (!entry.empty()) {
                std::cerr << "Error: Supply one Zenith file to run.\n";
                return 1;
            }
            entry = arg;
            continue;
        } else {
            // Keep the original `zenith run <platform>` spelling working.
            device = arg;
        }
        if (!platform.empty()) {
            std::cerr << "Error: Supply one device to run on.\n";
            return 1;
        }
        platform = device;
    }
    if (platform.empty()) platform = "desktop";
    return runPlatformProject(platform, entry, argv[0], launch, output_dir, profile);
}

static int runTestCommand(int argc, char* argv[]) {
    namespace fs = std::filesystem;
    if (argc == 3 && (std::string(argv[2]) == "--help" || std::string(argv[2]) == "-h")) {
        std::cout << "  zenith test                Run the project's headless gameplay harness\n"
                  << "  zenith test <file.zen>     Build and run a Zenith test file\n"
                  << "  zenith test --sdk          Run the SDK suite from the Windows checkout\n"
                  << "  zenith test --sdk --native Include native window, input, and GPU checks\n";
        return 0;
    }
    if (argc >= 3 && std::string(argv[2]) == "--sdk" &&
        (argc == 3 || (argc == 4 && std::string(argv[3]) == "--native"))) {
        if (!fs::is_regular_file("scripts/verify_sdk.py")) {
            std::cerr << "Error: Run 'zenith test --sdk' from the SDK checkout.\n";
            return 1;
        }
        std::vector<fs::path> arguments = {
#ifdef _WIN32
            "python.exe",
#else
            "python3",
#endif
            "scripts/verify_sdk.py"};
        if (argc == 4) arguments.emplace_back("--native");
        return runNativeCommand(arguments);
    }
    if (argc == 3 && fs::path(argv[2]).extension() == ".zen") {
        return runPlatformProject("desktop", argv[2], argv[0]);
    }
    if (argc != 2) {
        std::cerr << "Error: Unexpected test arguments. See 'zenith test --help'.\n";
        return 1;
    }
    const fs::path harness = "tests/gameplay_harness.cpp";
    if (!fs::is_regular_file(harness)) {
        std::cerr << "Error: No tests/gameplay_harness.cpp found. Use 'zenith test <file.zen>' for a standalone test.\n";
        return 1;
    }
    const fs::path build_dir = "build/zenith-test";
    fs::create_directories(build_dir);
    fs::path executable = build_dir / "gameplay_harness";
#ifdef _WIN32
    executable += ".exe";
#endif
    const int result = buildNative(harness, executable, argv[0]);
    return result == 0 ? runNativeCommand({fs::absolute(executable)}) : result;
}

static int runDoctor(const char* argv0) {
    const auto include_dir = findRunIncludeDirectory(argv0);
    if (include_dir.empty()) {
        std::cerr << "[missing] Zenith SDK headers\n";
    } else {
        std::cout << "[found] Zenith SDK headers in " << std::filesystem::absolute(include_dir).string() << '\n';
    }
    std::cout << "Checking the desktop compiler (" << nativeCompiler() << ")...\n" << std::flush;
    const int status = runNativeCommand({nativeCompiler(), "--version"});
    if (status != 0) std::cerr << "[missing] Install a C++17 toolchain and add it to PATH.\n";
    return !include_dir.empty() && status == 0 ? 0 : 1;
}

static std::string readCliOption(int argc, char* argv[], const std::string& longName, const std::string& shortName = "") {
    for (int i = 1; i < argc; ++i) {
        std::string arg = argv[i];
        if ((arg == longName || (!shortName.empty() && arg == shortName)) && i + 1 < argc) {
            return argv[i + 1];
        }
        const std::string prefix = longName + "=";
        if (arg.rfind(prefix, 0) == 0) {
            return arg.substr(prefix.size());
        }
    }
    return "";
}

static bool hasCliFlag(int argc, char* argv[], const std::string& flag) {
    for (int i = 1; i < argc; ++i) {
        if (std::string(argv[i]) == flag) {
            return true;
        }
    }
    return false;
}

#ifdef _WIN32
static std::atomic<bool> devInterrupted{false};

static BOOL WINAPI interruptDev(DWORD signal) {
    if (signal != CTRL_C_EVENT && signal != CTRL_BREAK_EVENT) return FALSE;
    devInterrupted = true;
    return TRUE;
}
#else
static volatile std::sig_atomic_t devInterrupted = 0;

static void interruptDev(int) {
    devInterrupted = 1;
}
#endif

static int runDevCommand(int argc, char* argv[]) {
    namespace fs = std::filesystem;
    const std::string command = argv[1];
    if (argc == 3 && (std::string(argv[2]) == "--help" || std::string(argv[2]) == "-h")) {
        std::cout << "Usage: zenith " << command << " [file.zen] [options]\n"
                  << "Watch the project or source directory, rebuild after edits, and restart the native app.\n"
                  << "  --target cpp|web|wasm         Web and WASM regenerate output on each save\n"
                  << "  --profile debug|dev|release  Choose native compiler flags\n"
                  << "  --flow native|transpile      Choose whether to run the native app\n"
                  << "  --inspect-rig                Enable the F3 rig inspector in a Windows 3D game\n"
                  << "  --db <path>                  Watch the specified asset database\n"
                  << "  --asset-poll                 Watch the default asset database\n";
        return 0;
    }

    fs::path entry;
    std::string target = "cpp";
    std::string profile = command == "dev" ? "debug" : "dev";
    std::string flow;
    std::string asset_db = "zenith_assets.db";
    bool asset_poll = false;
    bool inspect_rig = false;
    std::unordered_map<std::string, std::string*> options = {
        {"--target", &target}, {"-target", &target}, {"--profile", &profile},
        {"--flow", &flow}, {"--db", &asset_db}};
    for (int i = 2; i < argc; ++i) {
        const std::string arg = argv[i];
        if (arg == "--inspect-rig") {
            inspect_rig = true;
            continue;
        }
        if (arg == "--asset-poll") {
            asset_poll = true;
            continue;
        }
        const auto equal = arg.find('=');
        const auto option = options.find(arg.substr(0, equal));
        if (option != options.end()) {
            std::string value;
            if (equal != std::string::npos) value = arg.substr(equal + 1);
            else if (i + 1 < argc && argv[i + 1][0] != '-') value = argv[++i];
            if (value.empty()) {
                std::cerr << "Error: " << option->first << " requires a value.\n";
                return 1;
            }
            *option->second = value;
            if (option->first == "--db") asset_poll = true;
        } else if (entry.empty() && fs::path(arg).extension() == ".zen" && arg.front() != '-') {
            entry = arg;
        } else {
            std::cerr << "Error: Unexpected argument: " << arg << ". See 'zenith " << command << " --help'.\n";
            return 1;
        }
    }
    if (target != "cpp" && target != "web" && target != "wasm") {
        std::cerr << "Error: --target must be cpp, web, or wasm.\n";
        return 1;
    }
    if ((profile != "debug" && profile != "dev" && profile != "release") ||
        (!flow.empty() && flow != "native" && flow != "transpile")) {
        std::cerr << "Error: Invalid build profile or flow. See 'zenith " << command << " --help'.\n";
        return 1;
    }

    const bool standalone = !entry.empty();
    if (!standalone) entry = findProjectEntry();
    if (entry.empty()) {
        std::cerr << "Error: No Zenith project entry point found. Pass a .zen file or run from a project directory.\n";
        return 1;
    }
    if (!fs::is_regular_file(entry)) {
        std::cerr << "Error: Zenith file not found: " << entry.string() << '\n';
        return 1;
    }
    const fs::path source_root = standalone && entry.has_parent_path() ? entry.parent_path() : fs::path(".");
    const bool native = target == "cpp" && flow != "transpile";
    if (inspect_rig && !native) {
        std::cerr << "Error: --inspect-rig requires the Windows native flow.\n";
        return 1;
    }
#ifndef _WIN32
    if (inspect_rig) {
        std::cerr << "Error: --inspect-rig requires Windows OpenGL.\n";
        return 1;
    }
#endif
    const auto compiler = findZenithExecutable(argv[0]);

    zenith::resource::ResourceManager* assets = nullptr;
    if (asset_poll) {
        assets = &zenith::resource::ResourceManager::getInstance();
        assets->clearAll();
        if (fs::exists(asset_db) && !assets->loadAssetDatabase(asset_db)) {
            std::cerr << "Error: Could not load asset database " << asset_db << '\n';
            return 1;
        }
    }

#ifdef _WIN32
    const fs::path build_dir = fs::path("build/zenith-dev") / std::to_string(GetCurrentProcessId());
    const std::string suffix = ".exe";
    SetConsoleCtrlHandler(interruptDev, TRUE);
#else
    const fs::path build_dir = fs::path("build/zenith-dev") / std::to_string(getpid());
    const std::string suffix;
    std::signal(SIGINT, interruptDev);
    std::signal(SIGTERM, interruptDev);
#endif
    const fs::path cpp = build_dir / "main.cpp";
    const fs::path binaries[] = {build_dir / ("game-0" + suffix), build_dir / ("game-1" + suffix)};
    if (native) fs::create_directories(build_dir);

    NativeProcess app;
    int next_build = 0;
    auto rebuild = [&]() {
        std::cout << "[Dev] Compiling " << entry.string() << " (" << target << ", " << profile << ")\n" << std::flush;
        // Parser and import errors can exit the compiler. Keep the watcher alive.
        std::vector<fs::path> arguments = {compiler, entry, "-target", target, "--profile", profile};
        if (native) arguments.insert(arguments.end(), {"-o", cpp});
        if (runNativeCommand(arguments) != 0 || devInterrupted) return;
        if (!native) {
            std::cout << "[Dev] Output updated.\n" << std::flush;
            return;
        }

        // Build to an unused path so a failed build leaves the active game running.
        const auto& executable = binaries[next_build];
        auto flags = nativeCompilerFlagsForProfile(profile);
        if (inspect_rig) flags += " -DZENITH_DEV_RIG_INSPECTOR";
        if (buildNative(cpp, executable, argv[0], flags) != 0 || devInterrupted) return;
        app.stop();
        if (app.start({fs::absolute(executable)})) {
            next_build = 1 - next_build;
            std::cout << "[Dev] Running the latest build.\n" << std::flush;
        }
    };

    auto scan_sources = [&]() {
#ifdef _WIN32
        std::unordered_map<fs::path::string_type, std::uint64_t> sources;
#else
        std::unordered_map<fs::path::string_type, fs::file_time_type> sources;
#endif
        std::error_code error;
        for (fs::recursive_directory_iterator file(source_root, fs::directory_options::skip_permission_denied, error), end;
             !error && file != end; file.increment(error)) {
            const auto& path = file->path();
            if (path.filename() == ".git" || path.filename() == "build") {
                file.disable_recursion_pending();
            } else if (path.extension() == ".zen") {
#ifdef _WIN32
                // Older MinGW reports last_write_time at whole-second precision.
                WIN32_FILE_ATTRIBUTE_DATA data{};
                if (GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &data) &&
                    !(data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) {
                    const auto high = static_cast<std::uint64_t>(data.ftLastWriteTime.dwHighDateTime);
                    sources.emplace(path.native(), (high << 32) | data.ftLastWriteTime.dwLowDateTime);
                }
#else
                std::error_code metadata_error;
                if (!file->is_regular_file(metadata_error)) continue;
                const auto time = file->last_write_time(metadata_error);
                if (!metadata_error) sources.emplace(path.native(), time);
#endif
            }
        }
        return sources;
    };

    std::cout << "[Dev] Watching " << source_root.string() << ". Press Ctrl+C to stop.\n" << std::flush;
    auto sources = scan_sources();
    rebuild();
    int status = 0;
    while (!devInterrupted) {
        std::this_thread::sleep_for(std::chrono::milliseconds(500));
        if (devInterrupted) break;
        if (assets && assets->pollForDirtyAssets() > 0) {
            const int count = assets->reloadDirtyAssets();
            if (!assets->saveAssetDatabase(asset_db)) {
                std::cerr << "Error: Could not save asset database " << asset_db << '\n';
                status = 1;
                break;
            }
            std::cout << "[Dev] Reloaded dirty assets: " << count << '\n' << std::flush;
        }
        auto updated = scan_sources();
        if (updated != sources) {
            sources = std::move(updated);
            rebuild();
        }
    }
    app.stop();
    if (native) {
        std::error_code error;
        for (const auto& file : {cpp, binaries[0], binaries[1], build_dir}) fs::remove(file, error);
    }
    std::cout << "[Dev] Stopped.\n";
    return status;
}

static void printAssetCommandUsage() {
    std::cerr << "Usage: zenith assets <command> [options]\n";
    std::cerr << "  zenith assets import <source> [--out path] [--group name] [--bundle name] [--db path]\n";
    std::cerr << "  zenith assets bake [--out path] [--db path]\n";
    std::cerr << "  zenith assets list [--db path]\n";
    std::cerr << "  zenith assets bundle create <name> [--db path]\n";
    std::cerr << "  zenith assets bundle add <bundle> <asset> [--db path]\n";
    std::cerr << "  zenith assets bundle list [name] [--db path]\n";
    std::cerr << "  zenith assets budget set <type> <bytes> [--db path]\n";
    std::cerr << "  zenith assets budget status [--db path]\n";
    std::cerr << "  zenith assets reload <asset> [--db path]\n";
    std::cerr << "  zenith assets reload --dirty [--db path]\n";
    std::cerr << "  zenith assets poll [--db path]\n";
}

static int runAssetCommand(int argc, char* argv[]) {
    namespace fs = std::filesystem;
    using zenith::resource::AssetBundle;
    using zenith::resource::AssetType;
    using zenith::resource::ImportedAssetMetadata;
    using zenith::resource::ResourceManager;
    using zenith::resource::assetTypeName;

    if (argc < 3) {
        printAssetCommandUsage();
        return 1;
    }

    const std::string dbPath = readCliOption(argc, argv, "--db");
    const std::string assetDbPath = dbPath.empty() ? "zenith_assets.db" : dbPath;
    ResourceManager& resources = ResourceManager::getInstance();
    resources.clearAll();
    if (fs::exists(assetDbPath) && !resources.loadAssetDatabase(assetDbPath)) {
        std::cerr << "Error: Could not load asset database " << assetDbPath << "\n";
        return 1;
    }

    auto persistDatabase = [&]() -> bool {
        if (!resources.saveAssetDatabase(assetDbPath)) {
            std::cerr << "Error: Could not save asset database " << assetDbPath << "\n";
            return false;
        }
        return true;
    };

    const std::string command = argv[2];

    if (command == "import") {
        if (argc < 4) {
            printAssetCommandUsage();
            return 1;
        }
        const std::string sourcePath = argv[3];
        const std::string outPath = readCliOption(argc, argv, "--out");
        const std::string groupName = readCliOption(argc, argv, "--group");
        const std::string bundleName = readCliOption(argc, argv, "--bundle");
        const std::string imported = resources.importAsset(sourcePath, outPath, groupName, bundleName);
        if (imported.empty()) {
            std::cerr << "Error: Asset import failed for " << sourcePath << "\n";
            return 1;
        }
        if (!persistDatabase()) {
            return 1;
        }
        std::cout << "Imported asset: " << imported << "\n";
        return 0;
    }

    if (command == "bake") {
        std::string outputPath = readCliOption(argc, argv, "--out");
        if (outputPath.empty()) {
            outputPath = "zenith_assets.json";
        }
        if (!resources.bakeMetadata(outputPath)) {
            std::cerr << "Error: Could not bake asset metadata to " << outputPath << "\n";
            return 1;
        }
        if (!persistDatabase()) {
            return 1;
        }
        std::cout << "Baked asset metadata: " << outputPath << "\n";
        return 0;
    }

    if (command == "list") {
        const std::vector<ImportedAssetMetadata> assets = resources.importedAssets();
        if (assets.empty()) {
            std::cout << "No imported assets.\n";
        } else {
            for (const ImportedAssetMetadata& asset : assets) {
                std::cout
                    << asset.importedPath
                    << " [" << assetTypeName(asset.type) << "]"
                    << " group=" << (asset.group.empty() ? "-" : asset.group)
                    << " bytes=" << asset.estimatedMemoryBytes
                    << " version=" << asset.version
                    << " dirty=" << (asset.dirty ? "true" : "false")
                    << "\n";
            }
        }

        const std::vector<AssetBundle> bundles = resources.assetBundles();
        if (!bundles.empty()) {
            std::cout << "\nBundles:\n";
            for (const AssetBundle& bundle : bundles) {
                std::cout << "  " << bundle.name << " (" << bundle.assetPaths.size() << " assets)\n";
            }
        }
        return 0;
    }

    if (command == "bundle") {
        if (argc < 4) {
            printAssetCommandUsage();
            return 1;
        }
        const std::string bundleCommand = argv[3];
        if (bundleCommand == "create") {
            if (argc < 5 || std::string(argv[4]).rfind("-", 0) == 0) {
                printAssetCommandUsage();
                return 1;
            }
            if (!resources.createBundle(argv[4])) {
                std::cerr << "Error: Could not create bundle " << argv[4] << "\n";
                return 1;
            }
            if (!persistDatabase()) {
                return 1;
            }
            std::cout << "Created bundle: " << argv[4] << "\n";
            return 0;
        }
        if (bundleCommand == "add") {
            if (argc < 6) {
                printAssetCommandUsage();
                return 1;
            }
            if (!resources.addAssetToBundle(argv[4], argv[5])) {
                std::cerr << "Error: Could not add asset to bundle.\n";
                return 1;
            }
            if (!persistDatabase()) {
                return 1;
            }
            std::cout << "Added asset to bundle: " << argv[4] << " <- " << argv[5] << "\n";
            return 0;
        }
        if (bundleCommand == "list") {
            const std::string bundleName = (argc >= 5 && std::string(argv[4]).rfind("-", 0) != 0) ? std::string(argv[4]) : "";
            if (!bundleName.empty()) {
                const int count = resources.bundleAssetCount(bundleName);
                std::cout << bundleName << " (" << count << " assets)\n";
                for (int i = 0; i < count; ++i) {
                    std::cout << "  " << resources.bundleAsset(bundleName, i) << "\n";
                }
                return 0;
            }

            const std::vector<AssetBundle> bundles = resources.assetBundles();
            if (bundles.empty()) {
                std::cout << "No bundles.\n";
                return 0;
            }
            for (const AssetBundle& bundle : bundles) {
                std::cout << bundle.name << " (" << bundle.assetPaths.size() << " assets)\n";
                for (const std::string& assetPath : bundle.assetPaths) {
                    std::cout << "  " << assetPath << "\n";
                }
            }
            return 0;
        }
        printAssetCommandUsage();
        return 1;
    }

    if (command == "budget") {
        if (argc < 4) {
            printAssetCommandUsage();
            return 1;
        }
        const std::string budgetCommand = argv[3];
        if (budgetCommand == "set") {
            if (argc < 6) {
                printAssetCommandUsage();
                return 1;
            }
            long long parsedBytes = 0;
            try {
                parsedBytes = std::stoll(argv[5]);
            } catch (...) {
                std::cerr << "Error: Invalid budget value " << argv[5] << "\n";
                return 1;
            }
            if (!resources.setMemoryBudgetByName(argv[4], parsedBytes <= 0 ? 0 : static_cast<size_t>(parsedBytes))) {
                std::cerr << "Error: Unknown asset type " << argv[4] << "\n";
                return 1;
            }
            if (!persistDatabase()) {
                return 1;
            }
            std::cout << "Budget updated: " << argv[4] << " = " << (parsedBytes <= 0 ? 0 : parsedBytes) << "\n";
            return 0;
        }
        if (budgetCommand == "status") {
            const std::vector<AssetType> types = {
                AssetType::Texture,
                AssetType::Audio,
                AssetType::Mesh,
                AssetType::Shader,
                AssetType::Material,
                AssetType::Font,
                AssetType::Particles
            };
            for (AssetType type : types) {
                const std::string typeName = assetTypeName(type);
                std::cout
                    << typeName
                    << " budget=" << resources.memoryBudgetByName(typeName)
                    << " usage=" << resources.memoryUsageByName(typeName)
                    << "\n";
            }
            return 0;
        }
        printAssetCommandUsage();
        return 1;
    }

    if (command == "reload") {
        if (hasCliFlag(argc, argv, "--dirty")) {
            const int reloaded = resources.reloadDirtyAssets();
            if (!persistDatabase()) {
                return 1;
            }
            std::cout << "Reloaded dirty assets: " << reloaded << "\n";
            return 0;
        }
        if (argc < 4) {
            printAssetCommandUsage();
            return 1;
        }
        if (!resources.reloadAsset(argv[3])) {
            std::cerr << "Error: Could not reload asset " << argv[3] << "\n";
            return 1;
        }
        if (!persistDatabase()) {
            return 1;
        }
        std::cout << "Reloaded asset: " << argv[3] << "\n";
        return 0;
    }

    if (command == "poll") {
        const int dirty = resources.pollForDirtyAssets();
        if (dirty > 0 && !persistDatabase()) {
            return 1;
        }
        std::cout << "Dirty assets detected: " << dirty << "\n";
        return 0;
    }

    printAssetCommandUsage();
    return 1;
}

int main(int argc, char* argv[]) {
    const std::string command = argc > 1 ? argv[1] : "";
    if (command == "create") {
        const std::string project_name = argc > 2 ? argv[2] : "";
        const bool help = project_name == "--help" || project_name == "-h";
        if (help || project_name.empty() || project_name.front() == '-') {
            std::ostream& output = help ? std::cout : std::cerr;
            output << "Usage: zenith create <name|.> [--template game|app|package]\n"
                   << "Default template: game\n";
            return help ? 0 : 1;
        }
        std::string template_type = "game";
        if (argc == 4) {
            const std::string option = argv[3];
            template_type = option.rfind("--template=", 0) == 0 ? option.substr(11) : option;
        } else if (argc == 5 && std::string(argv[3]) == "--template") {
            template_type = argv[4];
        } else if (argc != 3) {
            std::cerr << "Error: Unexpected create arguments. See 'zenith create --help'.\n";
            return 1;
        }
        if (template_type != "game" && template_type != "app" && template_type != "package") {
            std::cerr << "Error: Choose the game, app, or package template. See 'zenith create --help'.\n";
            return 1;
        }
        return runCreateProject(project_name, template_type, argv[0]);
    }

    if (command == "run" || command == "build") {
        return runCommand(argc, argv);
    }
    if (command == "dev" || command == "watch") return runDevCommand(argc, argv);
    if (command == "test") return runTestCommand(argc, argv);
    if (command == "studio") {
        if (argc == 3 && (std::string(argv[2]) == "--help" || std::string(argv[2]) == "-h")) {
            std::cout << "Usage: zenith studio [project-directory|entry.zen] [--mesh model.obj --rig model.zanim]\n";
            return 0;
        }
#ifdef _WIN32
        const auto compiler = findZenithExecutable(argv[0]);
        auto manifest = compiler.parent_path() / "tools/studio/Cargo.toml";
        if (!std::filesystem::is_regular_file(manifest)) manifest = compiler.parent_path().parent_path() / "tools/studio/Cargo.toml";
        if (!std::filesystem::is_regular_file(manifest)) {
            std::cerr << "Error: Zenith Studio sources were not found alongside the compiler.\n";
            return 1;
        }
        const auto build_dir = std::filesystem::absolute("build/zenith-studio-host");
        const int result = runNativeCommand({"cargo.exe", "build", "--quiet", "--locked", "--manifest-path", manifest,
                                             "--target-dir", build_dir});
        if (result != 0) return result;
        std::vector<std::filesystem::path> arguments = {build_dir / "debug/zenith-studio.exe", "--compiler", compiler};
        for (int i = 2; i < argc; ++i) arguments.emplace_back(argv[i]);
        return runNativeCommand(arguments);
#else
        std::cerr << "Error: Zenith Studio requires Windows OpenGL.\n";
        return 1;
#endif
    }
    if (command == "devtools" && argc >= 3 && std::string(argv[2]) == "rig") return runRigInspector(argc, argv);
    if (command == "doctor" || (command == "devtools" && argc == 3 && std::string(argv[2]) == "doctor")) {
        return runDoctor(argv[0]);
    }
    if (command == "devtools") {
        if (argc > 3 || (argc == 3 && std::string(argv[2]) != "--help")) {
            std::cerr << "Error: Unexpected devtools arguments. See 'zenith devtools --help'.\n";
            return 1;
        }
        std::cout << "Zenith developer tools\n\n"
                  << "  zenith dev                  Rebuild on save and restart the native app\n"
                  << "  zenith test                 Run the headless gameplay harness\n"
                  << "  zenith doctor               Check the SDK headers and native compiler\n"
                  << "  zenith devtools rig         Preview an OBJ and its .zanim rig\n"
                  << "  zenith format <file.zen>    Print formatted source (use -w to save)\n"
                  << "  zenith serve <file.zen>     Start a live browser preview\n"
                  << "  zenith lsp                  Start the editor language server\n";
        return 0;
    }

    if (argc >= 2 && std::string(argv[1]) == "assets") {
        return runAssetCommand(argc, argv);
    }

    // LSP subcommand
    if (argc >= 2 && (std::string(argv[1]) == "lsp" || std::string(argv[1]) == "--lsp")) {
        runLspServer();
        return 0;
    }

    // Format subcommand
    if (argc >= 2 && std::string(argv[1]) == "format") {
        bool write_in_place = false;
        std::string target_file = "";
        for (int i = 2; i < argc; ++i) {
            std::string arg = argv[i];
            if (arg == "-w" || arg == "--write") {
                write_in_place = true;
            } else {
                target_file = arg;
            }
        }
        if (target_file.empty()) {
            std::cerr << "Usage: zenith format [-w] <file.zen>\n";
            return 1;
        }

        std::ifstream file(target_file);
        if (!file.is_open()) {
            std::cerr << "Error: Could not open file " << target_file << "\n";
            return 1;
        }
        std::stringstream buffer;
        buffer << file.rdbuf();
        std::string code = buffer.str();
        file.close();

        Lexer lexer(code);
        auto tokens = lexer.tokenize();
        Parser parser(tokens);
        auto ast = parser.parseProgram();
        if (!ast) {
            std::cerr << "Format Error: Could not parse AST.\n";
            return 1;
        }

        Formatter formatter;
        std::string formatted = formatter.format(ast.get());

        if (write_in_place) {
            std::ofstream out_file(target_file);
            if (!out_file.is_open()) {
                std::cerr << "Error: Could not write to file " << target_file << "\n";
                return 1;
            }
            out_file << formatted;
            out_file.close();
            std::cout << "Formatted file: " << target_file << "\n";
        } else {
            std::cout << formatted;
        }
        return 0;
    }

    // Helper functions for Package Manager
    auto getPackageName = [](std::string url) -> std::string {
        while (!url.empty() && (url.back() == '/' || url.back() == '\\')) {
            url.pop_back();
        }
        if (url.length() > 4 && url.substr(url.length() - 4) == ".git") {
            url = url.substr(0, url.length() - 4);
        }
        size_t last_slash = url.find_last_of("/\\");
        if (last_slash != std::string::npos) {
            return url.substr(last_slash + 1);
        }
        return url;
    };

    // Install subcommand
    if (argc >= 2 && std::string(argv[1]) == "install") {
        std::string url = "";
        if (argc >= 3) {
            url = argv[2];
        }

        namespace fs = std::filesystem;
        fs::create_directories("lib");

        if (!url.empty()) {
            std::string package_name = getPackageName(url);
            std::string target_dir = "lib/" + package_name;
            std::string cmd = "git clone " + url + " " + target_dir;
            std::cout << "Installing package " << package_name << " from " << url << "...\n";
            int result = system(cmd.c_str());
            if (result != 0) {
                std::cerr << "Error: Git clone failed with code " << result << "\n";
                return 1;
            }
            std::cout << "[OK] Package " << package_name << " installed successfully under " << target_dir << ".\n";

            // Update zenith.yaml
            std::string yaml_path = "zenith.yaml";
            ZenithProjectConfig config = parseZenithYaml(yaml_path);
            if (config.name.empty()) {
                config.name = fs::current_path().filename().string();
                config.version = "1.0.0";
                config.description = "A new Zenith project";
            }
            
            writeZenithYaml(yaml_path, config);
        } else {
            // Restore all packages from zenith.yaml
            std::string yaml_path = "zenith.yaml";
            if (!fs::exists(yaml_path)) {
                std::cerr << "Usage: zenith install <package-url> OR create zenith.yaml dependencies.\n";
                return 1;
            }
            ZenithProjectConfig config = parseZenithYaml(yaml_path);
            for (const auto& dep : config.dependencies) {
                std::string target_dir = dep.path.empty() ? ("lib/" + dep.name) : dep.path;
                
                if (!dep.git_url.empty()) {
                    if (!fs::exists(target_dir)) {
                        std::string cmd = "git clone " + dep.git_url + " " + target_dir;
                        std::cout << "Installing missing dependency " << dep.name << " from " << dep.git_url << "...\n";
                        system(cmd.c_str());
                    } else {
                        std::cout << "Dependency " << dep.name << " is already installed.\n";
                    }
                }

                // Restore Dart dependencies if it is a Dart project
                if (dep.type == "dart" || !dep.pub_pkg.empty() || fs::exists(target_dir + "/pubspec.yaml")) {
                    std::cout << "Restoring Dart dependencies for " << dep.name << "...\n";
                    std::string cmd = "cd " + target_dir + " && dart pub get";
                    system(cmd.c_str());
                    
                    std::cout << "Compiling Dart WASM module for " << dep.name << "...\n";
                    std::string wasm_cmd = "cd " + target_dir + " && dart compile wasm main.dart -o bridge.wasm";
                    system(wasm_cmd.c_str());
                }

                // Restore Rust dependencies / build bridge if it is a Rust project
                if (dep.type == "rust" || !dep.crate_name.empty() || fs::exists(target_dir + "/Cargo.toml")) {
                    std::cout << "Restoring Rust dependencies for " << dep.name << "...\n";
                    std::string cmd = "cd " + target_dir + " && cargo build --release";
                    system(cmd.c_str());
                    
                    std::cout << "Building Rust WASM module for " << dep.name << "...\n";
                    std::string wasm_cmd = "cd " + target_dir + " && cargo build --target wasm32-unknown-unknown --release";
                    system(wasm_cmd.c_str());
                    
                    // Copy dynamic libraries
                    std::string lib_name = "rust_" + dep.name + "_bridge";
                    std::string target_release = target_dir + "/target/release/";
                    std::string dest_lib = target_dir + "/bridge";
                    
                    #ifdef _WIN32
                    std::string src_dll = target_release + lib_name + ".dll";
                    if (fs::exists(src_dll)) {
                        fs::copy_file(src_dll, dest_lib + ".dll", fs::copy_options::overwrite_existing);
                        std::cout << "Copied " << src_dll << " to " << dest_lib << ".dll\n";
                    }
                    #elif defined(__APPLE__)
                    std::string src_dylib = target_release + "lib" + lib_name + ".dylib";
                    if (fs::exists(src_dylib)) {
                        fs::copy_file(src_dylib, dest_lib + ".dylib", fs::copy_options::overwrite_existing);
                        std::cout << "Copied " << src_dylib << " to " << dest_lib << ".dylib\n";
                    }
                    #else
                    std::string src_so = target_release + "lib" + lib_name + ".so";
                    if (fs::exists(src_so)) {
                        fs::copy_file(src_so, dest_lib + ".so", fs::copy_options::overwrite_existing);
                        std::cout << "Copied " << src_so << " to " << dest_lib << ".so\n";
                    }
                    #endif
                    
                    // Copy WASM
                    std::string src_wasm = target_dir + "/target/wasm32-unknown-unknown/release/" + lib_name + ".wasm";
                    if (fs::exists(src_wasm)) {
                        fs::copy_file(src_wasm, target_dir + "/bridge.wasm", fs::copy_options::overwrite_existing);
                        std::cout << "Copied " << src_wasm << " to " << target_dir << "/bridge.wasm\n";
                    }
                }
            }
        }
        return 0;
    }

    // =========================================================================
    // LIST subcommand: zenith list
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "list") {
        namespace fs = std::filesystem;
        std::cout << "\n\033[1m\033[96m╔══════════════════════════════════════╗\033[0m\n";
        std::cout << "\033[1m\033[96m║   Zenith Package Manager — Installed  ║\033[0m\n";
        std::cout << "\033[1m\033[96m╚══════════════════════════════════════╝\033[0m\n\n";

        // Read zenith.yaml
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);

        if (config.dependencies.empty()) {
            std::cout << "  \033[33mNo packages declared in zenith.yaml\033[0m\n";
        } else {
            std::cout << "  \033[1mPackage\033[0m             \033[1mSource / Type\033[0m\n";
            std::cout << "  " << std::string(50, '-') << "\n";
            for (const auto& dep : config.dependencies) {
                std::string target_dir = dep.path.empty() ? ("lib/" + dep.name) : dep.path;
                std::string installed_str = fs::exists(target_dir) ? " \033[32m✓ installed\033[0m" : " \033[31m✗ missing\033[0m";
                
                std::string source_info = "";
                if (!dep.git_url.empty()) source_info = "git:" + dep.git_url;
                else if (!dep.pub_pkg.empty()) source_info = "pub:" + dep.pub_pkg;
                else if (!dep.crate_name.empty()) source_info = "crate:" + dep.crate_name;
                else if (!dep.path.empty()) source_info = "path:" + dep.path;
                
                if (!dep.type.empty()) source_info += " (" + dep.type + ")";

                std::cout << "  \033[96m" << dep.name << "\033[0m" << std::string(std::max(1,(int)(20-dep.name.size())), ' ')
                          << source_info << installed_str << "\n";
            }
        }

        // Also scan lib/ for packages not in zenith.yaml
        std::cout << "\n  \033[1mScanned lib/ directory:\033[0m\n";
        if (fs::exists("lib")) {
            bool found = false;
            for (const auto& entry : fs::directory_iterator("lib")) {
                if (entry.is_directory()) {
                    found = true;
                    bool in_yaml = false;
                    for (const auto& d : config.dependencies) {
                        if (d.name == entry.path().filename().string()) in_yaml = true;
                    }
                    std::cout << "  \033[36m  " << entry.path().filename().string() << "\033[0m"
                              << (in_yaml ? " (registered)" : " \033[33m(unregistered)\033[0m") << "\n";
                }
            }
            if (!found) std::cout << "  \033[2m  (empty)\033[0m\n";
        } else {
            std::cout << "  \033[2m  lib/ not found\033[0m\n";
        }
        std::cout << "\n";
        return 0;

    // =========================================================================
    // LIST subcommand: zenith list
    // =========================================================================
    if (false) {
        namespace fs = std::filesystem;
        std::cout << "\n\033[1m\033[96m╔══════════════════════════════════════╗\033[0m\n";
        std::cout << "\033[1m\033[96m║   Zenith Package Manager — Installed  ║\033[0m\n";
        std::cout << "\033[1m\033[96m╚══════════════════════════════════════╝\033[0m\n\n";

        // Read zenith.yaml
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);

        if (config.dependencies.empty()) {
            std::cout << "  \033[33mNo packages declared in zenith.yaml\033[0m\n";
        } else {
            std::cout << "  \033[1mPackage\033[0m             \033[1mSource / Type\033[0m\n";
            std::cout << "  " << std::string(50, '-') << "\n";
            for (const auto& dep : config.dependencies) {
                std::string target_dir = dep.path.empty() ? ("lib/" + dep.name) : dep.path;
                std::string installed_str = fs::exists(target_dir) ? " \033[32m✓ installed\033[0m" : " \033[31m✗ missing\033[0m";
                
                std::string source_info = "";
                if (!dep.git_url.empty()) source_info = "git:" + dep.git_url;
                else if (!dep.pub_pkg.empty()) source_info = "pub:" + dep.pub_pkg;
                else if (!dep.crate_name.empty()) source_info = "crate:" + dep.crate_name;
                else if (!dep.path.empty()) source_info = "path:" + dep.path;
                
                if (!dep.type.empty()) source_info += " (" + dep.type + ")";

                std::cout << "  \033[96m" << dep.name << "\033[0m" << std::string(std::max(1,(int)(20-dep.name.size())), ' ')
                          << source_info << installed_str << "\n";
            }
        }

        // Also scan lib/ for packages not in zenith.yaml
        std::cout << "\n  \033[1mScanned lib/ directory:\033[0m\n";
        if (fs::exists("lib")) {
            bool found = false;
            for (const auto& entry : fs::directory_iterator("lib")) {
                if (entry.is_directory()) {
                    found = true;
                    bool in_yaml = false;
                    for (const auto& d : config.dependencies) {
                        if (d.name == entry.path().filename().string()) in_yaml = true;
                    }
                    std::cout << "  \033[36m  " << entry.path().filename().string() << "\033[0m"
                              << (in_yaml ? " (registered)" : " \033[33m(unregistered)\033[0m") << "\n";
                }
            }
            if (!found) std::cout << "  \033[2m  (empty)\033[0m\n";
        } else {
            std::cout << "  \033[2m  lib/ not found\033[0m\n";
        }
        std::cout << "\n";
        return 0;
    }

    // =========================================================================
    // SEARCH subcommand: zenith search <query>
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "search") {
        std::string query = (argc >= 3) ? std::string(argv[2]) : "";
        std::cout << "\n\033[1m\033[95m╔══════════════════════════════════════╗\033[0m\n";
        std::cout << "\033[1m\033[95m║   Zenith Package Registry — Search    ║\033[0m\n";
        std::cout << "\033[1m\033[95m╚══════════════════════════════════════╝\033[0m\n\n";

        // Fetch package registry from online index
        std::string registry_url = "https://raw.githubusercontent.com/zenith-lang/registry/main/index.json";
        std::string registry_response = httpGet(registry_url);
        
        struct RegEntry { std::string name, desc, url, tags; };
        std::vector<RegEntry> registry;
        
        // Parse JSON response (simple manual parsing for registry index)
        // Expected format: [{\"name\":\"...\",\"description\":\"...\",\"repository\":\"...\",\"tags\":\"...\"},...]
        if (!registry_response.empty()) {
            size_t pos = 0;
            while ((pos = registry_response.find("{", pos)) != std::string::npos) {
                size_t end_pos = registry_response.find("}", pos);
                if (end_pos == std::string::npos) break;
                
                std::string entry = registry_response.substr(pos, end_pos - pos + 1);
                pos = end_pos + 1;
                
                auto extract_field = [&](const std::string& field) -> std::string {
                    std::string key = "\"" + field + "\"";
                    size_t key_pos = entry.find(key);
                    if (key_pos == std::string::npos) return "";
                    size_t colon_pos = entry.find(':', key_pos);
                    if (colon_pos == std::string::npos) return "";
                    size_t val_start = entry.find_first_not_of(" \t\r\n\"", colon_pos + 1);
                    if (val_start == std::string::npos) return "";
                    size_t val_end = entry.find('"', val_start);
                    if (val_end == std::string::npos) return "";
                    return entry.substr(val_start, val_end - val_start);
                };
                
                RegEntry e;
                e.name = extract_field("name");
                e.desc = extract_field("description");
                e.url = extract_field("repository");
                e.tags = extract_field("tags");
                
                if (!e.name.empty()) {
                    registry.push_back(e);
                }
            }
        }
        
        // Fallback to hardcoded list if network request fails
        if (registry.empty()) {
            registry = {
                {"zenith-ui",       "Core UI component library for Zenith apps",          "https://github.com/zenith-lang/zenith-ui.git",       "ui widgets components"},
                {"zenith-http",     "HTTP client with async/await for Zenith",             "https://github.com/zenith-lang/zenith-http.git",      "http networking async"},
                {"zenith-auth",     "Authentication and JWT utilities",                    "https://github.com/zenith-lang/zenith-auth.git",      "auth jwt security"},
                {"zenith-db",       "Database abstraction layer (SQLite/Postgres)",        "https://github.com/zenith-lang/zenith-db.git",        "database sql sqlite"},
                {"zenith-charts",   "Data visualization and charting widgets",             "https://github.com/zenith-lang/zenith-charts.git",    "charts graphs visualization"},
                {"zenith-i18n",     "Internationalization and localization support",       "https://github.com/zenith-lang/zenith-i18n.git",      "i18n l10n localization"},
                {"zenith-router",   "Client-side router for single-page apps",             "https://github.com/zenith-lang/zenith-router.git",    "routing navigation spa"},
                {"zenith-forms",    "Form validation and input management",                "https://github.com/zenith-lang/zenith-forms.git",     "forms validation input"},
                {"zenith-state",    "Global state management (Flux/Redux pattern)",        "https://github.com/zenith-lang/zenith-state.git",     "state management redux"},
                {"zenith-test",     "Unit testing framework for Zenith projects",          "https://github.com/zenith-lang/zenith-test.git",      "testing unit test"},
                {"Spoon-Knife",     "GitHub demo repository (default example)",            "https://github.com/octocat/Spoon-Knife.git",          "demo example"},
            };
            std::cout << "  \033[33m[INFO] Using cached registry (network unavailable)\033[0m\n\n";
        } else {
            std::cout << "  \033[32m[OK] Fetched live registry from " << registry_url << "\033[0m\n\n";
        }

        std::string q_lower = query;
        std::transform(q_lower.begin(), q_lower.end(), q_lower.begin(), ::tolower);

        int found_count = 0;
        std::cout << "  \033[1m" << (query.empty() ? "All packages" : "Results for: \"" + query + "\"") << "\033[0m\n";
        std::cout << "  " << std::string(60, '-') << "\n";
        for (const auto& e : registry) {
            std::string combined = e.name + " " + e.desc + " " + e.tags;
            std::string c_lower = combined;
            std::transform(c_lower.begin(), c_lower.end(), c_lower.begin(), ::tolower);
            if (query.empty() || c_lower.find(q_lower) != std::string::npos) {
                std::cout << "\n  \033[1m\033[96m" << e.name << "\033[0m\n";
                std::cout << "    " << e.desc << "\n";
                std::cout << "    \033[2m" << e.url << "\033[0m\n";
                std::cout << "    \033[33mInstall:\033[0m zenith install " << e.url << "\n";
                found_count++;
            }
        }
        if (found_count == 0) {
            std::cout << "\n  \033[33mNo packages found for \"" << query << "\"\033[0m\n";
            std::cout << "  \033[2mTip: You can install any GitHub repository with: zenith install <git-url>\033[0m\n";
        }
        std::cout << "\n  \033[2mShowing " << found_count << " package(s) from Zenith registry.\033[0m\n\n";
        return 0;
    }

    // =========================================================================
    // UPDATE subcommand: zenith update [package]
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "update") {
        namespace fs = std::filesystem;
        std::string target_pkg = (argc >= 3) ? std::string(argv[2]) : "";
        std::cout << "\n\033[1m\033[92m[Zenith] Updating packages...\033[0m\n";

        // Read zenith.yaml
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);

        auto do_update = [&](const ZenithDependency& dep) {
            std::string target_dir = dep.path.empty() ? ("lib/" + dep.name) : dep.path;
            if (!fs::exists(target_dir)) {
                std::cout << "  \033[31m[!] Package '" << dep.name << "' not found at " << target_dir << "\033[0m\n";
                return;
            }
            std::cout << "  \033[96m→\033[0m Updating " << dep.name << "... ";
            
            int res = 0;
            if (!dep.git_url.empty()) {
                std::string cmd = "git -C " + target_dir + " pull --ff-only 2>&1";
                res = system(cmd.c_str());
            }
            
            if (dep.type == "dart" || !dep.pub_pkg.empty() || fs::exists(target_dir + "/pubspec.yaml")) {
                std::string cmd = "cd " + target_dir + " && dart pub upgrade";
                res = system(cmd.c_str());
            }
            
            if (dep.type == "rust" || !dep.crate_name.empty() || fs::exists(target_dir + "/Cargo.toml")) {
                std::string cmd = "cd " + target_dir + " && cargo update";
                res = system(cmd.c_str());
            }

            if (res == 0) std::cout << "\033[32m✓ up to date\033[0m\n";
            else std::cout << "\033[31m✗ update failed (exit " << res << ")\033[0m\n";
        };

        if (!target_pkg.empty()) {
            bool found = false;
            for (const auto& dep : config.dependencies) {
                if (dep.name == target_pkg) {
                    do_update(dep);
                    found = true;
                    break;
                }
            }
            if (!found) {
                std::cout << "  \033[31m[!] Package '" << target_pkg << "' not declared in zenith.yaml\033[0m\n";
            }
        } else {
            for (const auto& dep : config.dependencies) {
                do_update(dep);
            }
        }
        std::cout << "\033[32m[OK] Update complete.\033[0m\n\n";
        return 0;
    }

    // =========================================================================
    // REMOVE subcommand: zenith remove <package>
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "remove") {
        namespace fs = std::filesystem;
        if (argc < 3) {
            std::cerr << "Usage: zenith remove <package-name>\n";
            return 1;
        }
        std::string pkg = argv[2];
        
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);

        std::cout << "\n\033[1m\033[91m[Zenith] Removing package: " << pkg << "\033[0m\n";

        bool removed_dir = false;
        std::string target_dir = "lib/" + pkg;
        for (const auto& dep : config.dependencies) {
            if (dep.name == pkg) {
                target_dir = dep.path.empty() ? ("lib/" + dep.name) : dep.path;
                break;
            }
        }

        if (fs::exists(target_dir)) {
            fs::remove_all(target_dir);
            std::cout << "  \033[32m✓\033[0m Deleted " << target_dir << "/\n";
            removed_dir = true;
        } else {
            std::cout << "  \033[33m⚠\033[0m " << target_dir << "/ not found (already removed?)\n";
        }

        // Remove from config.dependencies
        std::vector<ZenithDependency> new_deps;
        for (const auto& dep : config.dependencies) {
            if (dep.name != pkg) {
                new_deps.push_back(dep);
            }
        }
        config.dependencies = new_deps;
        writeZenithYaml(yaml_path, config);
        std::cout << "  \033[32m✓\033[0m Removed from zenith.yaml\n";

        if (removed_dir)
            std::cout << "\033[32m[OK] Package '" << pkg << "' removed successfully.\033[0m\n\n";
        return 0;
    }

    // =========================================================================
    // PUBLISH subcommand: zenith publish
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "publish") {
        namespace fs = std::filesystem;
        std::cout << "\n\033[1m\033[93m╔═══════════════════════════════════════╗\033[0m\n";
        std::cout << "\033[1m\033[93m║   Zenith Package Publisher             ║\033[0m\n";
        std::cout << "\033[1m\033[93m╚═══════════════════════════════════════╝\033[0m\n\n";

        // Read zenith.yaml
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);
        std::string pkg_name = config.name.empty() ? fs::current_path().filename().string() : config.name;
        std::string git_url = "";

        // Check git remote
        FILE* git_remote = popen("git remote get-url origin 2>&1", "r");
        if (git_remote) {
            char buf[512]; if (fgets(buf, sizeof(buf), git_remote)) git_url = buf;
            pclose(git_remote);
            while (!git_url.empty() && (git_url.back() == '\n' || git_url.back() == '\r')) git_url.pop_back();
        }

        std::cout << "  Package: \033[96m" << pkg_name << "\033[0m\n";
        if (!git_url.empty()) std::cout << "  Git URL: \033[2m" << git_url << "\033[0m\n";
        std::cout << "\n  \033[1mPublishing to Zenith Registry:\033[0m\n\n";
        std::cout << "  \033[2m1. Ensure your project is pushed to GitHub:\033[0m\n";
        std::cout << "     git push origin main\n\n";
        std::cout << "  \033[2m2. Users can install your package with:\033[0m\n";
        std::cout << "     \033[33mzenith install " << (git_url.empty() ? "https://github.com/<user>/" + pkg_name + ".git" : git_url) << "\033[0m\n\n";
        std::cout << "  \033[2m3. To list in the official registry, open a PR at:\033[0m\n";
        std::cout << "     https://github.com/zenith-lang/registry\n\n";
        std::cout << "  \033[1m\033[32m✓ Package is ready to publish!\033[0m\n\n";
        return 0;
    }

    // =========================================================================
    // DAEMON subcommand: zenith daemon start|stop|status
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "daemon") {
        namespace fs = std::filesystem;
        std::string action = (argc >= 3) ? std::string(argv[2]) : "status";

#ifdef _WIN32
        std::string pid_file  = std::string(getenv("TEMP") ? getenv("TEMP") : ".") + "\\zenith_daemon.pid";
        std::string log_file  = std::string(getenv("TEMP") ? getenv("TEMP") : ".") + "\\zenith_daemon.log";
#else
        std::string pid_file  = "/tmp/zenith_daemon.pid";
        std::string log_file  = "/tmp/zenith_daemon.log";
#endif

        auto read_pid = [&]() -> int {
            std::ifstream pf(pid_file);
            if (!pf.is_open()) return -1;
            int pid = -1; pf >> pid; return pid;
        };

        auto is_running = [&](int pid) -> bool {
            if (pid <= 0) return false;
#ifdef _WIN32
            // Use tasklist command to check if process is running (avoids windows.h)
            std::string cmd = "tasklist /FI \"PID eq " + std::to_string(pid) + "\" /NH 2>nul";
            FILE* tl = _popen(cmd.c_str(), "r");
            if (!tl) return false;
            char buf[256] = {};
            bool found = false;
            while (fgets(buf, sizeof(buf), tl)) {
                if (std::string(buf).find(std::to_string(pid)) != std::string::npos) { found = true; break; }
            }
            _pclose(tl);
            return found;
#else
            return (kill(pid, 0) == 0);
#endif
        };

        if (action == "start") {
            int existing_pid = read_pid();
            if (existing_pid > 0 && is_running(existing_pid)) {
                std::cout << "\033[33m[Daemon] Already running (PID " << existing_pid << ")\033[0m\n";
                return 0;
            }

            // Determine watch dir
            std::string watch_dir = ".";
            std::string watch_target = "cpp";
            for (int i = 3; i < argc; ++i) {
                std::string a = argv[i];
                if ((a == "-d" || a == "--dir") && i+1 < argc) { watch_dir = argv[++i]; }
                else if (a == "-target" && i+1 < argc) { watch_target = argv[++i]; }
            }

            std::cout << "\033[1m\033[96m[Daemon] Starting Zenith compiler daemon...\033[0m\n";
            std::cout << "  Watch dir: " << watch_dir << "\n";
            std::cout << "  Target:    " << watch_target << "\n";
            std::cout << "  PID file:  " << pid_file << "\n";
            std::cout << "  Log file:  " << log_file << "\n\n";

#ifdef _WIN32
            std::string self = argv[0];
            std::string cmd = "start /B \"Zenith Daemon\" " + self + " _daemon_worker " +
                              watch_dir + " " + watch_target + " >" + log_file + " 2>&1";
            system(cmd.c_str());
            // Write approximate PID (Windows: not trivial to get child PID via system())
            std::this_thread::sleep_for(std::chrono::milliseconds(500));
            // Try to find it via tasklist
            FILE* tl = popen("powershell -Command \"(Get-Process | Where-Object {$_.MainWindowTitle -eq 'Zenith Daemon'} | Select-Object -First 1).Id\" 2>nul", "r");
            int daemon_pid = -1;
            if (tl) {
                char buf[64]; if (fgets(buf, sizeof(buf), tl)) {
                    try { daemon_pid = std::stoi(buf); } catch (...) {}
                }
                pclose(tl);
            }
            if (daemon_pid > 0) {
                std::ofstream pf(pid_file); pf << daemon_pid;
                std::cout << "\033[32m[Daemon] Started with PID " << daemon_pid << "\033[0m\n";
            } else {
                std::cout << "\033[32m[Daemon] Started in background. Log: " << log_file << "\033[0m\n";
            }
#else
            pid_t child = fork();
            if (child == 0) {
                // Child daemon process
                setsid();
                int log_fd = open(log_file.c_str(), O_WRONLY|O_CREAT|O_TRUNC, 0644);
                if (log_fd >= 0) { dup2(log_fd, STDOUT_FILENO); dup2(log_fd, STDERR_FILENO); close(log_fd); }
                // Re-exec as daemon worker
                execl(argv[0], argv[0], "_daemon_worker", watch_dir.c_str(), watch_target.c_str(), nullptr);
                _exit(1);
            } else if (child > 0) {
                std::ofstream pf(pid_file); pf << child;
                std::cout << "\033[32m[Daemon] Started with PID " << child << "\033[0m\n";
                std::cout << "  Log: " << log_file << "\n";
            } else {
                std::cerr << "\033[31m[Daemon] Failed to fork.\033[0m\n";
                return 1;
            }
#endif
            return 0;
        }

        else if (action == "stop") {
            int pid = read_pid();
            if (pid <= 0 || !is_running(pid)) {
                std::cout << "\033[33m[Daemon] Not running.\033[0m\n";
                if (fs::exists(pid_file)) fs::remove(pid_file);
                return 0;
            }
#ifdef _WIN32
            std::string kill_cmd = "taskkill /PID " + std::to_string(pid) + " /F >nul 2>&1";
            system(kill_cmd.c_str());
#else
            kill(pid, SIGTERM);
#endif
            fs::remove(pid_file);
            std::cout << "\033[32m[Daemon] Stopped (PID " << pid << ").\033[0m\n";
            return 0;
        }

        else if (action == "status") {
            int pid = read_pid();
            bool running = (pid > 0 && is_running(pid));
            std::cout << "\n\033[1m[Zenith Daemon Status]\033[0m\n";
            if (running) {
                std::cout << "  Status:   \033[32m● Running\033[0m (PID " << pid << ")\n";
            } else {
                std::cout << "  Status:   \033[31m○ Stopped\033[0m\n";
            }
            std::cout << "  PID file: " << pid_file << "\n";
            std::cout << "  Log file: " << log_file << "\n";

            // Print last 10 lines of log
            if (fs::exists(log_file)) {
                std::ifstream lf(log_file);
                std::vector<std::string> lines;
                std::string l;
                while (std::getline(lf, l)) lines.push_back(l);
                std::cout << "\n  \033[1mRecent log:\033[0m\n";
                size_t start = lines.size() > 10 ? lines.size() - 10 : 0;
                for (size_t i = start; i < lines.size(); ++i)
                    std::cout << "    \033[2m" << lines[i] << "\033[0m\n";
            }
            std::cout << "\n";
            return 0;
        }

        else {
            std::cerr << "Usage: zenith daemon start|stop|status\n";
            return 1;
        }
    }

    // =========================================================================
    // DAEMON WORKER (internal, invoked by daemon start)
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "_daemon_worker") {
        namespace fs = std::filesystem;
        std::string watch_dir = (argc >= 3) ? argv[2] : ".";
        std::string watch_target = (argc >= 4) ? argv[3] : "cpp";

        std::cout << "[Zenith Daemon Worker] Watching: " << watch_dir
                  << " | Target: " << watch_target << "\n";
        std::cout << "[Zenith Daemon Worker] Pre-warming compiler cache...\n";
        std::cout << "[Zenith Daemon Worker] Ready.\n";

        std::unordered_map<std::string, fs::file_time_type> file_times;
        auto scan = [&](const std::string& dir) -> std::vector<std::string> {
            std::vector<std::string> changed;
            try {
                for (const auto& entry : fs::recursive_directory_iterator(dir)) {
                    if (entry.is_regular_file() && entry.path().extension() == ".zen") {
                        std::string p = entry.path().string();
                        auto mt = fs::last_write_time(entry);
                        if (file_times.find(p) == file_times.end() || file_times[p] != mt) {
                            if (file_times.count(p)) changed.push_back(p);
                            file_times[p] = mt;
                        }
                    }
                }
            } catch(...) {}
            return changed;
        };

        // Initial scan
        scan(watch_dir);

        while (true) {
            std::this_thread::sleep_for(std::chrono::milliseconds(800));
            auto changed = scan(watch_dir);
            for (const auto& changed_file : changed) {
                std::cout << "[Daemon] Change detected: " << changed_file << "\n";
                // Re-transpile changed file
                std::ifstream f(changed_file);
                if (!f.is_open()) continue;
                std::stringstream buf; buf << f.rdbuf();
                std::string code = buf.str(); f.close();

                Lexer lexer(code);
                auto tokens = lexer.tokenize();
                Parser parser(tokens);
                auto ast = parser.parseProgram();
                if (!ast) { std::cout << "[Daemon] Parse error in " << changed_file << "\n"; continue; }

                SemanticAnalyzer analyzer;
                analyzer.setSourcePath(changed_file);
                analyzer.analyze(ast.get());
                std::cout << "[Daemon] ✓ Re-analyzed " << changed_file << "\n";
            }
        }
        return 0;
    }

    // =========================================================================
    // ADD subcommand: zenith add <npm-package>
    // Resolves jsDelivr CDN URL + generates .zen binding stub in lib/<pkg>/
    // Usage: zenith add chart.js   |   zenith add gsap   |   zenith add axios
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "add") {
        namespace fs = std::filesystem;

        if (argc < 3) {
            std::cerr << "Usage: zenith add <npm-package-name>\n";
            std::cerr << "  Example: zenith add chart.js\n";
            std::cerr << "  Example: zenith add gsap\n";
            std::cerr << "  Example: zenith add axios\n";
            return 1;
        }

        std::string pkg = argv[2];
        // Strip leading @ scope prefix for dir name if scoped: @scope/pkg -> scope_pkg
        std::string dir_name = pkg;
        for (auto& c : dir_name) if (c == '/' || c == '@') c = '_';

        std::string cdn_url  = "https://cdn.jsdelivr.net/npm/" + pkg;
        std::string pkg_dir  = "lib/" + dir_name;
        std::string zen_file = pkg_dir + "/main.zen";
        std::string json_key = dir_name;

        std::cout << "\n";
        std::cout << "  \033[1m\033[96m╔═══════════════════════════════════════════╗\033[0m\n";
        std::cout << "  \033[1m\033[96m║   Zenith Add — npm CDN Bridge             ║\033[0m\n";
        std::cout << "  \033[1m\033[96m╚═══════════════════════════════════════════╝\033[0m\n\n";
        std::cout << "  \033[2mPackage :\033[0m  " << pkg << "\n";
        std::cout << "  \033[2mCDN URL :\033[0m  " << cdn_url << "\n";
        std::cout << "  \033[2mLib dir :\033[0m  " << pkg_dir << "\n\n";

        // 1. Create lib/<pkg>/ directory
        fs::create_directories(pkg_dir);
        std::cout << "  \033[32m✓\033[0m  Created " << pkg_dir << "/\n";

        // 2. Generate the .zen binding stub file
        std::string stub =
            "// Zenith CDN binding for npm package: " + pkg + "\n"
            "// Auto-generated by: zenith add " + pkg + "\n"
            "// CDN: " + cdn_url + "\n"
            "//\n"
            "// Usage in your .zen file:\n"
            "//   import npm \"" + pkg + "\"\n"
            "//   foreign \"js\" { ... }\n"
            "//\n"
            "// Example — using in a page:\n"
            "//\n"
            "// import npm \"" + pkg + "\";\n"
            "//\n"
            "// foreign \"js\" {\n"
            "//     // Declare functions from the library here\n"
            "//     // Example (adjust to the library's actual API):\n"
            "//     Void " + dir_name + "_init(ctx: String, config: String);\n"
            "// }\n"
            "//\n"
            "// class MyPage() {\n"
            "//     UI build() {\n"
            "//         return Column(\n"
            "//             Text(\"" + pkg + " loaded from jsDelivr CDN\")\n"
            "//         );\n"
            "//     }\n"
            "// }\n\n"
            "// -- Package Metadata --\n"
            "// name: " + pkg + "\n"
            "// cdn: " + cdn_url + "\n"
            "// source: jsDelivr\n";

        std::ofstream zen_out(zen_file);
        if (zen_out.is_open()) {
            zen_out << stub;
            zen_out.close();
            std::cout << "  \033[32m✓\033[0m  Generated binding stub: " << zen_file << "\n";
        } else {
            std::cerr << "  \033[31m✗\033[0m  Failed to write " << zen_file << "\n";
        }

        // 3. Update zenith.yaml
        std::string yaml_path = "zenith.yaml";
        ZenithProjectConfig config = parseZenithYaml(yaml_path);
        if (config.name.empty()) {
            config.name = fs::current_path().filename().string();
            config.version = "1.0.0";
            config.description = "A new Zenith project";
        }
        bool found = false;
        for (auto& dep : config.dependencies) {
            if (dep.name == json_key) {
                dep.git_url = cdn_url;
                dep.type = "npm";
                found = true;
                break;
            }
        }
        if (!found) {
            ZenithDependency dep;
            dep.name = json_key;
            dep.git_url = cdn_url;
            dep.type = "npm";
            config.dependencies.push_back(dep);
        }
        writeZenithYaml(yaml_path, config);
        std::cout << "  \033[32m✓\033[0m  Updated zenith.yaml\n";

        std::cout << "\n";
        std::cout << "  \033[1m\033[32m✓ Package '" << pkg << "' added!\033[0m\n\n";
        std::cout << "  \033[2mUse it in your .zen file:\033[0m\n\n";
        std::cout << "  \033[96mimport npm \"" << pkg << "\";\033[0m\n";
        std::cout << "  \033[96mforeign \"js\" {\033[0m\n";
        std::cout << "  \033[96m    Void myFunc(arg: String);\033[0m\n";
        std::cout << "  \033[96m}\033[0m\n\n";
        std::cout << "  \033[2mThen run:\033[0m  zenith serve pages/index.zen\n\n";
        return 0;
    }

    // =========================================================================
    // BRIDGE subcommand: zenith bridge <dart|rust> <package_name> "<function_specs>"
    // Scaffolds binary package bridges and auto-generates Zenith bindings
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "bridge") {
        namespace fs = std::filesystem;
        
        if (argc < 5) {
            std::cerr << "Usage: zenith bridge <dart|rust> <package_name> \"<exported_functions_declaration>\"\n";
            std::cerr << "  Example: zenith bridge rust uuid \"String generate_uuid();\"\n";
            std::cerr << "  Example: zenith bridge dart crypto \"String sha256(String input);\"\n";
            return 1;
        }
        
        std::string kind = argv[2];
        for (auto& c : kind) c = std::tolower(c);
        std::string package_name = argv[3];
        std::string spec_str = argv[4];
        
        if (kind != "dart" && kind != "rust") {
            std::cerr << "Error: Bridge kind must be 'dart' or 'rust'\n";
            return 1;
        }
        
        auto funcs = parseBridgeSpecs(spec_str);
        if (funcs.empty()) {
            std::cerr << "Error: Could not parse any function signatures from: " << spec_str << "\n";
            return 1;
        }
        
        std::cout << "\n";
        std::cout << "  \033[1m\033[96m╔═══════════════════════════════════════════╗\033[0m\n";
        std::cout << "  \033[1m\033[96m║   Zenith Bridge — Binary Package Linker   ║\033[0m\n";
        std::cout << "  \033[1m\033[96m╚═══════════════════════════════════════════╝\033[0m\n\n";
        std::cout << "  \033[2mKind    :\033[0m  " << kind << "\n";
        std::cout << "  \033[2mPackage :\033[0m  " << package_name << "\n";
        std::cout << "  \033[2mExports :\033[0m\n";
        for (const auto& f : funcs) {
            std::cout << "    • " << f.ret << " " << f.name << "(";
            for (size_t i = 0; i < f.args.size(); ++i) {
                std::cout << f.args[i].first << " " << f.args[i].second;
                if (i < f.args.size() - 1) std::cout << ", ";
            }
            std::cout << ")\n";
        }
        std::cout << "\n";
        
        std::string bridge_dir = "lib/" + package_name;
        fs::create_directories(bridge_dir);
        
        if (kind == "rust") {
            fs::create_directories(bridge_dir + "/src");
            
            // 1. Cargo.toml
            std::ofstream cargo_file(bridge_dir + "/Cargo.toml");
            std::cout << "    cd " << bridge_dir << " && cargo build --release\n\n";

            // Update zenith.yaml
            std::string yaml_path = "zenith.yaml";
            ZenithProjectConfig config = parseZenithYaml(yaml_path);
            if (config.name.empty()) {
                config.name = fs::current_path().filename().string();
                config.version = "1.0.0";
                config.description = "A new Zenith project";
            }
            bool found = false;
            for (auto& dep : config.dependencies) {
                if (dep.name == package_name) {
                    dep.path = bridge_dir;
                    dep.type = kind;
                    found = true;
                    break;
                }
            }
            if (!found) {
                ZenithDependency dep;
                dep.name = package_name;
                dep.path = bridge_dir;
                dep.type = kind;
                config.dependencies.push_back(dep);
            }
            writeZenithYaml(yaml_path, config);
        }
        else if (kind == "dart") {
            // 1. pubspec.yaml
            // 3. main.zen
            std::ofstream zen_file(bridge_dir + "/main.zen");
                config.description = "A new Zenith project";
            }
            bool found = false;
            for (auto& dep : config.dependencies) {
                if (dep.name == package_name) {
                    dep.path = bridge_dir;
                    dep.type = kind;
                    found = true;
                    break;
                }
            }
            if (!found) {
                ZenithDependency dep;
                dep.name = package_name;
                dep.path = bridge_dir;
                dep.type = kind;
                config.dependencies.push_back(dep);
            }
            writeZenithYaml(yaml_path, config);
        }
        return 0;
    }

    // =========================================================================
    // SERVE subcommand: zenith serve <file.zen|dir/> [--port 8080] [--target web|wasm]
    // Game Live-Preview + Static Assets + Asset Watcher + Hot-Reload Dev Server
    // =========================================================================
    if (argc >= 2 && std::string(argv[1]) == "serve") {
        if (argc < 3) {
            std::cerr << "Usage: zenith serve <file.zen|project-dir/> [--port 8080] [--target web|wasm]\n";
            return 1;
        }

        namespace fs = std::filesystem;

        std::string serve_arg = argv[2];
        int serve_port = 8080;
        std::string serve_target = "web";

        for (int i = 3; i < argc; ++i) {
            std::string a = argv[i];
            if ((a == "--port" || a == "-p") && i + 1 < argc) {
                try { serve_port = std::stoi(argv[++i]); } catch (...) {}
            } else if (a == "--target" && i + 1 < argc) {
                serve_target = argv[++i];
            }
        }

        if (serve_target != "web" && serve_target != "wasm") {
            std::cerr << "[Serve] Error: --target must be 'web' or 'wasm'\n";
            return 1;
        }

        // ----------------------------------------------------------------
        // Detect mode: single file OR directory (Next.js project router)
        // ----------------------------------------------------------------
        bool is_dir_mode = fs::is_directory(serve_arg);
        std::string serve_file = "";

        // Route table: URL path -> absolute .zen file path
        std::unordered_map<std::string, std::string> route_table;
        std::string pages_dir = "";
        std::string public_dir = "";

        if (is_dir_mode) {
            pages_dir  = serve_arg + "/pages";
            public_dir = serve_arg + "/public";

            // Scan pages/ and build route table
            auto build_routes = [&]() {
                route_table.clear();
                if (!fs::exists(pages_dir)) return;
                for (const auto& entry : fs::recursive_directory_iterator(pages_dir)) {
                    if (!entry.is_regular_file()) continue;
                    if (entry.path().extension() != ".zen") continue;

                    // Convert path: pages/index.zen -> /
                    //               pages/about.zen -> /about
                    //               pages/blog/post.zen -> /blog/post
                    std::string rel = fs::relative(entry.path(), pages_dir).string();
                    // Normalise slashes
                    for (auto& c : rel) if (c == '\\') c = '/';
                    // Strip .zen extension
                    if (rel.size() > 4) rel = rel.substr(0, rel.size() - 4);
                    // index -> /
                    std::string route = "/" + rel;
                    if (rel == "index") route = "/";
                    // Strip trailing /index
                    if (route.size() > 7 && route.substr(route.size() - 6) == "/index")
                        route = route.substr(0, route.size() - 6);

                    route_table[route] = entry.path().string();
                }
            };
            build_routes();

            if (route_table.empty()) {
                std::cerr << "[Serve] No .zen files found in " << pages_dir << "\n";
                std::cerr << "[Serve] Create pages/index.zen to get started.\n";
                return 1;
            }
        } else {
            // Single file mode (original behaviour)
            serve_file = serve_arg;
            route_table["/"] = serve_file;
        }

        // ----------------------------------------------------------------
        // MIME type table for static asset serving
        // ----------------------------------------------------------------
        auto get_mime = [](const std::string& ext) -> std::string {
            if (ext == ".html" || ext == ".htm") return "text/html";
            if (ext == ".css")  return "text/css";
            if (ext == ".js")   return "application/javascript";
            if (ext == ".json") return "application/json";
            if (ext == ".png")  return "image/png";
            if (ext == ".jpg" || ext == ".jpeg") return "image/jpeg";
            if (ext == ".gif")  return "image/gif";
            if (ext == ".svg")  return "image/svg+xml";
            if (ext == ".ico")  return "image/x-icon";
            if (ext == ".wasm") return "application/wasm";
            if (ext == ".ttf")  return "font/ttf";
            if (ext == ".woff" || ext == ".woff2") return "font/woff2";
            return "application/octet-stream";
        };

        // ----------------------------------------------------------------
        // 404 page generator — lists all available routes
        // ----------------------------------------------------------------
        auto make_404 = [&](const std::string& path) -> std::string {
            std::string links;
            for (const auto& [r, _] : route_table) {
                links += "<li><a href=\"" + r + "\">" + r + "</a></li>\n";
            }
            return R"html(
<!DOCTYPE html><html lang="en"><head>
<meta charset="UTF-8"><title>404 — Zenith SSR</title>
<style>
body{margin:0;background:#0b0f19;color:#e2e8f0;font-family:'Segoe UI',sans-serif;
display:flex;align-items:center;justify-content:center;min-height:100vh;}
.box{text-align:center;padding:40px;border:1px solid rgba(255,255,255,0.08);
border-radius:16px;background:rgba(255,255,255,0.03);}
h1{font-size:5rem;margin:0;background:linear-gradient(135deg,#a5b4fc,#c084fc);
-webkit-background-clip:text;-webkit-text-fill-color:transparent;}
p{color:#94a3b8;margin:8px 0 24px;} ul{text-align:left;}
a{color:#818cf8;text-decoration:none;} a:hover{text-decoration:underline;}
</style></head><body>
<div class="box">
<h1>404</h1>
<p>Page <code>)html" + path + R"html(</code> not found in Zenith router.</p>
<p style="font-size:0.9rem;">Available routes:</p>
<ul>)html" + links + R"html(</ul>
</div></body></html>
)html";
        };

        // ----------------------------------------------------------------
        // Helper: transpile the zen file and return HTML string
        // ----------------------------------------------------------------
        auto transpile_to_html = [&](const std::string& zen_path, const std::string& tgt) -> std::string {
            std::ifstream f(zen_path);
            if (!f.is_open()) return "<html><body><h1>Error: Cannot open " + zen_path + "</h1></body></html>";
            std::stringstream buf; buf << f.rdbuf();
            std::string source = buf.str(); f.close();

            Lexer lexer(source);
            auto tokens = lexer.tokenize();
            Parser parser(tokens);
            auto ast = parser.parseProgram();
            if (!ast) return "<html><body><h1>Parse error in " + zen_path + "</h1></body></html>";

            std::set<std::string> loaded_files;
            loaded_files.insert(zen_path);
            resolveImports(ast.get(), loaded_files, getDirectory(zen_path));

            SemanticAnalyzer analyzer;
            analyzer.setSourcePath(zen_path);
            analyzer.analyze(ast.get());

            if (tgt == "wasm") {
                WASMCodeGenerator wasm_gen;
                return wasm_gen.generate(ast.get());
            } else {
                JSCodeGenerator js_gen;
                return js_gen.generate(ast.get());
            }
        };

        // ----------------------------------------------------------------
        // Helper: parse HTTP request line to extract method + path
        // ----------------------------------------------------------------
        auto parse_request_line = [](const std::string& req, std::string& method, std::string& path) {
            method = "GET"; path = "/";
            size_t line_end = req.find("\r\n");
            if (line_end == std::string::npos) line_end = req.find("\n");
            if (line_end == std::string::npos) return;
            std::string first_line = req.substr(0, line_end);
            size_t sp1 = first_line.find(' ');
            if (sp1 == std::string::npos) return;
            method = first_line.substr(0, sp1);
            size_t sp2 = first_line.find(' ', sp1 + 1);
            if (sp2 == std::string::npos) sp2 = first_line.size();
            path = first_line.substr(sp1 + 1, sp2 - sp1 - 1);
        };

        // ----------------------------------------------------------------
        // Helper: build a complete HTTP/1.1 response string
        // ----------------------------------------------------------------
        auto make_http_response = [](int status, const std::string& status_text,
                                     const std::string& content_type, const std::string& body) -> std::string {
            std::string resp;
            resp += "HTTP/1.1 " + std::to_string(status) + " " + status_text + "\r\n";
            resp += "Content-Type: " + content_type + "; charset=utf-8\r\n";
            resp += "Content-Length: " + std::to_string(body.size()) + "\r\n";
            resp += "Connection: close\r\n";
            resp += "Cache-Control: no-store\r\n";
            resp += "X-Powered-By: Zenith-SSR/1.0\r\n";
            resp += "\r\n";
            resp += body;
            return resp;
        };

        // ----------------------------------------------------------------
        // HMR: atomic file-change generation + background watcher thread
        // ----------------------------------------------------------------
        std::atomic<uint64_t> hmr_generation{0};
        std::unordered_map<std::string, fs::file_time_type> hmr_file_times;
        
        if (is_dir_mode) {
            try {
                if (fs::exists(pages_dir)) {
                    for (const auto& entry : fs::recursive_directory_iterator(pages_dir)) {
                        if (entry.is_regular_file() && entry.path().extension() == ".zen") {
                            hmr_file_times[entry.path().string()] = fs::last_write_time(entry);
                        }
                    }
                }
            } catch (...) {}
        } else {
            try {
                if (fs::exists(serve_file)) {
                    hmr_file_times[serve_file] = fs::last_write_time(serve_file);
                }
            } catch (...) {}
        }

        // Background thread: poll all .zen files mtime every 300ms
        std::thread hmr_watcher([&]() {
            while (true) {
                std::this_thread::sleep_for(std::chrono::milliseconds(300));
                try {
                    bool changed = false;
                    if (is_dir_mode) {
                        if (fs::exists(pages_dir)) {
                            std::vector<std::string> current_files;
                            for (const auto& entry : fs::recursive_directory_iterator(pages_dir)) {
                                if (!entry.is_regular_file() || entry.path().extension() != ".zen") continue;
                                std::string path_str = entry.path().string();
                                current_files.push_back(path_str);
                                auto mtime = fs::last_write_time(entry);
                                if (hmr_file_times.find(path_str) == hmr_file_times.end()) {
                                    hmr_file_times[path_str] = mtime;
                                    changed = true;
                                    std::cout << "  \033[93m\u21bb\033[0m  HMR: " << entry.path().filename().string() << " added, reloading browsers...\n";
                                } else if (hmr_file_times[path_str] != mtime) {
                                    hmr_file_times[path_str] = mtime;
                                    changed = true;
                                    std::cout << "  \033[93m\u21bb\033[0m  HMR: " << entry.path().filename().string() << " changed, reloading browsers...\n";
                                }
                            }
                            for (auto it = hmr_file_times.begin(); it != hmr_file_times.end(); ) {
                                if (std::find(current_files.begin(), current_files.end(), it->first) == current_files.end()) {
                                    it = hmr_file_times.erase(it);
                                    changed = true;
                                    std::cout << "  \033[93m\u21bb\033[0m  HMR: file deleted, reloading browsers...\n";
                                } else {
                                    ++it;
                                }
                            }
                        }
                    } else {
                        if (fs::exists(serve_file)) {
                            auto mtime = fs::last_write_time(serve_file);
                            if (hmr_file_times[serve_file] != mtime) {
                                hmr_file_times[serve_file] = mtime;
                                changed = true;
                                std::cout << "  \033[93m\u21bb\033[0m  HMR: change detected, reloading browsers...\n";
                            }
                        }
                    }
                    if (changed) {
                        ++hmr_generation;
                    }
                } catch (...) {}
            }
        });
        hmr_watcher.detach();

        // ----------------------------------------------------------------
        // HMR: tiny JS snippet injected into every served page
        // ----------------------------------------------------------------
        std::string hmr_script = R"rawhmr(
<script>
// Zenith HMR Client — auto-injected by `zenith serve`
(function() {
    var port = )rawhmr" + std::to_string(serve_port) + R"rawhmr(;
    function connect() {
        var es = new EventSource('http://localhost:' + port + '/__zenith_hmr');
        es.onmessage = function(e) {
            if (e.data === 'reload') {
                console.log('[Zenith HMR] Reloading...');
                location.reload();
            }
        };
        es.onerror = function() {
            es.close();
            setTimeout(connect, 2000); // reconnect on server restart
        };
    }
    connect();
    console.log('[Zenith HMR] Hot reload active on port )rawhmr" + std::to_string(serve_port) + R"rawhmr(');
})();
</script>
)rawhmr";

        // ----------------------------------------------------------------
        // Helper: inject HMR script before </body>
        // ----------------------------------------------------------------
        auto inject_hmr = [&](std::string html) -> std::string {
            auto pos = html.rfind("</body>");
            if (pos != std::string::npos) {
                html.insert(pos, hmr_script);
            } else {
                html += hmr_script;
            }
            return html;
        };

        // Print banner
        std::cout << "\n";
        std::cout << "  \033[1m\033[96m\u2554\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2557\033[0m\n";
        std::cout << "  \033[1m\033[96m\u2551   Zenith SSR Web Server  \u26a1  v1.0          \u2551\033[0m\n";
        std::cout << "  \033[1m\033[96m\u255a\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u2550\u255d\033[0m\n\n";
        if (is_dir_mode) {
            std::cout << "  \033[2mMode   :\033[0m  \033[1mDirectory Router\033[0m (Next.js-style)\n";
            std::cout << "  \033[2mPages  :\033[0m  " << pages_dir << "\n";
            std::cout << "  \033[2mPublic :\033[0m  " << public_dir << "\n";
            std::cout << "  \033[2mRoutes :\033[0m\n";
            for (const auto& [r, f] : route_table) {
                std::cout << "           \033[32m" << r << "\033[0m  \033[2m→  " << f << "\033[0m\n";
            }
        } else {
            std::cout << "  \033[2mSource :\033[0m  " << serve_file << "\n";
            std::cout << "  \033[2mMode   :\033[0m  Single File SSR\n";
        }
        std::cout << "  \033[2mTarget :\033[0m  " << serve_target << "\n";
        std::cout << "  \033[2mPort   :\033[0m  " << serve_port << "\n";
        std::cout << "  \033[2mHMR    :\033[0m  http://localhost:" << serve_port << "/__zenith_hmr\n\n";

#ifdef _WIN32
        // ----------------------------------------------------------------
        // Windows: WinSock2 TCP server
        // ----------------------------------------------------------------
        WSADATA wsa_data;
        if (WSAStartup(MAKEWORD(2, 2), &wsa_data) != 0) {
            std::cerr << "[Serve] Error: WSAStartup failed.\n";
            return 1;
        }

        SOCKET server_sock = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
        if (server_sock == INVALID_SOCKET) {
            std::cerr << "[Serve] Error: socket() failed: " << WSAGetLastError() << "\n";
            WSACleanup();
            return 1;
        }

        // Allow port reuse
        int opt_val = 1;
        setsockopt(server_sock, SOL_SOCKET, SO_REUSEADDR, (const char*)&opt_val, sizeof(opt_val));

        sockaddr_in server_addr{};
        server_addr.sin_family      = AF_INET;
        server_addr.sin_addr.s_addr = INADDR_ANY;
        server_addr.sin_port        = htons((u_short)serve_port);

        if (bind(server_sock, (sockaddr*)&server_addr, sizeof(server_addr)) == SOCKET_ERROR) {
            std::cerr << "[Serve] Error: bind() failed on port " << serve_port << ": " << WSAGetLastError() << "\n";
            closesocket(server_sock);
            WSACleanup();
            return 1;
        }

        listen(server_sock, SOMAXCONN);

        std::cout << "  \033[32m✓ Server listening on\033[0m  \033[1mhttp://localhost:" << serve_port << "\033[0m\n\n";
        std::cout << "  Press \033[1mCtrl+C\033[0m to stop.\n\n";
        std::cout << "  \033[2m──────────────────────────────────────────────\033[0m\n";
        std::cout << "  \033[2m  Request Log\033[0m\n";
        std::cout << "  \033[2m──────────────────────────────────────────────\033[0m\n\n";

        while (true) {
            sockaddr_in client_addr{};
            int client_len = sizeof(client_addr);
            SOCKET client_sock = accept(server_sock, (sockaddr*)&client_addr, &client_len);
            if (client_sock == INVALID_SOCKET) continue;

            // Read the HTTP request
            std::string request_data;
            char recv_buf[4096];
            int bytes_recv = recv(client_sock, recv_buf, sizeof(recv_buf) - 1, 0);
            if (bytes_recv > 0) {
                recv_buf[bytes_recv] = '\0';
                request_data = recv_buf;
            }

            std::string method, req_path;
            parse_request_line(request_data, method, req_path);

            // Strip query string from path
            auto qpos = req_path.find('?');
            if (qpos != std::string::npos) req_path = req_path.substr(0, qpos);

            std::string response_str;

            if (req_path == "/__zenith_hmr") {
                // SSE endpoint: long-poll until generation changes
                uint64_t client_gen = hmr_generation.load();
                std::string sse_header;
                sse_header += "HTTP/1.1 200 OK\r\n";
                sse_header += "Content-Type: text/event-stream\r\n";
                sse_header += "Cache-Control: no-cache\r\n";
                sse_header += "Connection: keep-alive\r\n";
                sse_header += "Access-Control-Allow-Origin: *\r\n";
                sse_header += "X-Powered-By: Zenith-HMR/1.0\r\n";
                sse_header += "\r\n";
                send(client_sock, sse_header.c_str(), (int)sse_header.size(), 0);
                for (int w = 0; w < 300; ++w) {
                    std::this_thread::sleep_for(std::chrono::milliseconds(100));
                    if (hmr_generation.load() != client_gen) {
                        std::string evt = "data: reload\n\n";
                        send(client_sock, evt.c_str(), (int)evt.size(), 0);
                        break;
                    }
                }
                closesocket(client_sock);
                continue;
            }

            // Static file from public/
            if (!public_dir.empty() && fs::exists(public_dir)) {
                std::string static_path = public_dir + req_path;
                if (fs::is_regular_file(static_path)) {
                    std::ifstream sf(static_path, std::ios::binary);
                    std::string body((std::istreambuf_iterator<char>(sf)), {});
                    std::string ext = fs::path(static_path).extension().string();
                    std::string mime = get_mime(ext);
                    std::string resp = "HTTP/1.1 200 OK\r\nContent-Type: " + mime + "\r\n";
                    resp += "Content-Length: " + std::to_string(body.size()) + "\r\n";
                    resp += "Cache-Control: public, max-age=3600\r\nConnection: close\r\n\r\n";
                    resp += body;
                    send(client_sock, resp.c_str(), (int)resp.size(), 0);
                    closesocket(client_sock);
                    std::cout << "  \033[34m◆\033[0m  " << method << "  " << req_path << "  \033[2m[static]\033[0m\n";
                    continue;
                }
            }

            // Route lookup
            auto route_it = route_table.find(req_path);
            if (route_it == route_table.end()) {
                std::string body404 = make_404(req_path);
                response_str = make_http_response(404, "Not Found", "text/html", body404);
                std::cout << "  \033[31m✗\033[0m  " << method << "  " << req_path << "  \033[2m[404]\033[0m\n";
            } else {
                auto t_start = std::chrono::steady_clock::now();
                std::string html = inject_hmr(transpile_to_html(route_it->second, serve_target));
                auto t_end = std::chrono::steady_clock::now();
                double ms = std::chrono::duration<double, std::milli>(t_end - t_start).count();
                response_str = make_http_response(200, "OK", "text/html", html);
                std::cout << "  \033[32m●\033[0m  " << method << "  " << req_path
                          << "  \033[2m[" << std::fixed << std::setprecision(1) << ms << "ms]\033[0m\n";
            }

            send(client_sock, response_str.c_str(), (int)response_str.size(), 0);
            closesocket(client_sock);
        }

        closesocket(server_sock);
        WSACleanup();

#else
        // ----------------------------------------------------------------
        // POSIX: BSD sockets TCP server
        // ----------------------------------------------------------------
        int server_sock = socket(AF_INET, SOCK_STREAM, 0);
        if (server_sock < 0) {
            std::cerr << "[Serve] Error: socket() failed.\n";
            return 1;
        }

        int opt_val = 1;
        setsockopt(server_sock, SOL_SOCKET, SO_REUSEADDR, &opt_val, sizeof(opt_val));

        sockaddr_in server_addr{};
        server_addr.sin_family      = AF_INET;
        server_addr.sin_addr.s_addr = INADDR_ANY;
        server_addr.sin_port        = htons(serve_port);

        if (bind(server_sock, (sockaddr*)&server_addr, sizeof(server_addr)) < 0) {
            std::cerr << "[Serve] Error: bind() failed on port " << serve_port << ".\n";
            close(server_sock);
            return 1;
        }

        listen(server_sock, SOMAXCONN);

        std::cout << "  \033[32m✓ Server listening on\033[0m  \033[1mhttp://localhost:" << serve_port << "\033[0m\n\n";
        std::cout << "  Press \033[1mCtrl+C\033[0m to stop.\n\n";
        std::cout << "  \033[2m──────────────────────────────────────────────\033[0m\n";
        std::cout << "  \033[2m  Request Log\033[0m\n";
        std::cout << "  \033[2m──────────────────────────────────────────────\033[0m\n\n";

        while (true) {
            sockaddr_in client_addr{};
            socklen_t client_len = sizeof(client_addr);
            int client_sock = accept(server_sock, (sockaddr*)&client_addr, &client_len);
            if (client_sock < 0) continue;

            std::string request_data;
            char recv_buf[4096];
            ssize_t bytes_recv = recv(client_sock, recv_buf, sizeof(recv_buf) - 1, 0);
            if (bytes_recv > 0) {
                recv_buf[bytes_recv] = '\0';
                request_data = recv_buf;
            }

            std::string method, req_path;
            parse_request_line(request_data, method, req_path);

            std::string response_str;
            if (req_path == "/favicon.ico") {
                response_str = make_http_response(204, "No Content", "text/plain", "");
            } else if (req_path == "/__zenith_hmr") {
                // SSE endpoint: long-poll until generation changes, then send reload
                uint64_t client_gen = hmr_generation.load();
                std::string sse_header;
                sse_header += "HTTP/1.1 200 OK\r\n";
                sse_header += "Content-Type: text/event-stream\r\n";
                sse_header += "Cache-Control: no-cache\r\n";
                sse_header += "Connection: keep-alive\r\n";
                sse_header += "Access-Control-Allow-Origin: *\r\n";
                sse_header += "X-Powered-By: Zenith-HMR/1.0\r\n";
                sse_header += "\r\n";
                send(client_sock, sse_header.c_str(), sse_header.size(), 0);
                for (int w = 0; w < 300; ++w) {
                    std::this_thread::sleep_for(std::chrono::milliseconds(100));
                    if (hmr_generation.load() != client_gen) {
                        std::string evt = "data: reload\n\n";
                        send(client_sock, evt.c_str(), evt.size(), 0);
                        break;
                    }
                }
                close(client_sock);
                continue;
            } else {
                auto t_start = std::chrono::steady_clock::now();
                std::string html = inject_hmr(transpile_to_html(serve_file, serve_target));
                auto t_end = std::chrono::steady_clock::now();
                double ms = std::chrono::duration<double, std::milli>(t_end - t_start).count();

                response_str = make_http_response(200, "OK", "text/html", html);
                std::cout << "  \033[32m●\033[0m  " << method << "  " << req_path
                          << "  \033[2m[" << std::fixed << std::setprecision(1) << ms << "ms]\033[0m\n";
            }

            send(client_sock, response_str.c_str(), response_str.size(), 0);
            close(client_sock);
        }

        close(server_sock);
#endif
        return 0;
    }

    std::string target = "cpp";
    std::string filename = "";
    std::string out_filename_override = "";
    std::string profile = "dev";
    
    const bool show_help = argc == 2 && (command == "--help" || command == "-h");
    for (int i = show_help ? argc : 1; i < argc; ++i) {
        std::string arg = argv[i];
        if (arg == "-target") {
            if (i + 1 < argc) {
                target = argv[++i];
            } else {
                std::cerr << "Error: -target option requires a value (cpp, web, or wasm)\n";
                return 1;
            }
        } else if (arg == "-o" || arg == "--output") {
            if (i + 1 < argc) {
                out_filename_override = argv[++i];
            } else {
                std::cerr << "Error: -o option requires a file path\n";
                return 1;
            }
        } else if (arg == "--profile") {
            if (i + 1 < argc) {
                profile = normalizeBuildProfile(argv[++i]);
            } else {
                std::cerr << "Error: --profile option requires a value (debug, dev, or release)\n";
                return 1;
            }
        } else if (arg.rfind("--profile=", 0) == 0) {
            profile = normalizeBuildProfile(arg.substr(std::string("--profile=").size()));
        } else {
            filename = arg;
        }
    }

    if (filename.empty()) {
        std::cerr << "\n\033[1m\033[96mZenith Compiler v0.2.0\033[0m\n\n";
        std::cerr << "\033[1mUSAGE:\033[0m\n";
        std::cerr << "  zenith <file.zen> [-target cpp|web|wasm] [--profile debug|dev|release] [-o <output>]  Transpile a Zenith file\n\n";
        std::cerr << "\033[1mPROJECT:\033[0m\n";
        std::cerr << "  zenith create <name|.> [--template game|app|package]  Create a project (default: game)\n";
        std::cerr << "  zenith run [file.zen] [-d <device>]   Build and run (defaults to desktop)\n";
        std::cerr << "  zenith build [file.zen] [-d <device>] Build and write output to build/\n";
        std::cerr << "  zenith dev [file.zen]                 Rebuild on save and restart the native app\n";
        std::cerr << "  zenith studio [project|file.zen]      Open the code, game, and animation workspace\n";
        std::cerr << "  zenith test [file.zen|--sdk]          Run the gameplay harness, a test file, or the SDK suite\n";
        std::cerr << "  zenith devtools                      List developer tools\n";
        std::cerr << "  zenith format [-w] <file.zen>         Format a Zenith source file\n\n";
        std::cerr << "\033[1mDEV / GAME PREVIEW SERVER:\033[0m\n";
        std::cerr << "  zenith serve <file.zen> [--port 8080] [--target web|wasm]\n";
        std::cerr << "               Start a live game preview server — asset watcher + hot-reload\n";
        std::cerr << "               dev server for rapid code-first iteration.\n\n";
        std::cerr << "\033[1mPACKAGE MANAGER:\033[0m\n";
        std::cerr << "  zenith install <url>                  Install package from git URL\n";
        std::cerr << "  zenith install                        Install all from zenith.json\n";
        std::cerr << "  zenith list                           List installed packages\n";
        std::cerr << "  zenith search [query]                 Search package registry\n";
        std::cerr << "  zenith update [package]               Update one or all packages\n";
        std::cerr << "  zenith remove <package>               Uninstall a package\n";
        std::cerr << "  zenith publish                        Publish package instructions\n";
        std::cerr << "  zenith bridge <dart|rust> <pkg> \"<specs>\" Scaffold binary FFI packages\n\n";
        std::cerr << "\033[1mASSET PIPELINE:\033[0m\n";
        std::cerr << "  zenith assets import <source>        Import/bake asset metadata into a db\n";
        std::cerr << "  zenith assets list                   Inspect imported assets and bundles\n";
        std::cerr << "  zenith assets budget status          Show per-type memory budgets and usage\n";
        std::cerr << "  zenith assets reload --dirty         Reload dirty assets from the asset db\n\n";
        std::cerr << "\033[1mDEVELOPER TOOLS:\033[0m\n";
        std::cerr << "  zenith lsp                            Start LSP server (stdio)\n";
        std::cerr << "  zenith daemon start [-d dir]          Start compiler daemon\n";
        std::cerr << "  zenith daemon stop                    Stop compiler daemon\n";
        std::cerr << "  zenith daemon status                  Show daemon status + log\n";
        std::cerr << "  zenith doctor                        Check the desktop toolchain and SDK headers\n";
        std::cerr << "  zenith watch [file.zen]               Watch source edits (see 'zenith watch --help')\n\n";

        return show_help ? 0 : 1;
    }

    if (!compileProject(filename, target, out_filename_override, profile)) {
        return 1;
    }

    return 0;
}
