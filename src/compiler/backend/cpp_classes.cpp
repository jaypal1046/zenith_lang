#include "backend/codegen.h"
#include "cpp_identifier.h"

using zenith::codegen::cppIdentifier;

static std::string mapBuiltinInterfaceBase(const std::string& interface_name) {
    if (interface_name == "Scene") {
        return "zenith::game::Scene";
    }
    return interface_name;
}

static bool classImplementsInterface(const ClassDeclNode* node, const std::string& interface_name) {
    for (const auto& implemented : node->implemented_interfaces) {
        if (implemented == interface_name) {
            return true;
        }
    }
    return false;
}

void CodeGenerator::generateClass(ClassDeclNode* node) {
    bool is_scene_class = classImplementsInterface(node, "Scene");
    indent();
    output << "class " << node->class_name;

    // Inheritance: @managed → zenith::mem::Managed; interfaces follow
    bool has_base = node->is_managed || !node->implemented_interfaces.empty();
    if (has_base) {
        output << " : ";
        bool first = true;
        if (node->is_managed) {
            output << "public zenith::mem::Managed";
            first = false;
        }
        for (size_t i = 0; i < node->implemented_interfaces.size(); ++i) {
            if (!first) output << ", ";
            output << "public " << mapBuiltinInterfaceBase(node->implemented_interfaces[i]);
            first = false;
        }
    }
    output << " {\n";
    output << "private:\n";
    
    indent_level++;
    for (const auto& arg : node->primary_constructor_args) {
        indent(); output << mapType(arg->type.get()) << " " << cppIdentifier(arg->var_name) << ";\n";
    }
    indent_level--;

    output << "public:\n";
    indent_level++;
    
    // Custom fields
    for (const auto& field : node->fields) {
        indent(); output << mapType(field->type.get()) << " " << cppIdentifier(field->var_name);
        if (field->initializer) {
            output << " = " << generateExpression(field->initializer.get());
        }
        output << ";\n";
    }
    output << "\n";
    
    indent(); output << node->class_name << "(";
    for (size_t i = 0; i < node->primary_constructor_args.size(); ++i) {
        const auto& parameter = node->primary_constructor_args[i];
        output << mapType(parameter->type.get()) << " " << cppIdentifier(parameter->var_name);
        if (parameter->initializer) {
            output << " = " << generateExpression(parameter->initializer.get());
        }
        if (i < node->primary_constructor_args.size() - 1) output << ", ";
    }
    output << ") ";
    
    if (!node->primary_constructor_args.empty()) {
        output << ": ";
        for (size_t i = 0; i < node->primary_constructor_args.size(); ++i) {
            output << cppIdentifier(node->primary_constructor_args[i]->var_name) << "(" << cppIdentifier(node->primary_constructor_args[i]->var_name) << ")";
            if (i < node->primary_constructor_args.size() - 1) output << ", ";
        }
    }
    output << " {}\n";

    if (node->primary_constructor_args.empty() && !node->fields.empty()) {
        indent(); output << node->class_name << "(";
        for (size_t i = 0; i < node->fields.size(); ++i) {
            output << mapType(node->fields[i]->type.get()) << " " << cppIdentifier(node->fields[i]->var_name);
            if (i < node->fields.size() - 1) output << ", ";
        }
        output << ") : ";
        for (size_t i = 0; i < node->fields.size(); ++i) {
            output << cppIdentifier(node->fields[i]->var_name) << "(" << cppIdentifier(node->fields[i]->var_name) << ")";
            if (i < node->fields.size() - 1) output << ", ";
        }
        output << " {}\n";
    }

    if (is_scene_class) {
        output << "\n";
        indent(); output << "zenith::game::EntityId createEntity(std::string name) {\n";
        indent_level++;
        indent(); output << "return world.createEntity(name);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setEntityName(zenith::game::EntityId entity, std::string name) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "if (zenith::game::NameComponent* component = world.getName(entity)) {\n";
        indent_level++;
        indent(); output << "component->value = name;\n";
        indent_level--;
        indent(); output << "} else {\n";
        indent_level++;
        indent(); output << "world.addName(entity, name);\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "std::string entityName(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::NameComponent* component = world.getName(entity)) {\n";
        indent_level++;
        indent(); output << "return component->value;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return \"\";\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setEntityTag(zenith::game::EntityId entity, std::string tag) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "if (zenith::game::TagComponent* component = world.getTag(entity)) {\n";
        indent_level++;
        indent(); output << "component->value = tag;\n";
        indent_level--;
        indent(); output << "} else {\n";
        indent_level++;
        indent(); output << "world.addTag(entity, tag);\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "std::string entityTag(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::TagComponent* component = world.getTag(entity)) {\n";
        indent_level++;
        indent(); output << "return component->value;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return \"\";\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setEntityStableId(zenith::game::EntityId entity, std::string id) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "world.setStableId(entity, id);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "std::string entityStableId(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::StableIdComponent* component = world.getStableId(entity)) {\n";
        indent_level++;
        indent(); output << "return component->value;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return \"\";\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId findEntityByName(std::string name) {\n";
        indent_level++;
        indent(); output << "std::optional<zenith::game::EntityId> entity = world.findByName(name);\n";
        indent(); output << "return entity.has_value() ? entity.value() : zenith::game::EntityId::invalid();\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId findEntityByStableId(std::string id) {\n";
        indent_level++;
        indent(); output << "std::optional<zenith::game::EntityId> entity = world.findByStableId(id);\n";
        indent(); output << "return entity.has_value() ? entity.value() : zenith::game::EntityId::invalid();\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId findEntityByTag(std::string tag) {\n";
        indent_level++;
        indent(); output << "std::optional<zenith::game::EntityId> entity = world.findByTag(tag);\n";
        indent(); output << "return entity.has_value() ? entity.value() : zenith::game::EntityId::invalid();\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool setParent(zenith::game::EntityId child, zenith::game::EntityId parent) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::setParent(child, parent);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool clearParent(zenith::game::EntityId child) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::clearParent(child);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId parentOf(zenith::game::EntityId child) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::parentOf(child);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "int childCount(zenith::game::EntityId parent) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::childCount(parent);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId childAt(zenith::game::EntityId parent, int index) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::childAt(parent, index);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId spawnSprite(std::string name, float x, float y, float w, float h, std::string color) {\n";
        indent_level++;
        indent(); output << "zenith::game::EntityId entity = world.createEntity(name);\n";
        indent(); output << "zenith::game::Transform2D& transform = world.addTransform2D(entity);\n";
        indent(); output << "transform.position = zenith::physics::Vec2(x, y);\n";
        indent(); output << "zenith::game::SpriteRenderer2D& sprite = world.addSpriteRenderer2D(entity);\n";
        indent(); output << "sprite.size = zenith::physics::Vec2(w, h);\n";
        indent(); output << "sprite.tintColor = color;\n";
        indent(); output << "return entity;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId spawnTexturedSprite(std::string name, std::string texturePath, float x, float y, float w, float h, std::string color) {\n";
        indent_level++;
        indent(); output << "zenith::game::EntityId entity = spawnSprite(name, x, y, w, h, color);\n";
        indent(); output << "if (zenith::game::SpriteRenderer2D* sprite = world.getSpriteRenderer2D(entity)) {\n";
        indent_level++;
        indent(); output << "sprite->textureHandle = zenith::resource::ResourceManager::getInstance().loadTextureHandle(texturePath);\n";
        indent(); output << "sprite->texture = zenith::resource::ResourceManager::getInstance().loadTexture(sprite->textureHandle);\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return entity;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::EntityId spawnCamera2D(std::string name, float x, float y, float zoom, bool primary) {\n";
        indent_level++;
        indent(); output << "zenith::game::EntityId entity = world.createEntity(name);\n";
        indent(); output << "zenith::game::Transform2D& transform = world.addTransform2D(entity);\n";
        indent(); output << "transform.position = zenith::physics::Vec2(x, y);\n";
        indent(); output << "if (primary) {\n";
        indent_level++;
        indent(); output << "std::optional<zenith::game::EntityId> current = world.primaryCamera2D();\n";
        indent(); output << "if (current.has_value()) {\n";
        indent_level++;
        indent(); output << "if (zenith::game::Camera2DComponent* existing = world.getCamera2D(current.value())) {\n";
        indent_level++;
        indent(); output << "existing->primary = false;\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "zenith::game::Camera2DComponent& camera = world.addCamera2D(entity);\n";
        indent(); output << "camera.zoom = zoom;\n";
        indent(); output << "camera.primary = primary;\n";
        indent(); output << "return entity;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool destroyEntity(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return world.destroyEntity(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool isEntityAlive(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return world.isAlive(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "int entityCount() {\n";
        indent_level++;
        indent(); output << "return static_cast<int>(world.entityCount());\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setEntityPosition2D(zenith::game::EntityId entity, float x, float y) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "zenith::game::Transform2D* transform = world.getTransform2D(entity);\n";
        indent(); output << "if (transform == nullptr) {\n";
        indent_level++;
        indent(); output << "transform = &world.addTransform2D(entity);\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "transform->position = zenith::physics::Vec2(x, y);\n";
        indent(); output << "if (zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "body->position = transform->position;\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void moveEntity2D(zenith::game::EntityId entity, float dx, float dy) {\n";
        indent_level++;
        indent(); output << "setEntityPosition2D(entity, entityPositionX(entity) + dx, entityPositionY(entity) + dy);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "float entityPositionX(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::Transform2D* transform = world.getTransform2D(entity)) {\n";
        indent_level++;
        indent(); output << "return transform->position.x;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "if (const zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "return body->position.x;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return 0.0f;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "float entityPositionY(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::Transform2D* transform = world.getTransform2D(entity)) {\n";
        indent_level++;
        indent(); output << "return transform->position.y;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "if (const zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "return body->position.y;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return 0.0f;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setSpriteColor(zenith::game::EntityId entity, std::string color) {\n";
        indent_level++;
        indent(); output << "if (zenith::game::SpriteRenderer2D* sprite = world.getSpriteRenderer2D(entity)) {\n";
        indent_level++;
        indent(); output << "sprite->tintColor = color;\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setSpriteTexture(zenith::game::EntityId entity, std::string texturePath) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "zenith::game::SpriteRenderer2D* sprite = world.getSpriteRenderer2D(entity);\n";
        indent(); output << "if (sprite == nullptr) {\n";
        indent_level++;
        indent(); output << "sprite = &world.addSpriteRenderer2D(entity);\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "sprite->textureHandle = zenith::resource::ResourceManager::getInstance().loadTextureHandle(texturePath);\n";
        indent(); output << "sprite->texture = zenith::resource::ResourceManager::getInstance().loadTexture(sprite->textureHandle);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "std::string spriteTexturePath(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::game::SpriteRenderer2D* sprite = world.getSpriteRenderer2D(entity)) {\n";
        indent_level++;
        indent(); output << "if (!sprite->textureHandle.path.empty()) {\n";
        indent_level++;
        indent(); output << "return sprite->textureHandle.path;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "if (sprite->texture) {\n";
        indent_level++;
        indent(); output << "return sprite->texture->path;\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return \"\";\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachBody2D(zenith::game::EntityId entity, float mass, float gravityScale, float friction, float restitution) {\n";
        indent_level++;
        indent(); output << "if (!world.isAlive(entity)) {\n";
        indent_level++;
        indent(); output << "return;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity);\n";
        indent(); output << "if (body == nullptr) {\n";
        indent_level++;
        indent(); output << "body = &world.addRigidBody2D(entity);\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "body->mass = (mass <= 0.0f) ? 1.0f : mass;\n";
        indent(); output << "body->gravityScale = gravityScale;\n";
        indent(); output << "body->friction = friction;\n";
        indent(); output << "body->restitution = restitution;\n";
        indent(); output << "if (const zenith::game::Transform2D* transform = world.getTransform2D(entity)) {\n";
        indent_level++;
        indent(); output << "body->position = transform->position;\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::BoxCollider2DView boxCollider2D(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::boxCollider2D(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::CircleCollider2DView circleCollider2D(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::circleCollider2D(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::CapsuleCollider2DView capsuleCollider2D(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::capsuleCollider2D(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachBoxCollider2D(zenith::game::EntityId entity, float width, float height, bool isTrigger) {\n";
        indent_level++;
        indent(); output << "zenith::game::Scene::attachBoxCollider2D(entity, width, height, isTrigger);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachCircleCollider2D(zenith::game::EntityId entity, float radius, bool isTrigger) {\n";
        indent_level++;
        indent(); output << "zenith::game::Scene::attachCircleCollider2D(entity, radius, isTrigger);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachCapsuleCollider2D(zenith::game::EntityId entity, float height, float radius, bool isTrigger) {\n";
        indent_level++;
        indent(); output << "zenith::game::Scene::attachCapsuleCollider2D(entity, height, radius, isTrigger);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void setBodyVelocity2D(zenith::game::EntityId entity, float vx, float vy) {\n";
        indent_level++;
        indent(); output << "if (zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "body->velocity = zenith::physics::Vec2(vx, vy);\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void applyBodyImpulse2D(zenith::game::EntityId entity, float ix, float iy) {\n";
        indent_level++;
        indent(); output << "if (zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "body->applyImpulse(zenith::physics::Vec2(ix, iy));\n";
        indent_level--;
        indent(); output << "}\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "float bodyVelocityX(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "return body->velocity.x;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return 0.0f;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "float bodyVelocityY(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "if (const zenith::physics::RigidBody2D* body = world.getRigidBody2D(entity)) {\n";
        indent_level++;
        indent(); output << "return body->velocity.y;\n";
        indent_level--;
        indent(); output << "}\n";
        indent(); output << "return 0.0f;\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool overlaps2D(zenith::game::EntityId first, zenith::game::EntityId second) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::overlaps2D(first, second);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool containsPoint2D(zenith::game::EntityId entity, float x, float y) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::containsPoint2D(entity, x, y);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::RaycastHit2DResult raycast2D(float originX, float originY, float directionX, float directionY, float maxDistance) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::raycast2D(originX, originY, directionX, directionY, maxDistance);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::BoxCollider3DView boxCollider3D(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::boxCollider3D(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::SphereCollider3DView sphereCollider3D(zenith::game::EntityId entity) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::sphereCollider3D(entity);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachBoxCollider3D(zenith::game::EntityId entity, float width, float height, float depth, bool isTrigger) {\n";
        indent_level++;
        indent(); output << "zenith::game::Scene::attachBoxCollider3D(entity, width, height, depth, isTrigger);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "void attachSphereCollider3D(zenith::game::EntityId entity, float radius, bool isTrigger) {\n";
        indent_level++;
        indent(); output << "zenith::game::Scene::attachSphereCollider3D(entity, radius, isTrigger);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool overlaps3D(zenith::game::EntityId first, zenith::game::EntityId second) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::overlaps3D(first, second);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool containsPoint3D(zenith::game::EntityId entity, float x, float y, float z) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::containsPoint3D(entity, x, y, z);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "zenith::game::RaycastHit3DResult raycast3D(float originX, float originY, float originZ, float directionX, float directionY, float directionZ, float maxDistance) {\n";
        indent_level++;
        indent(); output << "return zenith::game::Scene::raycast3D(originX, originY, originZ, directionX, directionY, directionZ, maxDistance);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool followPrimaryCamera2D(zenith::game::EntityId target, float offsetX, float offsetY, float smoothing) {\n";
        indent_level++;
        indent(); output << "return zenith::followPrimaryCamera2D(world, target, zenith::physics::Vec2(offsetX, offsetY), smoothing);\n";
        indent_level--;
        indent(); output << "}\n\n";

        indent(); output << "bool followPrimaryCamera3D(zenith::game::EntityId target, float offsetX, float offsetY, float offsetZ, float smoothing) {\n";
        indent_level++;
        indent(); output << "return zenith::followPrimaryCamera3D(world, target, zenith::physics::Vec3(offsetX, offsetY, offsetZ), smoothing);\n";
        indent_level--;
        indent(); output << "}\n";
    }

    // @managed: generate GC child enumeration override
    if (node->is_managed) {
        output << "\n";
        indent(); output << "void __gc_enumerate(std::vector<zenith::mem::RcBlock*>& out) override {\n";
        indent_level++;
        for (const auto& field : node->fields) {
            std::string ft = field->type ? field->type->type_name : "";
            if (ft == "Ref" || ft == "Weak") {
                // Access the block via the smart pointer's internal block
                indent(); output << "// GC trace field: " << field->var_name << "\n";
            }
        }
        indent_level--;
        indent(); output << "}\n";
    }
    output << "\n";

    for (const auto& method : node->methods) {
        is_inside_class_method = true;
        if (auto* agentic = dynamic_cast<AgenticFunctionNode*>(method.get())) {
            generateAgenticFunction(agentic);
        } else {
            generateFunction(method.get());
        }
        is_inside_class_method = false;
    }

    if (is_scene_class) {
        indent(); output << "bool acceptsAsyncCallback(const std::string& name) const override {\n";
        indent_level++;
        for (const auto& method : node->methods) {
            if (!method->is_async && method->return_type->type_name == "Void" &&
                method->parameters.size() == 1 && method->parameters[0]->type->type_name == "String") {
                indent(); output << "if (name == \"" << method->function_name << "\") return true;\n";
            }
        }
        indent(); output << "return false;\n";
        indent_level--;
        indent(); output << "}\n\n";
    }
    // Generate triggerCallback dispatcher
    indent(); output << "void triggerCallback(std::string name, std::string val = \"\") {\n";
    indent_level++;
    for (const auto& method : node->methods) {
        if (method->function_name != "build") {
            if (method->parameters.empty()) {
                indent();
                output << "if (name == \"" << method->function_name << "\") { this->" << method->function_name << "(); return; }\n";
            } else if (method->parameters.size() == 1) {
                std::string param_type = mapType(method->parameters[0]->type.get());
                indent();
                if (param_type == "std::string") {
                    output << "if (name == \"" << method->function_name << "\") { this->" << method->function_name << "(val); return; }\n";
                } else if (param_type == "bool") {
                    output << "if (name == \"" << method->function_name << "\") { this->" << method->function_name << "(val == \"true\"); return; }\n";
                } else if (param_type == "int") {
                    output << "if (name == \"" << method->function_name << "\") { try { this->" << method->function_name << "(std::stoi(val)); } catch(...) {} return; }\n";
                } else if (param_type == "float") {
                    output << "if (name == \"" << method->function_name << "\") { try { this->" << method->function_name << "(std::stof(val)); } catch(...) {} return; }\n";
                }
            }
        }
    }
    indent_level--;
    indent(); output << "}\n\n";

    bool has_trigger_entity_callback = false;
    for (const auto& method : node->methods) {
        if (method->function_name == "triggerEntityCallback") {
            has_trigger_entity_callback = true;
            break;
        }
    }

    if (is_scene_class && !has_trigger_entity_callback) {
        indent(); output << "void triggerEntityCallback(std::string name, zenith::game::EntityId entity) override {\n";
        indent_level++;
        for (const auto& method : node->methods) {
            if (method->function_name == "build" || method->function_name == "triggerCallback") {
                continue;
            }
            if (method->parameters.size() == 1) {
                std::string param_type = mapType(method->parameters[0]->type.get());
                if (param_type == "zenith::game::EntityId") {
                    indent();
                    output << "if (name == \"" << method->function_name << "\") { this->" << method->function_name << "(entity); return; }\n";
                }
            }
        }
        indent_level--;
        indent(); output << "}\n\n";
    }
    
    indent_level--;
    indent(); output << "};\n\n";
}

void CodeGenerator::generateInterface(InterfaceDeclNode* node) {
    if (node->interface_name == "Canvas" || node->interface_name == "Scene") {
        return;
    }
    indent();
    output << "class " << node->interface_name << " {\n";
    output << "public:\n";
    indent_level++;
    indent(); output << "virtual ~" << node->interface_name << "() = default;\n";
    for (const auto& method : node->methods) {
        indent();
        output << "virtual ";
        if (method->is_async) {
            output << "zenith::stdlib::Future<" << mapType(method->return_type.get()) << "> ";
        } else {
            output << mapType(method->return_type.get()) << " ";
        }
        output << method->function_name << "(";
        for (size_t i = 0; i < method->parameters.size(); ++i) {
            const auto& parameter = method->parameters[i];
            output << mapParameterType(parameter->type.get()) << " " << cppIdentifier(parameter->var_name);
            if (parameter->initializer) {
                output << " = " << generateExpression(parameter->initializer.get());
            }
            if (i < method->parameters.size() - 1) output << ", ";
        }
        output << ") = 0;\n";
    }
    indent_level--;
    indent(); output << "};\n\n";
}
