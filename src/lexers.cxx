// Finds the modules of Lexilla that `core/src/languages.rs` names.
#include <cstring>

#include "ILexer.h"
#include "LexerModule.h"

#define MODULES(USE) \
	USE(lmBash) USE(lmBatch) USE(lmCmake) USE(lmCPP) USE(lmCss) USE(lmDart) USE(lmDiff) USE(lmHaskell) \
	USE(lmHTML) USE(lmJSON) USE(lmJulia) USE(lmLatex) USE(lmLua) USE(lmMake) USE(lmNim) USE(lmPascal) \
	USE(lmPerl) USE(lmPowerShell) USE(lmProps) USE(lmPython) USE(lmR) USE(lmRuby) USE(lmRust) USE(lmSQL) \
	USE(lmTOML) USE(lmVB) USE(lmXML) USE(lmYAML) USE(lmZig)

#define DECLARE(module) extern const Lexilla::LexerModule module;
MODULES(DECLARE)

extern "C" void *create_lexer(const char *name) {
#define IS_IT(module) if (std::strcmp(module.languageName, name) == 0) return module.Create();
	MODULES(IS_IT)
	return nullptr;
}
