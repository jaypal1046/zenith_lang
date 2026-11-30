# Web

Run `web\build.bat` on Windows or `sh web/build.sh` on macOS or Linux to build into `build/web`.
You can also run `zenith build -d web --output-dir build/web` from the project root.

| File | Customize |
| --- | --- |
| `head.html` | Add script tags, stylesheets, and page metadata to the generated HTML. |
| `public/assets/icon.svg` | Browser tab and web app icon. |
| `public/manifest.webmanifest` | Display name, launch URL, and icons. |
| `public/integrations.js` | Browser SDK initialization and event handlers. |

Serve the output directory with a static HTTP server or upload it to a static host. It contains
`index.html`, shared game `assets/`, and the contents of `web/public/` under `platform/`.
Use URLs relative to the generated page in `head.html`, for example
`<script src="./platform/vendor.js"></script>` for `web/public/vendor.js`.

In Zenith, use `import std.platform;` and call `emitPlatformEvent("level_completed", "1");`.
Listen for `zenith:platform` in `integrations.js` to read `event.detail.name` and
`event.detail.payload`. The runtime sends `app:startup` before the entry point runs.
For an SDK such as CleverTap Web, load the vendor's browser SDK from `head.html` or
`integrations.js`, then forward selected game events from the handler.
