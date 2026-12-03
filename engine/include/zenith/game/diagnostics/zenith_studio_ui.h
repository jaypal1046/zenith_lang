#ifndef ZENITH_STUDIO_UI_H
#define ZENITH_STUDIO_UI_H

#include "../zenith_window.h"
#include "../assets/zenith_texture.h"
#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <map>
#include <string>
#include <vector>

namespace zenith {

struct StudioUiElement {
    std::string id;
    std::string kind = "panel";
    std::string name;
    std::string parentId;
    std::string anchor = "top_left";
    std::string layout = "free";
    float padding = 16.0f;
    float spacing = 10.0f;
    float x = 0.0f;
    float y = 0.0f;
    float width = 160.0f;
    float height = 44.0f;
    std::string text;
    std::string color = "#2E221A";
    std::string borderColor = "#C89B54";
    std::string imagePath;
    std::string onClick;
    bool visible = true;
};

class StudioUiOverlay {
public:
    static constexpr float DesignWidth = 1280.0f;
    static constexpr float DesignHeight = 720.0f;
    using CallbackFn = void(*)();

    static std::map<std::string, CallbackFn>& globalCallbacks() {
        static std::map<std::string, CallbackFn> reg;
        return reg;
    }

    static void registerGlobalCallback(const std::string& name, CallbackFn fn) {
        if (!name.empty() && fn) globalCallbacks()[name] = fn;
    }

    std::vector<StudioUiElement> elements;

    bool loadFromFile(const std::filesystem::path& path) {
        std::ifstream file(path);
        if (!file) return false;
        std::string firstLine;
        if (!std::getline(file, firstLine)) return false;
        while (!firstLine.empty() && (firstLine.back() == '\r' || firstLine.back() == '\n')) firstLine.pop_back();
        if (firstLine != "// ZENITH_UI_CANVAS_V1") return false;

        std::vector<StudioUiElement> parsed;
        StudioUiElement cur;
        bool inBlock = false;
        auto trim = [](std::string s) {
            size_t a = s.find_first_not_of(" \t\r\n");
            if (a == std::string::npos) return std::string{};
            size_t b = s.find_last_not_of(" \t\r\n");
            return s.substr(a, b - a + 1);
        };
        auto unquote = [](const std::string& s, std::string& out) -> bool {
            if (s.size() < 2 || s.front() != '"' || s.back() != '"') return false;
            out.clear();
            for (size_t i = 1; i + 1 < s.size(); ++i) {
                if (s[i] == '\\' && i + 2 < s.size()) {
                    ++i;
                    out.push_back(s[i]);
                } else {
                    out.push_back(s[i]);
                }
            }
            return true;
        };

        std::string raw;
        while (std::getline(file, raw)) {
            std::string t = trim(raw);
            if (t.empty() || t.rfind("//", 0) == 0) continue;
            if (!inBlock) {
                if (t.rfind("Void ", 0) == 0 && t.back() == '{') {
                    cur = StudioUiElement{};
                    inBlock = true;
                }
                continue;
            }
            if (t == "}") {
                parsed.push_back(std::move(cur));
                inBlock = false;
                continue;
            }
            if (t.back() != ';') continue;
            t.pop_back();
            size_t eq = t.find('=');
            if (eq == std::string::npos) continue;
            std::string lhs = trim(t.substr(0, eq));
            std::string rhs = trim(t.substr(eq + 1));
            size_t sp = lhs.find(' ');
            if (sp == std::string::npos) continue;
            std::string field = trim(lhs.substr(sp + 1));
            std::string v;
            if (field == "id" && unquote(rhs, v)) cur.id = v;
            else if (field == "kind" && unquote(rhs, v)) cur.kind = v;
            else if (field == "name" && unquote(rhs, v)) cur.name = v;
            else if (field == "parentId" && unquote(rhs, v)) cur.parentId = v;
            else if (field == "anchor" && unquote(rhs, v)) cur.anchor = v;
            else if (field == "layout" && unquote(rhs, v)) cur.layout = v;
            else if (field == "padding") try { cur.padding = std::stof(rhs); } catch (...) {}
            else if (field == "spacing") try { cur.spacing = std::stof(rhs); } catch (...) {}
            else if (field == "x") try { cur.x = std::stof(rhs); } catch (...) {}
            else if (field == "y") try { cur.y = std::stof(rhs); } catch (...) {}
            else if (field == "width") try { cur.width = std::stof(rhs); } catch (...) {}
            else if (field == "height") try { cur.height = std::stof(rhs); } catch (...) {}
            else if (field == "text" && unquote(rhs, v)) cur.text = v;
            else if (field == "color" && unquote(rhs, v)) cur.color = v;
            else if (field == "borderColor" && unquote(rhs, v)) cur.borderColor = v;
            else if (field == "imagePath" && unquote(rhs, v)) cur.imagePath = v;
            else if (field == "onClick" && unquote(rhs, v)) cur.onClick = v;
            else if (field == "visible") cur.visible = (rhs == "true");
        }
        elements = std::move(parsed);
        return true;
    }

    std::vector<std::array<float, 4>> resolveLayout(float screenW, float screenH) const {
        std::vector<std::array<float, 4>> designRects(elements.size());
        std::vector<std::array<float, 4>> resolved(elements.size());
        std::map<std::string, size_t> idIndex;
        for (size_t i = 0; i < elements.size(); ++i) {
            designRects[i] = {elements[i].x, elements[i].y, elements[i].width, elements[i].height};
            resolved[i] = designRects[i];
            idIndex[elements[i].id] = i;
        }
        auto resolveAnchored = [](const StudioUiElement& el, float pw, float ph, float dpw, float dph) -> std::array<float, 4> {
            float left = el.x;
            float top = el.y;
            float rightMargin = dpw - (el.x + el.width);
            float bottomMargin = dph - (el.y + el.height);
            float centerDx = (el.x + el.width * 0.5f) - dpw * 0.5f;
            float centerDy = (el.y + el.height * 0.5f) - dph * 0.5f;
            if (el.anchor == "top_right") return {pw - rightMargin - el.width, top, el.width, el.height};
            if (el.anchor == "bottom_left") return {left, ph - bottomMargin - el.height, el.width, el.height};
            if (el.anchor == "bottom_right") return {pw - rightMargin - el.width, ph - bottomMargin - el.height, el.width, el.height};
            if (el.anchor == "center") return {pw * 0.5f + centerDx - el.width * 0.5f, ph * 0.5f + centerDy - el.height * 0.5f, el.width, el.height};
            if (el.anchor == "stretch") return {left, top, std::max(16.0f, pw - left - rightMargin), std::max(16.0f, ph - top - bottomMargin)};
            if (el.anchor == "top_stretch") return {left, top, std::max(16.0f, pw - left - rightMargin), el.height};
            if (el.anchor == "bottom_stretch") return {left, ph - bottomMargin - el.height, std::max(16.0f, pw - left - rightMargin), el.height};
            return {left, top, el.width, el.height};
        };

        for (int pass = 0; pass < 8; ++pass) {
            for (size_t i = 0; i < elements.size(); ++i) {
                const auto& el = elements[i];
                if (el.parentId.empty()) {
                    designRects[i] = {el.x, el.y, el.width, el.height};
                    resolved[i] = resolveAnchored(el, screenW, screenH, DesignWidth, DesignHeight);
                } else if (auto it = idIndex.find(el.parentId); it != idIndex.end()) {
                    size_t pi = it->second;
                    const auto& pr = resolved[pi];
                    const auto& dpr = designRects[pi];
                    designRects[i] = {dpr[0] + el.x, dpr[1] + el.y, el.width, el.height};
                    const auto& parent = elements[pi];
                    if (parent.layout == "free") {
                        auto loc = resolveAnchored(el, pr[2], pr[3], dpr[2], dpr[3]);
                        resolved[i] = {pr[0] + loc[0], pr[1] + loc[1], loc[2], loc[3]};
                    } else if (parent.layout == "stack") {
                        float pad = std::max(0.0f, parent.padding);
                        float iw = std::max(16.0f, pr[2] - pad * 2.0f);
                        float ih = std::max(16.0f, pr[3] - pad * 2.0f);
                        float diw = std::max(16.0f, dpr[2] - pad * 2.0f);
                        float dih = std::max(16.0f, dpr[3] - pad * 2.0f);
                        auto loc = resolveAnchored(el, iw, ih, diw, dih);
                        resolved[i] = {pr[0] + pad + loc[0], pr[1] + pad + loc[1], loc[2], loc[3]};
                    }
                }
            }
            for (size_t pi = 0; pi < elements.size(); ++pi) {
                const auto& parent = elements[pi];
                if (parent.layout != "column" && parent.layout != "row") continue;
                const auto& pr = resolved[pi];
                float pad = std::max(0.0f, parent.padding);
                float sp = std::max(0.0f, parent.spacing);
                float innerW = std::max(16.0f, pr[2] - pad * 2.0f);
                float innerH = std::max(16.0f, pr[3] - pad * 2.0f);
                float cursor = 0.0f;
                for (size_t ci = 0; ci < elements.size(); ++ci) {
                    const auto& child = elements[ci];
                    if (child.parentId != parent.id || !child.visible) continue;
                    if (parent.layout == "column") {
                        float w = (child.anchor == "stretch" || child.anchor == "top_stretch" || child.anchor == "bottom_stretch")
                            ? innerW : std::min(child.width, innerW);
                        float x = pr[0] + pad;
                        if (child.anchor == "center") x = pr[0] + pad + (innerW - w) * 0.5f;
                        else if (child.anchor == "top_right" || child.anchor == "bottom_right") x = pr[0] + pad + innerW - w;
                        resolved[ci] = {x, pr[1] + pad + cursor, w, child.height};
                        cursor += child.height + sp;
                    } else {
                        float h = (child.anchor == "stretch") ? innerH : std::min(child.height, innerH);
                        float y = pr[1] + pad;
                        if (child.anchor == "center") y = pr[1] + pad + (innerH - h) * 0.5f;
                        else if (child.anchor == "bottom_left" || child.anchor == "bottom_right" || child.anchor == "bottom_stretch") y = pr[1] + pad + innerH - h;
                        resolved[ci] = {pr[0] + pad + cursor, y, child.width, h};
                        cursor += child.width + sp;
                    }
                }
            }
        }
        return resolved;
    }

    bool handleClick(float mouseX, float mouseY, int screenWidth, int screenHeight) {
        refreshFromDisk();
        if (elements.empty()) return false;
        const auto rects = resolveLayout(static_cast<float>(screenWidth), static_cast<float>(screenHeight));
        for (size_t i = elements.size(); i-- > 0;) {
            const auto& el = elements[i];
            if (!el.visible || el.onClick.empty()) continue;
            const auto& rc = rects[i];
            if (mouseX >= rc[0] && mouseX <= rc[0] + rc[2] && mouseY >= rc[1] && mouseY <= rc[1] + rc[3]) {
                auto it = globalCallbacks().find(el.onClick);
                if (it != globalCallbacks().end() && it->second) {
                    it->second();
                    return true;
                }
            }
        }
        return false;
    }

    void pollClick(int screenWidth, int screenHeight) {
#ifdef _WIN32
        const bool down = (GetAsyncKeyState(VK_LBUTTON) & 0x8000) != 0;
        const bool clicked = down && !prevMouseDown_;
        prevMouseDown_ = down;
        if (!clicked) return;
        HDC dc = wglGetCurrentDC();
        HWND hwnd = dc ? WindowFromDC(dc) : nullptr;
        if (!hwnd || GetForegroundWindow() != hwnd) return;
        POINT pt{};
        if (!GetCursorPos(&pt) || !ScreenToClient(hwnd, &pt)) return;
        handleClick(static_cast<float>(pt.x), static_cast<float>(pt.y), screenWidth, screenHeight);
#else
        (void)screenWidth; (void)screenHeight;
#endif
    }

    void draw(int screenWidth, int screenHeight) {
        refreshFromDisk();
        if (elements.empty()) return;
#ifdef _WIN32
        const auto rects = resolveLayout(static_cast<float>(screenWidth), static_cast<float>(screenHeight));
        glPushAttrib(GL_ALL_ATTRIB_BITS);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_LIGHTING);
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);

        auto parseHex = [](const std::string& hex, float& r, float& g, float& b) {
            r = 0.18f; g = 0.13f; b = 0.10f;
            if (hex.size() == 7 && hex[0] == '#') {
                auto hexByte = [&](int off) {
                    return static_cast<float>(std::strtoul(hex.substr(off, 2).c_str(), nullptr, 16)) / 255.0f;
                };
                r = hexByte(1); g = hexByte(3); b = hexByte(5);
            }
        };

        for (size_t i = 0; i < elements.size(); ++i) {
            const auto& el = elements[i];
            if (!el.visible) continue;
            const auto& rc = rects[i];
            float r = 1, g = 1, b = 1;
            parseHex(el.color, r, g, b);
            if (el.kind == "image" && !el.imagePath.empty()) {
                GLuint tid = textureFor(el.imagePath);
                if (tid != 0) {
                    glEnable(GL_TEXTURE_2D);
                    glBindTexture(GL_TEXTURE_2D, tid);
                    glColor4f(1.0f, 1.0f, 1.0f, 1.0f);
                    glBegin(GL_QUADS);
                    glTexCoord2f(0.0f, 1.0f); glVertex2f(rc[0], rc[1]);
                    glTexCoord2f(1.0f, 1.0f); glVertex2f(rc[0] + rc[2], rc[1]);
                    glTexCoord2f(1.0f, 0.0f); glVertex2f(rc[0] + rc[2], rc[1] + rc[3]);
                    glTexCoord2f(0.0f, 0.0f); glVertex2f(rc[0], rc[1] + rc[3]);
                    glEnd();
                    glDisable(GL_TEXTURE_2D);
                    continue;
                }
            }
            if (el.kind != "label") {
                glColor4f(r, g, b, 0.92f);
                glBegin(GL_QUADS);
                glVertex2f(rc[0], rc[1]);
                glVertex2f(rc[0] + rc[2], rc[1]);
                glVertex2f(rc[0] + rc[2], rc[1] + rc[3]);
                glVertex2f(rc[0], rc[1] + rc[3]);
                glEnd();
                float br = 0.78f, bg = 0.60f, bb = 0.33f;
                parseHex(el.borderColor, br, bg, bb);
                glColor4f(br, bg, bb, 1.0f);
                glBegin(GL_LINE_LOOP);
                glVertex2f(rc[0], rc[1]);
                glVertex2f(rc[0] + rc[2], rc[1]);
                glVertex2f(rc[0] + rc[2], rc[1] + rc[3]);
                glVertex2f(rc[0], rc[1] + rc[3]);
                glEnd();
            }
            if (!el.text.empty()) {
                if (el.kind == "label") glColor4f(r, g, b, 1.0f);
                else glColor4f(0.96f, 0.93f, 0.89f, 1.0f);
                drawBitmapText(rc[0] + 10.0f, rc[1] + rc[3] * 0.5f + 5.0f, el.text);
            }
        }
        glPopAttrib();
#endif
    }

private:
    std::filesystem::path uiPath_;
    std::filesystem::file_time_type lastWrite_{};
    bool checked_ = false;
    std::map<std::string, unsigned int> textures_;
    unsigned int fontBase_ = 0;
    bool prevMouseDown_ = false;

    void drawBitmapText(float x, float y, const std::string& text) {
#ifdef _WIN32
        if (text.empty()) return;
        HDC hdc = wglGetCurrentDC();
        if (!hdc) return;
        if (fontBase_ == 0) {
            fontBase_ = glGenLists(96);
            if (fontBase_ != 0) wglUseFontBitmapsA(hdc, 32, 96, fontBase_);
        }
        if (fontBase_ == 0) return;
        glRasterPos2f(x, y);
        glListBase(fontBase_ - 32);
        glCallLists(static_cast<GLsizei>(text.size()), GL_UNSIGNED_BYTE, text.data());
#else
        (void)x; (void)y; (void)text;
#endif
    }

    void refreshFromDisk() {
        std::error_code ec;
        if (!checked_) {
            checked_ = true;
            if (const auto* env = _wgetenv(L"ZENITH_STUDIO_UI"); env && *env) {
                uiPath_ = env;
            } else if (const auto* edits = _wgetenv(L"ZENITH_SCENE_EDITS"); edits && *edits) {
                auto candidate = std::filesystem::path(edits).parent_path() / "zenith.ui.zen";
                if (std::filesystem::exists(candidate, ec)) uiPath_ = candidate;
            }
            if (uiPath_.empty() && std::filesystem::exists("zenith.ui.zen", ec)) {
                uiPath_ = "zenith.ui.zen";
            }
        }
        if (uiPath_.empty() || !std::filesystem::exists(uiPath_, ec)) return;
        auto mtime = std::filesystem::last_write_time(uiPath_, ec);
        if (!ec && mtime != lastWrite_) {
            if (loadFromFile(uiPath_)) lastWrite_ = mtime;
        }
    }

    unsigned int textureFor(const std::string& rel) {
        if (auto it = textures_.find(rel); it != textures_.end()) return it->second;
        std::filesystem::path p = std::filesystem::u8path(rel);
        if (p.is_relative() && !uiPath_.empty()) {
            auto cand = uiPath_.parent_path() / p;
            std::error_code ec;
            if (std::filesystem::exists(cand, ec)) p = cand;
        }
        std::string err;
        auto img = TextureManager::decodeBMPFile(p.u8string(), err);
        unsigned int id = 0;
        if (img.width) {
            auto tex = TextureManager::uploadBMP(img, p.u8string(), err);
            id = tex.id;
        }
        textures_[rel] = id;
        return id;
    }
};

} // namespace zenith

#endif
