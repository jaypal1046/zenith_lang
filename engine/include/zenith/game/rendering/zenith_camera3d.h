#ifndef ZENITH_CAMERA3D_H
#define ZENITH_CAMERA3D_H

#include "../zenith_window.h"
#include "../zenith_mesh_data.h"
#include <cmath>

namespace zenith {

struct Vector3 {
    float x = 0.0f;
    float y = 0.0f;
    float z = 0.0f;
};

struct Camera3D {
    Vector3 position{0.0f, 10.0f, 10.0f};
    Vector3 target{0.0f, 0.0f, 0.0f};
    Vector3 up{0.0f, 1.0f, 0.0f};
    float fovy = 45.0f;
    float aspectRatio = 1.777f;
    float nearClip = 0.1f;
    float farClip = 1000.0f;

    static void beginCamera3D(const Camera3D& camera) {
#ifdef _WIN32
        glMatrixMode(GL_PROJECTION);
        glPushMatrix();
        glLoadIdentity();

        float top = tanf(camera.fovy * 0.5f * 3.14159265f / 180.0f) * camera.nearClip;
        float right = top * camera.aspectRatio;
        glFrustum(-right, right, -top, top, camera.nearClip, camera.farClip);

        glMatrixMode(GL_MODELVIEW);
        glPushMatrix();
        glLoadIdentity();

        Vector3 forward{camera.target.x - camera.position.x, camera.target.y - camera.position.y, camera.target.z - camera.position.z};
        float length = std::sqrt(forward.x * forward.x + forward.y * forward.y + forward.z * forward.z);
        if (length < 0.0001f) forward = {0.0f, 0.0f, -1.0f};
        else { forward.x /= length; forward.y /= length; forward.z /= length; }
        Vector3 side{forward.y * camera.up.z - forward.z * camera.up.y,
                     forward.z * camera.up.x - forward.x * camera.up.z,
                     forward.x * camera.up.y - forward.y * camera.up.x};
        length = std::sqrt(side.x * side.x + side.y * side.y + side.z * side.z);
        if (length < 0.0001f) {
            // Choose a perpendicular axis when up and viewing direction are parallel.
            Vector3 up = std::fabs(forward.y) < 0.9f ? Vector3{0, 1, 0} : Vector3{1, 0, 0};
            side = {forward.y * up.z - forward.z * up.y, forward.z * up.x - forward.x * up.z, forward.x * up.y - forward.y * up.x};
            length = std::sqrt(side.x * side.x + side.y * side.y + side.z * side.z);
        }
        side.x /= length; side.y /= length; side.z /= length;
        Vector3 up{side.y * forward.z - side.z * forward.y,
                   side.z * forward.x - side.x * forward.z,
                   side.x * forward.y - side.y * forward.x};
        const float view[] = {side.x, up.x, -forward.x, 0, side.y, up.y, -forward.y, 0,
                              side.z, up.z, -forward.z, 0, 0, 0, 0, 1};
        glMultMatrixf(view);
        glTranslatef(-camera.position.x, -camera.position.y, -camera.position.z);
        glEnable(GL_DEPTH_TEST);
#endif
    }

    static void endCamera3D() {
#ifdef _WIN32
        glDisable(GL_DEPTH_TEST);
        glMatrixMode(GL_PROJECTION);
        glPopMatrix();
        glMatrixMode(GL_MODELVIEW);
        glPopMatrix();
#endif
    }
};

class Renderer3D {
public:
    static void drawMesh(const MeshData& mesh, unsigned int textureId, size_t first = 0, size_t count = 0, const Color& tint = Color::White()) {
#ifdef _WIN32
        if (first > mesh.vertices.size()) return;
        if (count == 0) count = mesh.vertices.size() - first;
        if (count > mesh.vertices.size() - first || first % 3 || count % 3) return;
        glPushAttrib(GL_ENABLE_BIT | GL_TEXTURE_BIT | GL_CURRENT_BIT);
        if (textureId) {glEnable(GL_TEXTURE_2D);glBindTexture(GL_TEXTURE_2D,textureId);}
        else glDisable(GL_TEXTURE_2D);
        glColor4f(tint.r,tint.g,tint.b,tint.a);
        glBegin(GL_TRIANGLES);
        for (size_t i=first; i<first+count; ++i) {
            const auto& vertex = mesh.vertices[i];
            glNormal3f(vertex.nx,vertex.ny,vertex.nz);
            glTexCoord2f(vertex.u,vertex.v);
            glVertex3f(vertex.x,vertex.y,vertex.z);
        }
        glEnd();
        glPopAttrib();
#endif
    }

    static void drawCube(const Vector3& pos, float width, float height, float length, const Color& color) {
#ifdef _WIN32
        float w2 = width * 0.5f;
        float h2 = height * 0.5f;
        float l2 = length * 0.5f;

        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_QUADS);
            // Front Face
            glNormal3f(0, 0, 1);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z + l2);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z + l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z + l2);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z + l2);

            // Back Face
            glNormal3f(0, 0, -1);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z - l2);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z - l2);

            // Left, right, top, and bottom faces.
            glNormal3f(-1, 0, 0);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z - l2);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z + l2);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z + l2);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z - l2);
            glNormal3f(1, 0, 0);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z + l2);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z + l2);
            glNormal3f(0, 1, 0);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z + l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z + l2);
            glVertex3f(pos.x + w2, pos.y + h2, pos.z - l2);
            glVertex3f(pos.x - w2, pos.y + h2, pos.z - l2);
            glNormal3f(0, -1, 0);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z - l2);
            glVertex3f(pos.x + w2, pos.y - h2, pos.z + l2);
            glVertex3f(pos.x - w2, pos.y - h2, pos.z + l2);
        glEnd();
#endif
    }

    static void drawGrid3D(int slices, float spacing, const Color& color = Color{0.3f, 0.3f, 0.3f, 1.0f}) {
#ifdef _WIN32
        float halfSize = (slices * spacing) * 0.5f;
        glColor4f(color.r, color.g, color.b, color.a);
        glBegin(GL_LINES);
        for (int i = 0; i <= slices; ++i) {
            float pos = -halfSize + i * spacing;
            glVertex3f(pos, 0.0f, -halfSize);
            glVertex3f(pos, 0.0f, halfSize);

            glVertex3f(-halfSize, 0.0f, pos);
            glVertex3f(halfSize, 0.0f, pos);
        }
        glEnd();
#endif
    }
};

} // namespace zenith

#endif // ZENITH_CAMERA3D_H
