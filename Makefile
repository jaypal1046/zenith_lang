CXX = g++
CXXFLAGS = -O3 -std=c++17 -Iinclude

# Platform-specific linker flags
UNAME := $(shell uname -s 2>/dev/null || echo Windows)
ifeq ($(OS),Windows_NT)
    LDFLAGS = -lws2_32 -lwinhttp -lopengl32 -lpthread
    TARGET = zenith.exe
    PYTHON = py
else ifeq ($(UNAME),Darwin)
    # macOS
    LDFLAGS = -framework Cocoa -lpthread -ldl $(shell python3-config --ldflags)
    CXXFLAGS += $(shell python3-config --includes)
    TARGET = zenith
    PYTHON = python3
else
    # Linux and other POSIX systems
    LDFLAGS = -lpthread -ldl $(shell python3-config --ldflags) $(shell pkg-config --libs gtk+-3.0 2>/dev/null || echo "")
    CXXFLAGS += $(shell python3-config --includes) $(shell pkg-config --cflags gtk+-3.0 2>/dev/null || echo "")
    TARGET = zenith
    PYTHON = python3
endif

SRC = src/cli/main.cpp \
      src/compiler/frontend/lexer.cpp \
      src/compiler/frontend/parser.cpp \
      src/compiler/frontend/semantic.cpp \
      src/compiler/frontend/formatter.cpp \
      src/tooling/lsp/lsp.cpp \
      src/compiler/backend/codegen.cpp \
      src/compiler/backend/cpp_expressions.cpp \
      src/compiler/backend/cpp_classes.cpp \
      src/compiler/backend/js_codegen.cpp \
      src/compiler/backend/wasm_codegen.cpp

all: $(TARGET)

$(TARGET): $(SRC)
	$(CXX) $(CXXFLAGS) $^ -o $@ $(LDFLAGS)

clean:
	rm -rf $(TARGET) tests/sandbox tests/ui_tests/gallery.cpp tests/ui_tests/main.cpp tests/language_tests/*.cpp

check: all
	$(PYTHON) tests/run_tests.py

distcheck: check
