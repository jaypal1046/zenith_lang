# Quick Start Guide

Get up and running with Zenith in just a few minutes! This guide will walk you through the basics.

## Prerequisites

- Zenith installed (see [Installation Guide](installation.md))
- A text editor or IDE (VS Code recommended)
- Basic programming knowledge

## Step 1. Create a game

```bash
zenith create my_game
cd my_game
```

The game template creates `lib/main.zen` as the entry point, `lib/scenes/starter_scene.zen` for the scene, and `lib/game/movement.zen` for shared movement rules. It also provides `assets/`, a sample harness in `tests/`, and a README with commands and controls. [Game project standard](../PROJECT_STANDARD.md)

New projects include all six platform folders by default. Use `zenith create my_game --platforms windows,web` to generate a subset, or clear the platforms you want to omit in Studio’s **New Zenith Project** dialog.

## Step 2. Build and run the starter scene

Run the following from the project folder with a C++17 toolchain on PATH. Zenith finds the shared runtime headers beside the compiler.

```bash
zenith run
```

Run `zenith run -d web` to open the same 2D starter in a browser. Edit `lib/scenes/starter_scene.zen` to change the scene.

## Step 3. Run the gameplay harness

```bash
zenith test
```

## Step 4. Explore language features

### Variables and Types

```zenith
import std.io;

Void main() {
    // Type inference - no annotation needed!
    let name = "Zenith";           // String
    let version = 1.0;             // Float
    let isAwesome = true;          // Bool
    let numbers = [1, 2, 3, 4, 5]; // List<Int>
    
    // Explicit types
    Int age = 25;
    String greeting = "Hello!";
    
    println(name + " v" + String(version));
    println("Is awesome? " + String(isAwesome));
}
```

### Functions

Put each parameter type before its name. Required parameters come first, followed by any optional parameters with defaults.

```zenith
import std.io;

// Simple function
String greet(String name) {
    return "Hello, " + name + "!";
}

// Function with default parameters
Int add(Int a, Int b = 10) {
    return a + b;
}

// Async function
async String fetchData(String url) {
    String data = await httpGet(url);
    return data;
}

Void main() {
    println(greet("World"));
    println("Sum: " + String(add(5)));      // Uses default b=10
    println("Sum: " + String(add(5, 20)));  // Overrides default
}
```

### Nullable parameters

`Int? score` requires an argument and accepts `null`. Add a default as in
`Int? score = null` to let callers omit it. Pass `Some(0)` to supply a present zero.

```zenith
Int resolveScore(Int? score = null) {
    return score ?? 10;
}
```

Use `score!!` when you require a value. It returns the integer when present and
raises a runtime error when the value is absent. Use `??` when you have a fallback.

### Classes

```zenith
import std.io;

class Person(String name, Int age) {
    // Constructor parameters become fields
    
    String introduce() {
        return "Hi, I'm " + name + " and I'm " + String(age) + " years old.";
    }
    
    Void haveBirthday() {
        age = age + 1;
        println(name + " is now " + String(age));
    }
}

Void main() {
    Person alice = Person("Alice", 30);
    println(alice.introduce());
    alice.haveBirthday();
}
```

### Error Handling

```zenith
import std.io;

Option<Int> safeDivide(Int a, Int b) {
    if (b == 0) {
        return None;
    }
    return Some(a / b);
}

Result<String, String> readFile(String path) {
    // Returns Ok(content) or Err(error_message)
    if (path == "") {
        return Err("Empty path");
    }
    return Ok("File content here");
}

Void main() {
    let result = safeDivide(10, 0);
    
    match result {
        Some(value) => println("Result: " + String(value)),
        None => println("Division by zero!")
    }
    
    let fileResult = readFile("");
    match fileResult {
        Ok(content) => println(content),
        Err(error) => println("Error: " + error)
    }
}
```

## Step 5. Use the package manager

```bash
# Install a package
zenith install https://github.com/zenith-lang/zenith-http.git

# List installed packages
zenith list

# Search for packages
zenith search http

# Add npm package (for web target)
zenith add chart.js
```

## Step 6. Enable LSP in your editor

### VS Code

1. Install the Zenith extension from `vscode-zenith/`
2. Or manually configure in `settings.json`:

```json
{
  "zenith.lsp.command": ["/path/to/zenith", "lsp"]
}
```

### Neovim

Add to your `init.lua`:

```lua
vim.api.nvim_create_autocmd("FileType", {
  pattern = "zenith",
  callback = function()
    vim.lsp.start({
      name = "zenith",
      cmd = { "zenith", "lsp" },
    })
  end,
})
```

## Next Steps

Now that you know the basics, explore:

- [Language Guide](../language-guide/syntax.md) - Deep dive into syntax
- [UI Components](../ui/components.md) - Build beautiful interfaces
- [Cookbook](../cookbook/hello-world.md) - Real-world examples
- [Advanced Topics](../advanced/concurrency.md) - Master concurrency and AI

## Quick Reference Card

| Concept | Syntax | Example |
|---------|--------|---------|
| Variable | `let name = value` | `let x = 42` |
| Function | `Type name(params) { }` | `Int add(Int a, Int b) { return a + b; }` |
| Class | `class Name(fields) { }` | `class Point(Int x, Int y) { }` |
| If statement | `if (cond) { } else { }` | `if (x > 0) { println("positive"); }` |
| Loop | `while (cond) { }` | `while (i < 10) { i = i + 1; }` |
| Import | `import module;` | `import std.io;` |
| Print | `println(value)` | `println("Hello")` |

## Getting Help

- Documentation: [docs/INDEX.md](INDEX.md)
- Issues: [GitHub Issues](https://github.com/jaypal1046/zenith_lang/issues)
- Community: [INSERT DISCORD/SLACK LINK]

Happy coding with Zenith! 🚀

---

*Last updated: January 2024*
