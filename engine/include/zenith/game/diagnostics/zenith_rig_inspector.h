#ifndef ZENITH_RIG_INSPECTOR_H
#define ZENITH_RIG_INSPECTOR_H

#include "zenith_character_preview3d.h"
#include "../zenith_animation3d.h"
#include "../zenith_camera3d.h"
#include <iomanip>
#include <limits>
#include <optional>

namespace zenith {

#ifdef _WIN32
class RigInspector3D {
    using Animator = animation3d::Animator;
    using Vec3 = physics::Vec3;

    struct Rect {
        float x, y, w, h;
        bool contains(float px, float py) const {
            return px >= x && px < x + w && py >= y && py < y + h;
        }
    };
    struct Marker { float x = 0, y = 0, depth = 0; bool visible = false; };

    std::optional<Animator> preview_;
    std::unique_ptr<CharacterPreview3D> movement_;
    std::vector<size_t> hierarchy_;
    std::vector<int> depth_;
    size_t joint_ = 0, rowOffset_ = 0, clipIndex_ = 0;
    float yaw_ = 0.28f, pitch_ = 0.14f, zoom_ = 1.0f;
    float mouseX_ = 0, mouseY_ = 0, lastX_ = 0, lastY_ = 0;
    double time_ = 0;
    int slider_ = -1;
    Vec3 degrees_;
    Vec3 center_;
    float radius_ = 1, ground_ = 0, modelHeight_ = 1;
    bool click_ = false, down_ = false, orbiting_ = false;
    bool playing_ = false, live_ = true, weights_ = false, dirty_ = true;
    bool showMovement_ = false;
    std::string copyStatus_;

    void bind(const Animator& animator, bool live) {
        preview_.emplace(animator.rig());
        movement_.reset();
        showMovement_ = false;
        live_ = live;
        playing_ = weights_ = false;
        joint_ = rowOffset_ = clipIndex_ = 0;
        time_ = 0;
        degrees_ = {};
        dirty_ = true;
        copyStatus_.clear();
        const auto& bones = animator.rig()->bones;
        std::vector<std::vector<size_t>> children(bones.size());
        for (size_t i = 1; i < bones.size(); ++i) children[bones[i].parent].push_back(i);
        hierarchy_.clear();
        hierarchy_.reserve(bones.size());
        depth_.resize(bones.size());
        auto append = [&](auto&& recurse, size_t index, int level) -> void {
            depth_[index] = level;
            hierarchy_.push_back(index);
            for (size_t child : children[index]) recurse(recurse, child, level + 1);
        };
        append(append, 0, 0);

        const auto& vertices = animator.rig()->bindMesh.vertices;
        Vec3 low{vertices.front().x, vertices.front().y, vertices.front().z};
        Vec3 high = low;
        for (const auto& vertex : vertices) {
            low = {std::min(low.x, vertex.x), std::min(low.y, vertex.y), std::min(low.z, vertex.z)};
            high = {std::max(high.x, vertex.x), std::max(high.y, vertex.y), std::max(high.z, vertex.z)};
        }
        center_ = (low + high) * 0.5f;
        radius_ = std::max(0.001f, (high - low).length() * 0.5f);
        ground_ = low.y;
        modelHeight_ = std::max(0.001f, high.y - low.y);
    }

    const animation3d::Clip* clip() const {
        return clipIndex_ ? &preview_->rig()->clips[clipIndex_ - 1] : nullptr;
    }

    void select(size_t index) {
        if (joint_ == index) return;
        joint_ = index;
        degrees_ = {};
        copyStatus_.clear();
        dirty_ = true;
    }

    static bool copyText(const std::string& value) {
        if (!OpenClipboard(WindowFromDC(wglGetCurrentDC()))) return false;
        bool copied = false;
        if (HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, value.size() + 1)) {
            if (auto* buffer = static_cast<char*>(GlobalLock(data))) {
                std::copy_n(value.c_str(), value.size() + 1, buffer);
                GlobalUnlock(data);
                if (EmptyClipboard() && SetClipboardData(CF_TEXT, data)) {
                    data = nullptr;
                    copied = true;
                }
            }
            if (data) GlobalFree(data);
        }
        CloseClipboard();
        return copied;
    }

    void copyJoint() {
        const auto& bone = preview_->rig()->bones[joint_];
        const auto identifier = bone.name.empty() ? std::to_string(joint_) : bone.name;
        copyStatus_ = copyText(identifier) ? "Copied " + identifier : "Clipboard unavailable";
    }

    void copyMovementSetup() {
        const auto& movement = *movement_;
        std::ostringstream source;
        source << std::fixed << std::setprecision(2)
               << "Float walkSpeed = " << movement.walkSpeed << ";\r\n"
               << "Float runSpeed = " << movement.runSpeed << ";\r\n"
               << "Float jumpSpeed = " << movement.jumpSpeed << ";\r\n"
               << "Float turnResponse = " << movement.turnResponse << ";\r\n";
        constexpr const char* variables[] = {"idleClip", "walkClip", "runClip", "airborneClip"};
        for (size_t index = 0; index < CharacterPreview3D::StateCount; ++index) {
            const auto* clip = movement.clip(static_cast<CharacterPreview3D::State>(index));
            source << "String " << variables[index] << " = " << std::quoted(clip ? clip->name : "") << ";\r\n";
        }
        copyStatus_ = copyText(source.str()) ? "Setup copied" : "Clipboard unavailable";
    }

    void useCamera(Rect area) {
        const bool orbitButton = Input::isMouseButtonDown(MouseButton::Right);
        if (orbitButton && orbiting_) {
            yaw_ = std::remainder(yaw_ - (mouseX_ - lastX_) * 0.012f, 6.2831853f);
            pitch_ = std::clamp(pitch_ + (mouseY_ - lastY_) * 0.012f, -1.45f, 1.45f);
        }
        orbiting_ = orbitButton && (orbiting_ || area.contains(mouseX_, mouseY_));
        lastX_ = mouseX_; lastY_ = mouseY_;
        if (area.contains(mouseX_, mouseY_)) {
            zoom_ = std::clamp(zoom_ * std::pow(0.86f, Input::getMouseWheel()), 0.42f, 4.0f);
        }
    }

    static Marker project(Vec3 point, const Rect& area, const GLfloat* modelView, const GLfloat* projection) {
        const float x = modelView[0] * point.x + modelView[4] * point.y + modelView[8] * point.z + modelView[12];
        const float y = modelView[1] * point.x + modelView[5] * point.y + modelView[9] * point.z + modelView[13];
        const float z = modelView[2] * point.x + modelView[6] * point.y + modelView[10] * point.z + modelView[14];
        if (z >= 0) return {};
        const float px = area.x + area.w * (1 - projection[0] * x / z) * 0.5f;
        const float py = area.y + area.h * (1 + projection[5] * y / z) * 0.5f;
        return {px, py, -z, area.contains(px, py)};
    }

    void drawModel(const Animator& animator, Rect area, int windowHeight, size_t rows,
                   const std::unordered_map<std::string, unsigned int>* textures) {
        glPushAttrib(GL_ALL_ATTRIB_BITS);
        glViewport(area.x, windowHeight - area.y - area.h, area.w, area.h);
        glEnable(GL_SCISSOR_TEST);
        glScissor(area.x, windowHeight - area.y - area.h, area.w, area.h);
        glClearColor(0.075f, 0.11f, 0.16f, 1);
        glDepthMask(GL_TRUE);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glDisable(GL_LIGHTING);
        glDisable(GL_TEXTURE_2D);
        glDisable(GL_CULL_FACE);
        const float scale = showMovement_ ? (2 * CharacterPreview3D::capsuleHalfHeight / modelHeight_) : 1.0f;
        const Vec3 position = showMovement_ ? movement_->position() : Vec3{};
        const Vec3 target = showMovement_ ?
            Vec3{position.x, (center_.y - ground_) * scale +
                (position.y - CharacterPreview3D::capsuleHalfHeight) * 0.65f, position.z} : center_;
        const float radius = radius_ * scale;
        const float distance = radius * 3.5f * zoom_ * std::max(1.0f, area.h / area.w);
        const Vec3 orbit{std::sin(yaw_) * std::cos(pitch_), std::sin(pitch_), std::cos(yaw_) * std::cos(pitch_)};
        const Vec3 eye = target + orbit * distance;
        Camera3D camera;
        camera.position = {eye.x, eye.y, eye.z};
        camera.target = {target.x, target.y, target.z};
        camera.aspectRatio = area.w / area.h;
        camera.nearClip = radius * 0.02f;
        camera.farClip = distance + std::max(32.0f, radius * 20.0f);
        Camera3D::beginCamera3D(camera);
        glPushMatrix();
        if (showMovement_) {
            Renderer3D::drawGrid3D(20, 1, {0.20f, 0.26f, 0.34f, 1});
        } else {
            glTranslatef(center_.x, ground_, center_.z);
            Renderer3D::drawGrid3D(16, radius_ * 0.25f, {0.20f, 0.26f, 0.34f, 1});
        }
        glPopMatrix();
        if (showMovement_) {
            glTranslatef(position.x, position.y - CharacterPreview3D::capsuleHalfHeight, position.z);
            glRotatef(movement_->yaw() * 57.2957795f, 0, 1, 0);
            glScalef(scale, scale, scale);
            glTranslatef(-center_.x, -ground_, -center_.z);
        }

        const auto& pose = animator.modelPose();
        const auto& rig = *animator.rig();
        GLfloat modelView[16], projection[16];
        glGetFloatv(GL_MODELVIEW_MATRIX, modelView);
        glGetFloatv(GL_PROJECTION_MATRIX, projection);
        size_t picked = pose.size();
        if (!showMovement_ && click_ && area.contains(mouseX_, mouseY_)) {
            float nearest = 11 * 11, depth = std::numeric_limits<float>::infinity();
            for (size_t i = 0; i < pose.size(); ++i) {
                const auto marker = project(pose[i].translation, area, modelView, projection);
                if (!marker.visible) continue;
                const float dx = marker.x - mouseX_, dy = marker.y - mouseY_, squared = dx * dx + dy * dy;
                if (squared < nearest || (squared == nearest && marker.depth < depth)) {
                    nearest = squared;
                    depth = marker.depth;
                    picked = i;
                }
            }
        }
        if (picked < pose.size()) {
            select(picked);
            const auto row = static_cast<size_t>(std::find(hierarchy_.begin(), hierarchy_.end(), picked) - hierarchy_.begin());
            if (row < rowOffset_) rowOffset_ = row;
            if (row >= rowOffset_ + rows) rowOffset_ = row - rows + 1;
        }

        const auto& geometry = animator.geometry();
        if (textures && (showMovement_ || !weights_) &&
            !geometry.parts.empty() && !geometry.parts.front().materialName.empty()) {
            for (const auto& part : geometry.parts) {
                const auto texture = textures->find(part.texturePath);
                Renderer3D::drawMesh(geometry, texture == textures->end() ? 0 : texture->second,
                    part.first, part.count, {part.color[0], part.color[1], part.color[2], 1});
            }
        } else {
            const auto& vertices = geometry.vertices;
            glBegin(GL_TRIANGLES);
            for (size_t i = 0; i < vertices.size(); ++i) {
                const auto& v = vertices[i];
                const float shade = 0.55f + 0.45f * std::fabs(v.nx * 0.39f + v.ny * 0.50f + v.nz * 0.77f);
                float influence = 0;
                if (!showMovement_ && weights_) {
                    for (const auto& weight : rig.weights[i])
                        if (weight.bone == joint_) influence += weight.weight;
                }
                glColor3f(shade * (0.48f + 0.52f * influence), shade * (0.59f + 0.15f * influence), shade * (0.72f - 0.49f * influence));
                glVertex3f(v.x, v.y, v.z);
            }
            glEnd();
        }
        if (showMovement_) {
            Camera3D::endCamera3D();
            glPopAttrib();
            return;
        }
        glDisable(GL_DEPTH_TEST);
        auto vertex = [](Vec3 v) { glVertex3f(v.x, v.y, v.z); };
        glLineWidth(2);
        glBegin(GL_LINES);
        for (size_t i = 0; i < pose.size(); ++i) {
            const int parent = rig.bones[i].parent;
            if (parent < 0) continue;
            glColor3f(0.28f, 0.90f, 0.98f);
            if (i == joint_ || static_cast<size_t>(parent) == joint_) glColor3f(1, 0.72f, 0.26f);
            vertex(pose[parent].translation);
            vertex(pose[i].translation);
        }
        const auto& selected = pose[joint_];
        const float length = radius_ * 0.26f;
        glColor3f(1, 0.34f, 0.36f); vertex(selected.translation); vertex(selected.translation + selected.rotation.rotate({length, 0, 0}));
        glColor3f(0.39f, 1, 0.56f); vertex(selected.translation); vertex(selected.translation + selected.rotation.rotate({0, length, 0}));
        glColor3f(0.37f, 0.65f, 1); vertex(selected.translation); vertex(selected.translation + selected.rotation.rotate({0, 0, length}));
        glEnd();
        glPointSize(8);
        glColor3f(0.53f, 0.93f, 1);
        glBegin(GL_POINTS);
        for (const auto& joint : pose) vertex(joint.translation);
        glEnd();
        glPointSize(13);
        glColor3f(1, 0.72f, 0.26f);
        glBegin(GL_POINTS);
        vertex(selected.translation);
        glEnd();
        Camera3D::endCamera3D();
        glPopAttrib();
    }

public:
    void reset() { *this = RigInspector3D{}; }

    void update(float dt) {
        if (showMovement_) {
            const auto key = [](KeyCode code) { return static_cast<float>(Input::isKeyDown(code)); };
            movement_->update(dt, key(KeyCode::D) - key(KeyCode::A), key(KeyCode::W) - key(KeyCode::S),
                              yaw_, Input::isKeyDown(static_cast<KeyCode>(VK_SHIFT)),
                              Input::isKeyPressed(KeyCode::Space));
        } else if (!live_ && playing_ && clip()) {
            time_ = std::fmod(time_ + dt, clip()->duration);
            dirty_ = true;
        }
    }

    template <typename Canvas>
    int draw(Canvas& canvas, const Animator& liveAnimator, const std::string& modelName,
             int width, int height, bool inGame, size_t entityCount = 1,
             const std::unordered_map<std::string, unsigned int>* textures = nullptr) {
        glPushAttrib(GL_ALL_ATTRIB_BITS);
        glDisable(GL_TEXTURE_2D);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_LIGHTING);
        glDisable(GL_SCISSOR_TEST);
        const int step = drawPanel(canvas, liveAnimator, modelName, width, height, inGame, entityCount, textures);
        glPopAttrib();
        return step;
    }

private:
    template <typename Canvas>
    int drawPanel(Canvas& canvas, const Animator& liveAnimator, const std::string& modelName,
                  int width, int height, bool inGame, size_t entityCount,
                  const std::unordered_map<std::string, unsigned int>* textures) {
        if (!preview_ || preview_->rig() != liveAnimator.rig()) bind(liveAnimator, inGame);
        canvas.clear("#111925");
        auto text = [&](const std::string& value, float x, float y, const char* color = "white") {
            canvas.drawText(value, x / 8, y / 20, color);
        };
        auto fill = [&](Rect rect, const char* color) {
            canvas.drawRect(rect.x / 8, rect.y / 20, rect.w / 8, rect.h / 20, color);
        };
        if (width < 520 || height < 320) {
            text("Choose the Rig view or enlarge this panel.", 16, 20);
            return 0;
        }
        mouseX_ = Input::getMouseX();
        mouseY_ = Input::getMouseY();
        click_ = Input::isKeyPressed(static_cast<KeyCode>(1));
        down_ = Input::isMouseButtonDown(MouseButton::Left);
        auto button = [&](Rect rect, const std::string& label, bool active = false) {
            const bool hover = rect.contains(mouseX_, mouseY_);
            fill(rect, active ? "#255269" : hover ? "#30445a" : "#202d40");
            text(label, rect.x + 8, rect.y + 4);
            return hover && click_;
        };
        const float side = std::clamp(width * 0.29f, 205.0f, 290.0f);
        const float viewerWidth = width - side - 28;
        const Rect area{12, 55, viewerWidth, static_cast<float>(height - 169)};
        const float panel = area.x + area.w + 10;
        const float footer = height - 104.0f;
        text(showMovement_ ? "MOVEMENT" : "RIG INSPECTOR", 16, 17, "cyan");
        text(modelName.substr(0, static_cast<size_t>((width - 420) / 10)), 168, 17);
        if (!inGame && button({width - 130.0f, 13, 116, 26}, showMovement_ ? "Rig tools" : "Movement", showMovement_)) {
            if (!movement_) movement_ = std::make_unique<CharacterPreview3D>(preview_->rig());
            showMovement_ = !showMovement_;
            slider_ = -1;
            copyStatus_.clear();
        }
        if (showMovement_) {
            auto& movement = *movement_;
            const Rect viewport{area.x, area.y, area.w, static_cast<float>(height - 112)};
            useCamera(viewport);
            drawModel(movement.animator(), viewport, height, 0, textures);
            text("WASD move | Shift run", 18, height - 48.0f);
            text("Space jump | Right-drag orbit", 18, height - 28.0f);
            constexpr const char* names[] = {"Idle", "Walk", "Run", "Airborne"};
            for (size_t i = 0; i < CharacterPreview3D::StateCount; ++i) {
                const auto state = static_cast<CharacterPreview3D::State>(i);
                const auto* clip = movement.clip(state);
                const auto label = std::string(names[i]) + ": " + (clip ? clip->name : "Bind pose");
                if (button({panel, 55 + i * 25.0f, side, 23},
                           label.substr(0, static_cast<size_t>((side - 16) / 8)), state == movement.state())) {
                    movement.cycleClip(state);
                }
            }
            auto adjust = [&](float y, const char* label, float& value, float increment, float low, float high) {
                std::ostringstream display;
                display << label << ' ' << std::fixed << std::setprecision(1) << value;
                text(display.str(), panel + 4, y + 3);
                if (button({panel + side - 56, y, 26, 23}, "-")) value = std::max(low, value - increment);
                if (button({panel + side - 26, y, 26, 23}, "+")) value = std::min(high, value + increment);
            };
            adjust(160, "Walk m/s", movement.walkSpeed, 0.2f, 0.2f, movement.runSpeed - 0.2f);
            adjust(184, "Run m/s", movement.runSpeed, 0.2f, movement.walkSpeed + 0.2f, 12);
            adjust(208, "Jump m/s", movement.jumpSpeed, 0.2f, 0.2f, 9);
            adjust(232, "Turn", movement.turnResponse, 1, 1, 30);
            if (button({panel, 260, 85, 24}, "Reset")) movement.reset();
            if (button({panel + 90, 260, side - 90, 24}, "Copy setup")) copyMovementSetup();
            if (!copyStatus_.empty()) text(copyStatus_, panel + 4, 290);
            std::ostringstream status;
            status << names[movement.state()] << "  " << std::fixed << std::setprecision(1) << movement.speed() << " m/s";
            text(status.str(), 22, viewport.y + 8, "cyan");
            return 0;
        }
        int nextEntity = 0;
        if (inGame) {
            if (entityCount > 1 && button({width - 245.0f, 13, 28, 26}, "<")) nextEntity = -1;
            if (entityCount > 1 && button({width - 211.0f, 13, 28, 26}, ">")) nextEntity = 1;
            if (button({width - 177.0f, 13, 163, 26}, live_ ? "Live | Preview" : "Preview | Live", live_)) {
                live_ = !live_;
                playing_ = false;
                slider_ = -1;
                if (!live_) {
                    const auto& clips = preview_->rig()->clips;
                    clipIndex_ = liveAnimator.currentClip() ? static_cast<size_t>(liveAnimator.currentClip() - clips.data()) + 1 : 0;
                    time_ = liveAnimator.clipTime();
                    dirty_ = true;
                }
            }
        }

        const auto& bones = preview_->rig()->bones;
        const size_t rows = static_cast<size_t>(std::max(1.0f, std::floor((footer - 95) / 23)));
        const auto maxOffset = bones.size() > rows ? bones.size() - rows : 0;
        rowOffset_ = std::min(rowOffset_, maxOffset);
        const float wheel = Input::getMouseWheel();
        if (Rect{panel, 81, side, footer - 81}.contains(mouseX_, mouseY_) && wheel != 0) {
            rowOffset_ = static_cast<size_t>(std::clamp(static_cast<int>(rowOffset_) - (wheel > 0 ? 3 : -3),
                                                       0, static_cast<int>(maxOffset)));
        }
        const float listY = 82;
        const auto lastRow = [&] { return std::min(hierarchy_.size(), rowOffset_ + rows); };
        for (size_t row = rowOffset_; row < lastRow(); ++row) {
            if (click_ && Rect{panel, listY + 23 * (row - rowOffset_), side, 22}.contains(mouseX_, mouseY_)) select(hierarchy_[row]);
        }

        const auto* selectedClip = clip();
        if (!live_) {
            if (button({12, footer, 28, 26}, "<")) { clipIndex_ = (clipIndex_ + preview_->rig()->clips.size()) % (preview_->rig()->clips.size() + 1); dirty_ = true; time_ = 0; }
            if (button({46, footer, 28, 26}, ">")) { clipIndex_ = (clipIndex_ + 1) % (preview_->rig()->clips.size() + 1); dirty_ = true; time_ = 0; }
            selectedClip = clip();
            if (selectedClip && button({80, footer, 70, 26}, playing_ ? "Pause" : "Play")) playing_ = !playing_;
        }
        const Rect timeline{12, footer + 32, area.w, 14};
        const Rect axes[] = {{12, footer + 70, (area.w - 16) / 3, 16},
                             {12 + (area.w + 8) / 3, footer + 70, (area.w - 16) / 3, 16},
                             {12 + (area.w + 8) * 2 / 3, footer + 70, (area.w - 16) / 3, 16}};
        float* angles[] = {&degrees_.x, &degrees_.y, &degrees_.z};
        if (!down_) slider_ = -1;
        if (!live_) {
            if (selectedClip && click_ && timeline.contains(mouseX_, mouseY_)) slider_ = 3;
            for (int axis = 0; axis < 3; ++axis) if (click_ && axes[axis].contains(mouseX_, mouseY_)) slider_ = axis;
            if (slider_ >= 0 && slider_ < 3) {
                *angles[slider_] = std::round(std::clamp((mouseX_ - axes[slider_].x) / axes[slider_].w, 0.0f, 1.0f) * 360 - 180);
                dirty_ = true;
            }
            if (slider_ == 3 && selectedClip) {
                playing_ = false;
                time_ = std::clamp((mouseX_ - timeline.x) / timeline.w, 0.0f, 1.0f) * selectedClip->duration;
                dirty_ = true;
            }
            if (button({panel, footer + 66, side, 26}, "Reset rotation")) { degrees_ = {}; dirty_ = true; }
            if (dirty_) {
                preview_->preview(selectedClip, time_, joint_, degrees_);
                dirty_ = false;
            }
        }
        useCamera(area);
        if (button({panel, footer + 35, side, 26}, "Skin weights", weights_)) weights_ = !weights_;
        drawModel(live_ ? liveAnimator : *preview_, area, height, rows, textures);
        text("Right-drag to orbit | Scroll to zoom", 22, area.y + 8);
        text("HIERARCHY", panel + 4, 58, "cyan");
        for (size_t row = rowOffset_; row < lastRow(); ++row) {
            const auto index = hierarchy_[row];
            const auto& bone = bones[index];
            const float y = listY + 23 * (row - rowOffset_);
            const auto color = index == joint_ ? "#473c2e" : "#1b2737";
            fill({panel, y, side, 22}, color);
            const std::string label = "#" + std::to_string(index) + (bone.name.empty() ? "" : "  " + bone.name);
            const float indent = std::min(depth_[index], 6) * 12.0f;
            text(label.substr(0, static_cast<size_t>((side - indent - 14) / 10)), panel + 7 + indent, y + 4,
                 index == joint_ ? "yellow" : "white");
        }
        if (button({panel, footer, side, 26}, copyStatus_.empty() ? "Copy joint #" + std::to_string(joint_) :
                   copyStatus_.substr(0, static_cast<size_t>((side - 16) / 10)))) copyJoint();
        const auto* displayedClip = live_ ? liveAnimator.currentClip() : selectedClip;
        const auto displayedTime = live_ ? liveAnimator.clipTime() : time_;
        std::ostringstream label;
        label << (displayedClip ? displayedClip->name.substr(0, 18) : "Bind pose");
        if (displayedClip) label << "  " << std::fixed << std::setprecision(2) << displayedTime << "s";
        const float labelX = live_ ? 16 : 159;
        text(label.str().substr(0, static_cast<size_t>((panel - labelX - 11) / 10)), labelX, footer + 6);
        fill(timeline, "#253347");
        if (displayedClip) fill({timeline.x, timeline.y, timeline.w * static_cast<float>(displayedTime / displayedClip->duration), timeline.h}, "#398caa");
        if (live_) {
            text("Live pose | F3 returns to the game view", 14, footer + 58);
        } else {
            constexpr const char* axisNames[] = {"X", "Y", "Z"};
            constexpr const char* axisColors[] = {"#d46b70", "#56ad78", "#5b8cd4"};
            for (int axis = 0; axis < 3; ++axis) {
                const auto& rect = axes[axis];
                text(std::string(axisNames[axis]) + "  " + std::to_string(static_cast<int>(*angles[axis])) + " deg", rect.x, rect.y - 19);
                fill(rect, "#253347");
                fill({rect.x, rect.y, rect.w * (*angles[axis] + 180) / 360, rect.h}, axisColors[axis]);
            }
        }
        return nextEntity;
    }
};
#endif
} // namespace zenith
#endif
