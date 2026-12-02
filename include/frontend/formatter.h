#ifndef FORMATTER_H
#define FORMATTER_H

#include "../ast/ast.h"
#include <string>
#include <sstream>

class Formatter {
private:
    int indent_level = 0;
    std::stringstream output;

    void indent();
    void formatStatement(ASTNode* node);
    void formatExpression(ExprNode* expr);
    void formatPattern(PatternNode* pattern);
    void formatType(TypeNode* type);
    void formatParameters(const std::vector<std::unique_ptr<VarDeclNode>>& parameters);

public:
    Formatter() = default;
    static std::string typeText(const TypeNode* type);
    std::string format(ProgramNode* program);
};

#endif // FORMATTER_H
