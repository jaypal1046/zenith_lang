"""Build the static Zenith docs and compile the playable input example."""

import argparse
from html import escape, unescape
import json
from pathlib import Path
import os
import re
import shutil
from string import Template
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "build" / "docs-site"
SITE = ROOT / "docs" / "site"
EXAMPLES = ROOT / "examples" / "game_sdk"
SDK_HEADERS = ROOT / "engine" / "include" / "zenith" / "game"
SDK_SOURCES = sorted([SDK_HEADERS / "zenith_game.h", *SDK_HEADERS.glob("*/*.h")])
SEMANTIC_SOURCE = ROOT / "src" / "compiler" / "frontend" / "semantic.cpp"
INPUT_EXAMPLE = EXAMPLES / "gameplay_input.zen"
HEADING = re.compile(r'<h2 id="([a-z0-9-]+)">([^<]+)</h2>')
SYMBOL = re.compile(r'<dt id="([a-z0-9-]+)"><code>([^<]+)</code></dt>')
SNIPPET = re.compile(r"{{example:([a-zA-Z0-9_.-]+)}}")
METHOD_ENTRY = re.compile(r'\{"(\w+)", \{"([^"]+)", \{((?:"[^"]+"(?:, )?)*)\}\}\},?')
QUOTED_TYPE = re.compile(r'"([^"]+)"')
PROPERTY_ENTRY = re.compile(r'\{"(\w+)", "([^"]+)"\},?')
VIEW_ENTRY = re.compile(r'\{"(\w+)", \{\s*((?:\{"\w+", "[^"]+"\},?\s*)*)\}\},?')
ZENITH_TOKEN = re.compile(
    r'(?P<comment>//[^\n]*)|(?P<string>"(?:\\.|[^"\\])*")|'
    r'(?P<keyword>\b(?:import|class|struct|interface|implements|let|if|else|for|while|match|'
    r'return|break|continue|foreign|async|await|true|false)\b)|'
    r'(?P<number>\b\d+(?:\.\d+)?\b)'
)
GROUPS = (
    ("Get started", (
        ("overview", "Zenith documentation", "Build games with the Zenith language and runtime. Start with the tutorials, then use the language and SDK references as you write your own scenes."),
        ("install", "Install Zenith", "Set up GCC and build the Zenith compiler from source on Windows."),
        ("first-program", "Write your first program", "Write and run a Zenith program from the terminal."),
        ("first-game", "Build your first game", "Create a game project, draw a square, and move it with the keyboard."),
        ("collect-tokens", "Build a token collection game", "Build a complete 2D game with scoring, trigger detection, a win screen, and restart."),
        ("first-3d", "Build your first 3D scene", "Run a textured 3D scene, add lighting, and trace missing geometry or textures."),
        ("compare-languages", "Compare game programming languages", "Translate syntax and game-loop concepts from GDScript, Unity C#, Unreal C++, and Defold Lua to Zenith."),
    )),
    ("Language", (
        ("language", "Language basics", "Learn how Zenith declares variables, defines functions, and controls execution."),
        ("classes", "Classes and objects", "Group data and behavior in a class, then use that pattern to write a scene."),
        ("types", "Types and collections", "Use primitives, lists, vectors, and asset references."),
        ("interop", "Imports and native interop", "Use the standard library and understand the boundaries of foreign functions and package tooling."),
        ("async", "Async and background work", "Use futures outside the game loop and deliver scene results through callbacks."),
    )),
    ("Game development", (
        ("scenes", "Scene lifecycle", "Learn when the native host loads a scene, processes input, steps physics, and draws."),
        ("world", "Entities and prefabs", "Work with components, hierarchies, prefab builders, and streamed scene groups."),
        ("streaming", "Build a reusable scene region", "Register a prefab, load a region, and check entity ownership after unloading."),
        ("input", "Keyboard and mouse input", "Read key state, respond to transitions, and manage mouse capture."),
        ("camera-controls", "Camera controls and aim settings", "Follow Motor Hall's input flow for mouse look, focus loss, pause, and aim settings."),
        ("physics", "Physics and movement", "Set up colliders, move a character, and query the world."),
        ("rendering", "Cameras and rendering", "Draw 2D and 3D worlds and use the lighting and animation paths demonstrated by Motor Hall."),
        ("assets", "Load and render assets", "Resolve game asset paths, draw a textured 3D mesh, and load assets asynchronously."),
        ("asset-workflow", "Build an asset bundle", "Import a texture, organize it in a bundle, bake metadata, and inspect budget usage."),
        ("animation", "Author a 3D animation", "Read and edit Zenith's text rig format, bind it to a mesh, and play a clip."),
        ("hud", "Canvas and game UI", "Draw a HUD with the native scene callback and find the game's UI helpers."),
        ("audio", "Audio", "Use scene audio sources and distinguish playback from mixing and spatial calculations."),
        ("systems", "Gameplay systems", "Find existing gameplay helpers for state, events, AI, world building, and presentation."),
        ("native-gameplay", "Native gameplay state and saves", "Use the C++ state stack, event bus, and key-value saves in a headless example."),
        ("examples", "Examples", "Try compiled demos and browse Zenith game sources by filename."),
    )),
    ("Tools and deployment", (
        ("workflow", "Development workflow", "Build and iterate on a project, isolate compiler failures, and use the editor tooling."),
        ("testing", "Test and debug games", "Use the gameplay harness and run targeted headless and native SDK checks."),
        ("platforms", "Platform support", "Check the current development and testing path for each compiler target."),
        ("packaging", "Package the SDK", "Build and check the Windows source SDK bundle, and understand the distinction from game distribution."),
        ("troubleshooting", "Troubleshooting", "Diagnose common build, scene, input, asset, and async failures."),
    )),
    ("Reference", (
        ("scene-api", "Scene API", "Look up common Zenith scene methods, their parameters, and rendering settings."),
        ("scene-signatures", "Scene signature index", "Search compiler-registered scene methods, properties, and component view fields."),
        ("cli", "CLI reference", "Find the syntax for project, compiler, asset, package, and editor commands."),
        ("sdk-index", "Native SDK header index", "Browse every game header in this checkout and open its local source."),
        ("architecture", "Engine architecture", "Trace a Zenith program from parsing and code generation to the platform runtime and game loop."),
        ("compiler-development", "Develop the compiler and runtime", "Trace a compiler change across type checking and code generation, and verify its behavior."),
    )),
)


def page_url(slug):
    return "index.html" if slug == "overview" else f"{slug}.html"


def render_navigation(current):
    groups = []
    for group, pages in GROUPS:
        links = []
        for slug, title, _ in pages:
            active = ' aria-current="page"' if current == slug else ""
            links.append(f'<li><a href="{page_url(slug)}"{active}>{escape(title)}</a></li>')
        groups.append(f'<details class="nav-group" open><summary>{escape(group)}</summary><ul>{"".join(links)}</ul></details>')
    return "\n".join(groups)


def render_outline(headings):
    links = "".join(f'<li><a href="#{anchor}">{title}</a></li>' for anchor, title in headings)
    return (
        f'<aside class="outline"><nav aria-label="On this page"><h2>On this page</h2><ul>{links}</ul></nav></aside>',
        f'<details class="inline-outline"><summary>On this page</summary><nav aria-label="On this page"><ul>{links}</ul></nav></details>',
    )


def render_pagination(previous, following):
    links = []
    for label, entry in (("Previous", previous), ("Next", following)):
        if entry:
            slug, title, _ = entry
            relation = "prev" if label == "Previous" else "next"
            links.append(f'<a href="{page_url(slug)}" rel="{relation}"><span>{label}</span>{escape(title)}</a>')
    return f'<nav class="pagination" aria-label="Adjacent pages">{"".join(links)}</nav>'


def index_text(markup):
    return " ".join(unescape(re.sub(r"<[^>]+>", " ", markup)).split())


def highlight_zenith(code):
    pieces = []
    position = 0
    for match in ZENITH_TOKEN.finditer(code):
        pieces.append(escape(code[position:match.start()]))
        pieces.append(f'<span class="token-{match.lastgroup}">{escape(match[0])}</span>')
        position = match.end()
    pieces.append(escape(code[position:]))
    return "".join(pieces)


def render_catalog(paths, directory, page, context):
    items = []
    entries = []
    for path in paths:
        anchor = path.stem.replace("_", "-")
        name = escape(path.name)
        items.append(f'<li id="{anchor}"><a href="{directory}/{name}"><code>{name}</code></a></li>')
        entries.append(dict(url=f"{page}.html#{anchor}", title=path.name, context=context,
                            text=path.stem.replace("_", " ")))
    return '<ul class="source-catalog">\n' + "\n".join(items) + "\n</ul>", entries


def registered_entries(source, function, pattern):
    start = source.index("= {", source.index(f" {function}(")) + len("= {")
    end = source.index("\n    };", start)
    initializer = source[start:end]
    matches = pattern.findall(initializer)
    if not matches or pattern.sub("", initializer).strip():
        raise ValueError(f"Update the docs reader for {function} in {SEMANTIC_SOURCE.name}.")
    return matches


def render_scene_signatures():
    source = SEMANTIC_SOURCE.read_text(encoding="utf-8")
    methods = registered_entries(source, "lookupBuiltinSceneMethod", METHOD_ENTRY)
    properties = registered_entries(source, "lookupBuiltinScenePropertyType", PROPERTY_ENTRY)
    views = registered_entries(source, "lookupBuiltinComponentViewPropertyType", VIEW_ENTRY)
    index = []

    def table(items, kind, context):
        rows = []
        for name, signature in sorted(items, key=lambda item: item[0].lower()):
            anchor = f"{kind}-{name.lower()}"
            rows.append(f'<tr id="{anchor}"><th scope="row"><code>{escape(name)}</code></th>'
                        f'<td><code>{escape(signature)}</code></td></tr>')
            index.append(dict(url=f"scene-signatures.html#{anchor}", title=name, context=context,
                              text=signature))
        return ('<div class="table-wrap"><table class="signature-table"><thead><tr>'
                '<th scope="col">Name</th><th scope="col">Types</th></tr></thead>'
                f'<tbody>{"".join(rows)}</tbody></table></div>')

    catalogs = {
        "{{scene-methods}}": table(((name, f'({", ".join(QUOTED_TYPE.findall(args))}) → {result}')
                                     for name, result, args in methods), "method", "Scene method"),
        "{{scene-properties}}": table(properties, "property", "Scene property"),
        "{{scene-views}}": table(((name, ", ".join(f"{field}: {value_type}"
                                                 for field, value_type in PROPERTY_ENTRY.findall(fields)))
                                  for name, fields in views), "view", "Component view"),
    }
    return catalogs, index


def render_pages(stage, sources):
    template = Template((SITE / "index.html").read_text(encoding="utf-8-sig"))
    operator_guide = (SITE / "articles" / "expressions.html").read_text(encoding="utf-8")
    entries = [page for _, pages in GROUPS for page in pages]
    search_index = []

    def snippet(match):
        code = (sources / match.group(1)).read_text(encoding="utf-8").rstrip()
        return f'<pre data-language="Zenith"><code>{highlight_zenith(code)}</code></pre>'

    headers, header_entries = render_catalog(SDK_SOURCES,
                                             "sdk-source", "sdk-index", "Native SDK headers")
    examples, example_entries = render_catalog(sorted(EXAMPLES.glob("*.zen")),
                                               "source", "examples", "Zenith game examples")
    signatures, signature_entries = render_scene_signatures()
    catalogs = {"{{header-catalog}}": headers, "{{example-catalog}}": examples, **signatures}

    for group, pages in GROUPS:
        for slug, title, summary in pages:
            source = (SITE / "articles" / f"{slug}.html").read_text(encoding="utf-8")
            if slug == "overview":
                source = source.replace("{{operator-guide}}", operator_guide)
            content = SNIPPET.sub(snippet, source)
            headings = list(HEADING.finditer(content))
            outline, inline_outline = render_outline([match.groups() for match in headings])
            position = entries.index((slug, title, summary))
            url = page_url(slug)
            page = template.substitute(
                title=escape(title),
                browser_title=escape(title if slug == "overview" else f"{title} | Zenith Documentation"),
                summary=escape(summary),
                group=escape(group),
                navigation=render_navigation(slug),
                content=replace_catalogs(content, catalogs),
                outline=outline,
                inline_outline=inline_outline,
                pagination=render_pagination(entries[position - 1] if position else None,
                                             entries[position + 1] if position + 1 < len(entries) else None),
            )
            (stage / url).write_text(page, encoding="utf-8")
            search_index.append(dict(url=url, title=title, context=group, text=summary))
            for index, match in enumerate(headings):
                anchor, heading = match.groups()
                end = headings[index + 1].start() if index + 1 < len(headings) else len(content)
                search_index.append(dict(url=f"{url}#{anchor}", title=unescape(heading),
                                         context=title, text=index_text(content[match.end():end])))
            for anchor, signature in SYMBOL.findall(content):
                search_index.append(dict(url=f"{url}#{anchor}", title=unescape(signature.split("(")[0]),
                                         context=title, text=unescape(signature)))
    (stage / "search-index.js").write_text(
        "window.zenithDocsIndex = " + json.dumps(search_index + header_entries + example_entries + signature_entries,
                                               ensure_ascii=True) + ";\n", encoding="utf-8")
    (stage / "expressions.html").write_text("""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Operators and loops | Zenith Documentation</title>
  <link rel="canonical" href="index.html">
  <script>location.replace("index.html" + (location.hash || "#operators"));</script>
</head>
<body>
  <p><a href="index.html#operators">Read Operators and loops on the Zenith homepage</a>.</p>
</body>
</html>
""", encoding="utf-8")


def replace_catalogs(content, catalogs):
    for placeholder, markup in catalogs.items():
        content = content.replace(placeholder, markup)
    return content


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, default=ROOT / ("zenith.exe" if os.name == "nt" else "zenith"))
    compiler = parser.parse_args().compiler.resolve()
    if not compiler.is_file():
        parser.error(f"Compiler not found at {compiler}. Run build.bat or make, or supply --compiler.")

    OUTPUT.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="docs-site-", dir=OUTPUT.parent) as temporary:
        stage = Path(temporary)
        for asset in ("site.js", "style.css"):
            shutil.copy2(SITE / asset, stage / asset)
        shutil.copytree(SITE / "media", stage / "media")
        shutil.copy2(ROOT / "docs" / "ENGINE_GUIDE.md", stage / "engine-guide.md")
        sources = stage / "source"
        sources.mkdir()
        for path in (*sorted(EXAMPLES.glob("*.zen")), EXAMPLES / "lantern" / "render.cpp",
                     *sorted((ROOT / "examples").glob("0*/*.zen"))):
            shutil.copy2(path, sources)
        sdk_source = stage / "sdk-source"
        sdk_source.mkdir()
        for header in SDK_SOURCES:
            shutil.copy2(header, sdk_source)
        render_pages(stage, sources)
        demo = stage / "gameplay-input.html"
        subprocess.run([str(compiler), str(INPUT_EXAMPLE), "-target", "web", "-o", str(demo)],
                       cwd=ROOT, check=True)
        html = demo.read_text(encoding="utf-8")
        html = html.replace("<title>Zenith Web Application</title>", "<title>Zenith Gameplay Input</title>")
        html = html.replace("</head>", """    <style>
        body { background: #000; margin: 0; padding: 0; min-height: 0; }
        #zenith-ui-root { min-height: 0; }
        #zenith-ui-root canvas { max-width: 100%; height: auto; margin: 0 !important; }
    </style>
</head>""", 1)
        demo.write_text(html, encoding="utf-8")
        shutil.copytree(stage, OUTPUT, dirs_exist_ok=True)
    print(f"Documentation site: {OUTPUT / 'index.html'}")


if __name__ == "__main__":
    main()
