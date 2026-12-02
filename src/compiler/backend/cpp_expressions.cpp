#include "backend/codegen.h"
#include "cpp_identifier.h"

using zenith::codegen::cppIdentifier;

static bool isMathConstructorName(const std::string& name) {
    return name == "Vec2" || name == "Vec3" || name == "Vec4" || name == "Mat4";
}

static bool isCompileTimeAssetConstructorName(const std::string& name) {
    return name == "texture" || name == "audio" || name == "mesh" || name == "shader" || name == "material";
}

static std::string compileTimeAssetConstructorType(const std::string& name) {
    if (name == "texture") return "TextureHandleView";
    if (name == "audio") return "AudioHandleView";
    if (name == "mesh") return "MeshHandleView";
    if (name == "shader") return "ShaderHandleView";
    if (name == "material") return "MaterialHandleView";
    return "";
}

static bool isNumericTypeName(const std::string& type_name) {
    return type_name == "Int" || type_name == "Float";
}

static bool isVectorTypeName(const std::string& type_name) {
    return type_name == "Vec2" || type_name == "Vec3" || type_name == "Vec4";
}

static bool isMatrixTypeName(const std::string& type_name) {
    return type_name == "Mat4";
}

static bool isMathValueTypeName(const std::string& type_name) {
    return isVectorTypeName(type_name) || isMatrixTypeName(type_name);
}

static std::string inferMathBinaryResult(const std::string& left_type, const std::string& op, const std::string& right_type) {
    if (op == "+" || op == "-") {
        if (left_type == right_type && isMathValueTypeName(left_type)) {
            return left_type;
        }
        return "";
    }

    if (op == "*") {
        if (isVectorTypeName(left_type) && isNumericTypeName(right_type)) return left_type;
        if (isNumericTypeName(left_type) && isVectorTypeName(right_type)) return right_type;
        if (left_type == "Mat4" && right_type == "Mat4") return "Mat4";
        if (left_type == "Mat4" && right_type == "Vec4") return "Vec4";
        if (left_type == "Mat4" && isNumericTypeName(right_type)) return "Mat4";
        return "";
    }

    if (op == "/") {
        if (isVectorTypeName(left_type) && isNumericTypeName(right_type)) return left_type;
        if (left_type == "Mat4" && isNumericTypeName(right_type)) return "Mat4";
        return "";
    }

    return "";
}

static std::string inferGeneratedExpressionType(const ExprNode* expr) {
    if (!expr) return "";
    if (auto* id = dynamic_cast<const IdentifierNode*>(expr)) return id->type_hint;
    if (auto* unary = dynamic_cast<const UnaryExprNode*>(expr)) return unary->type_hint;
    if (auto* str = dynamic_cast<const StringLiteralNode*>(expr)) return "String";
    if (auto* num = dynamic_cast<const NumberLiteralNode*>(expr)) return num->is_float ? "Float" : "Int";
    if (dynamic_cast<const BoolLiteralNode*>(expr)) return "Bool";
    if (auto* list = dynamic_cast<const ListLiteralNode*>(expr)) return list->elements.empty() ? "List<Void>" : "List";
    if (auto* map = dynamic_cast<const MapLiteralNode*>(expr)) return map->entries.empty() ? "Map<Void,Void>" : "Map";
    if (auto* ui = dynamic_cast<const UIComponentNode*>(expr)) {
        if (isMathConstructorName(ui->component_type)) return ui->component_type;
        if (isCompileTimeAssetConstructorName(ui->component_type)) return compileTimeAssetConstructorType(ui->component_type);
        return "";
    }
    if (auto* prop = dynamic_cast<const PropertyAccessNode*>(expr)) {
        const std::string object_type = inferGeneratedExpressionType(prop->object.get());
        if (isVectorTypeName(object_type)) return "Float";
        if (object_type == "Mat4") return "Float";
        if (object_type.rfind("List<", 0) == 0 || object_type == "List") {
            if (prop->property_name == "size" || prop->property_name == "length") return "Int";
        }
        if (object_type.rfind("Map<", 0) == 0 || object_type == "Map") {
            if (prop->property_name == "size" || prop->property_name == "length") return "Int";
        }
        return "";
    }
    if (auto* call = dynamic_cast<const MethodCallNode*>(expr)) {
        const std::string object_type = inferGeneratedExpressionType(call->object.get());
        if (call->method_name == "length" && call->arguments.empty()) {
            if (isVectorTypeName(object_type)) return "Float";
            return "Int";
        }
        if (call->method_name == "lengthSquared" && call->arguments.empty() && isVectorTypeName(object_type)) return "Float";
        if (call->method_name == "normalized" && call->arguments.empty() && isVectorTypeName(object_type)) return object_type;
        return "";
    }
    if (auto* binary = dynamic_cast<const BinaryExprNode*>(expr)) {
        const std::string left_type = inferGeneratedExpressionType(binary->left.get());
        const std::string right_type = inferGeneratedExpressionType(binary->right.get());
        if (binary->op == "=" || binary->op == "+=" || binary->op == "-=" || binary->op == "*=" || binary->op == "/=") {
            return left_type;
        }
        if (binary->op == "+" && (binary->is_string_concat || left_type == "String" || right_type == "String")) {
            return "String";
        }
        const std::string math_result = inferMathBinaryResult(left_type, binary->op, right_type);
        if (!math_result.empty()) return math_result;
        if (isNumericTypeName(left_type) && isNumericTypeName(right_type)) {
            return left_type == "Float" || right_type == "Float" ? "Float" : "Int";
        }
        if (binary->op == "==" || binary->op == "!=" || binary->op == "<" || binary->op == ">" ||
            binary->op == "<=" || binary->op == ">=") {
            return "Bool";
        }
        return "";
    }
    return "";
}

std::string CodeGenerator::generateExpression(ExprNode* expr) {
    if (!expr) return "";
    if (dynamic_cast<NullLiteralNode*>(expr)) return "std::nullopt";
    if (auto* option = dynamic_cast<OptionExprNode*>(expr)) {
        if (!option->value) return "std::nullopt";
        if (inferGeneratedExpressionType(option->value.get()) == "String") {
            return "std::make_optional<std::string>(" + generateExpression(option->value.get()) + ")";
        }
        return "std::make_optional(" + generateExpression(option->value.get()) + ")";
    }
    
    if (auto* await_expr = dynamic_cast<AwaitExprNode*>(expr)) {
        return "zenith::await_val(" + generateExpression(await_expr->expression.get()) + ")";
    }
    if (auto* unary = dynamic_cast<UnaryExprNode*>(expr)) {
        if (unary->op == "!!") {
            return "([](auto&& value) -> decltype(auto) { "
                   "if (!value.has_value()) throw std::runtime_error(\"Null assertion failed: value is null\"); "
                   "return std::forward<decltype(value)>(value).value(); }(" +
                   generateExpression(unary->expression.get()) + "))";
        }
        return unary->op + generateExpression(unary->expression.get());
    }
    if (auto* id = dynamic_cast<IdentifierNode*>(expr)) {
        return cppIdentifier(id->name);
    }
    if (auto* str = dynamic_cast<StringLiteralNode*>(expr)) {
        return "\"" + str->value + "\"";
    }
    if (auto* num = dynamic_cast<NumberLiteralNode*>(expr)) {
        return num->value;
    }
    if (auto* b = dynamic_cast<BoolLiteralNode*>(expr)) {
        return b->value ? "true" : "false";
    }
    if (auto* binary = dynamic_cast<BinaryExprNode*>(expr)) {
        if (binary->op == "??") {
            return std::string(indent_level == 0 ? "([]" : "([&]") +
                   "(const auto& __zenith_option) { using Value = std::decay_t<decltype(*__zenith_option)>; "
                   "return __zenith_option ? *__zenith_option : Value(" +
                   generateExpression(binary->right.get()) + "); }(" +
                   generateExpression(binary->left.get()) + "))";
        }
        if (binary->op == "+" && binary->is_string_concat) {
            return "zenith::concat(" + generateExpression(binary->left.get()) + ", " + generateExpression(binary->right.get()) + ")";
        }
        return generateExpression(binary->left.get()) + " " + binary->op + " " + generateExpression(binary->right.get());
    }
    if (auto* list_lit = dynamic_cast<ListLiteralNode*>(expr)) {
        std::string res = "{";
        for (size_t i = 0; i < list_lit->elements.size(); ++i) {
            res += generateExpression(list_lit->elements[i].get());
            if (i < list_lit->elements.size() - 1) res += ", ";
        }
        res += "}";
        return res;
    }
    if (auto* map_lit = dynamic_cast<MapLiteralNode*>(expr)) {
        std::string res = "{";
        for (size_t i = 0; i < map_lit->entries.size(); ++i) {
            res += "{" + generateExpression(map_lit->entries[i].first.get()) + ", " + generateExpression(map_lit->entries[i].second.get()) + "}";
            if (i < map_lit->entries.size() - 1) res += ", ";
        }
        res += "}";
        return res;
    }
    if (auto* prop = dynamic_cast<PropertyAccessNode*>(expr)) {
        if (prop->property_name == "size" || prop->property_name == "length") {
            return generateExpression(prop->object.get()) + ".size()";
        }
        return generateExpression(prop->object.get()) + "." + cppIdentifier(prop->property_name);
    }
    if (auto* call = dynamic_cast<MethodCallNode*>(expr)) {
        const std::string object_type = inferGeneratedExpressionType(call->object.get());
        if (call->method_name == "run" && call->arguments.empty()) {
            return "zenith::runGameLoop(" + generateExpression(call->object.get()) + ")";
        }
        if (call->method_name == "render") {
            if (auto* inner_call = dynamic_cast<MethodCallNode*>(call->object.get())) {
                if (inner_call->method_name == "build") {
                    return "zenith::runInteractiveLoop(" + generateExpression(inner_call->object.get()) + ")";
                }
            }
        }
        if (call->method_name == "map" && !call->arguments.empty()) {
            std::string list_expr = generateExpression(call->object.get());
            std::string callback_expr = generateExpression(call->arguments[0].get());
            std::string res = "[&]() {\n";
            res += "            std::vector<zenith::UIElement> _mapped_res;\n";
            res += "            for (auto&& _item : " + list_expr + ") {\n";
            res += "                _mapped_res.push_back(" + callback_expr + "(_item));\n";
            res += "            }\n";
            res += "            return _mapped_res;\n";
            res += "        }()";
            return res;
        }
        std::string m_name = call->method_name;
        if (m_name == "push") m_name = "push_back";
        if (m_name == "length" && (object_type.rfind("List<", 0) == 0 || object_type.rfind("Map<", 0) == 0 || object_type == "List" || object_type == "Map")) {
            m_name = "size";
        }
        std::string res = generateExpression(call->object.get()) + "." + m_name + "(";
        for (size_t i = 0; i < call->arguments.size(); ++i) {
            res += generateExpression(call->arguments[i].get());
            if (i < call->arguments.size() - 1) res += ", ";
        }
        res += ")";
        return res;
    }
    if (auto* fcall = dynamic_cast<FunctionCallNode*>(expr)) {
        std::string fname = fcall->function_name;
        if (fname == "String") {
            if (fcall->arguments.empty()) return "std::string()";
            return "zenith::toString(" + generateExpression(fcall->arguments[0].get()) + ")";
        }
        // Map Ref<T>(...) constructor to zenith::mem::make_ref<T>(...)
        // The actual type was stored as just "Ref" in function_name
        if (fname == "Ref") {
            // Handled at VarDecl level via make_ref<T>() — fallback generic call
            std::string res = fname + "(";
            for (size_t i = 0; i < fcall->arguments.size(); ++i) {
                res += generateExpression(fcall->arguments[i].get());
                if (i < fcall->arguments.size() - 1) res += ", ";
            }
            res += ")";
            return res;
        }
        if (fname == "Weak") {
            std::string res = "zenith::mem::Weak<zenith::mem::Managed>(";
            if (!fcall->arguments.empty()) res += generateExpression(fcall->arguments[0].get());
            res += ")";
            return res;
        }
        // Generic FunctionCallNode — emit as regular C++ function call
        std::string res = cppIdentifier(fname) + "(";
        for (size_t i = 0; i < fcall->arguments.size(); ++i) {
            res += generateExpression(fcall->arguments[i].get());
            if (i < fcall->arguments.size() - 1) res += ", ";
        }
        res += ")";
        return res;
    }
    if (auto* lambda = dynamic_cast<LambdaNode*>(expr)) {
        std::string res = "[=](";
        for (size_t i = 0; i < lambda->parameters.size(); ++i) {
            res += mapType(lambda->parameters[i]->type.get()) + " " + lambda->parameters[i]->var_name;
            if (i < lambda->parameters.size() - 1) res += ", ";
        }
        res += ") {\n";
        
        std::stringstream ss;
        std::streambuf* old_buf = static_cast<std::ostream&>(output).rdbuf(ss.rdbuf());
        
        indent_level++;
        for (const auto& s : lambda->body) {
            generateStatement(s.get());
        }
        indent_level--;
        
        static_cast<std::ostream&>(output).rdbuf(old_buf);
        res += ss.str();
        
        for (int i = 0; i < indent_level * 4; ++i) {
            res += " ";
        }
        res += "}";
        return res;
    }

    if (auto* ui = dynamic_cast<UIComponentNode*>(expr)) {
        if (isMathConstructorName(ui->component_type)) {
            std::string res = "zenith::physics::" + ui->component_type + "(";
            for (size_t i = 0; i < ui->children.size(); ++i) {
                res += generateExpression(ui->children[i].get());
                if (i < ui->children.size() - 1) res += ", ";
            }
            res += ")";
            return res;
        }
        if (isCompileTimeAssetConstructorName(ui->component_type)) {
            if (ui->component_type == "texture") {
                return "zenith::game::TextureHandleView{" + generateExpression(ui->children[0].get()) + ", 0, 0, false, 0, 0, 0, 0}";
            }
            if (ui->component_type == "audio") {
                return "zenith::game::AudioHandleView{" + generateExpression(ui->children[0].get()) + ", 0, 0, false, 0.0f, false}";
            }
            if (ui->component_type == "mesh") {
                return "zenith::game::MeshHandleView{" + generateExpression(ui->children[0].get()) + ", 0, 0, false, 0, 0, 0, 0}";
            }
            if (ui->component_type == "shader") {
                return "zenith::game::ShaderHandleView{" + generateExpression(ui->children[0].get()) + ", 0, 0, false, 0}";
            }
            if (ui->component_type == "material") {
                std::string shader_path = ui->children.size() > 1 ? generateExpression(ui->children[1].get()) : "\"\"";
                return "zenith::game::MaterialHandleView{" + generateExpression(ui->children[0].get()) + ", 0, 0, false, " + shader_path + ", 0}";
            }
        }

        std::string res;
        bool is_class = class_names.count(ui->component_type) > 0;
        bool is_fn = function_names.count(ui->component_type) > 0;
        bool is_variable_call = !ui->component_type.empty() && std::islower(static_cast<unsigned char>(ui->component_type[0]));
        bool is_custom = is_class || is_fn || is_variable_call;
        bool is_no_first_param = (!is_custom && ui->component_type == "Slider");
        
        if (is_custom) {
            res = ui->component_type + "(";
        } else {
            res = "zenith::UI::" + ui->component_type + "(";
        }
        
        if (!is_custom) {
            bool is_string_param = (
                ui->component_type == "Text" ||
                ui->component_type == "Button" ||
                ui->component_type == "TextField" ||
                ui->component_type == "Image" ||
                ui->component_type == "Video" ||
                ui->component_type == "Checkbox" ||
                ui->component_type == "Toggle" ||
                ui->component_type == "Dropdown"
            );
            if (is_no_first_param) {
            } else if (is_string_param) {
                if (!ui->children.empty()) {
                    res += generateExpression(ui->children[0].get());
                } else {
                    res += "\"\"";
                }
            } else {
                if (!ui->children.empty()) {
                    res += "zenith::make_children(";
                    for (size_t i = 0; i < ui->children.size(); ++i) {
                        res += generateExpression(ui->children[i].get());
                        if (i < ui->children.size() - 1) res += ", ";
                    }
                    res += ")";
                } else {
                    res += "zenith::make_children()";
                }
            }
        } else {
            if (!ui->children.empty()) {
                for (size_t i = 0; i < ui->children.size(); ++i) {
                    res += generateExpression(ui->children[i].get());
                    if (i < ui->children.size() - 1) res += ", ";
                }
            }
        }
        
        if (!is_custom) {
            res += (is_no_first_param ? "{" : ", {");
            bool first_arg = true;
            for (size_t i = 0; i < ui->named_args.size(); ++i) {
                std::string key = ui->named_args[i].first;
                if (key == "validator") continue;
                std::string val = generateExpression(ui->named_args[i].second.get());
                if (key.rfind("on", 0) == 0) {
                    if (val.front() != '"') {
                        val = "\"" + val + "\"";
                    }
                }
                if (!first_arg) res += ", ";
                res += "{\"" + key + "\", zenith::toString(" + val + ")}";
                first_arg = false;
            }
            res += "}";
        }
        res += ")";
        return res;
    }

    return "";
}
