// Compile after generating build/textured_scene_3d.cpp from the Zenith example.
#define main zenith_example_main
#include "../../build/textured_scene_3d.cpp"
#undef main
#include <cassert>

static void checkLighting() {
    using namespace zenith;
    game::Scene scene;
    scene.spawnCamera3D("Camera", 0, 0, 4, 55, true);
    auto entity = scene.world.createEntity("Triangle");
    scene.world.addTransform3D(entity).scale = {1, 1, 3};
    auto& surface = scene.world.addMeshRenderer3D(entity);
    surface.mesh = std::make_shared<resource::MeshAsset>("Lighting test triangle");
    surface.mesh->geometry.vertices = {
        {-1, -1, 0, 0, 0, 0, 0, 1}, {1, -1, 0, 0, 0, 0, 0, 1}, {0, 1, 0, 0, 0, 0, 0, 1}
    };

    WorldRenderer3D renderer;
    auto pixel = [&]() {
        glClear(GL_COLOR_BUFFER_BIT);
        assert(renderer.draw(scene.world) == 1);
        std::array<unsigned char, 4> rgba{};
        glReadPixels(320, 180, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, rgba.data());
        assert(glGetError() == GL_NO_ERROR);
        return rgba;
    };

    const auto unlit = pixel();
    assert(unlit[0] > 240 && unlit[1] > 240 && unlit[2] > 240);
    auto sun = scene.spawnDirectionalLight3D("Sun", 0, 0, 0, 0, 0, -1, "#ff0000", 0.45f, false);
    const auto lit = pixel();
    assert(lit[0] > 170 && lit[0] < 210 && lit[1] > 60 && lit[1] < 90);
    auto direction = scene.directionalLight3D(sun);
    direction.directionZ = 1;
    const auto ambient = pixel();
    assert(ambient[0] == ambient[1] && ambient[0] < lit[0]);

    auto lamp = scene.spawnPointLight3D("Lamp", 0, 0, 2, "blue", 0.6f, 10);
    auto point = scene.pointLight3D(lamp);
    glEnable(GL_LIGHT1);
    const auto wideRange = pixel();
    assert(wideRange[2] > ambient[2] + 60 && wideRange[0] == ambient[0]);
    assert(glIsEnabled(GL_LIGHT1) && !glIsEnabled(GL_LIGHTING));
    glDisable(GL_LIGHT1);
    point.range = 1;
    const auto shortRange = pixel();
    assert(shortRange[2] < wideRange[2] - 50);
    point.enabled = false;
    direction.enabled = false;
    assert(pixel() == unlit);
    auto mesh = scene.mesh3D(entity);
    mesh.tint = "#30c4ad";
    const auto tinted = pixel();
    assert(std::abs(tinted[0] - 48) <= 2 && std::abs(tinted[1] - 196) <= 2 &&
           std::abs(tinted[2] - 173) <= 2);
}

static void checkSkinnedMesh() {
    using namespace zenith;
    game::Scene scene;
    scene.spawnCamera3D("Camera", 0, 0.9f, 3.5f, 50, true);
    auto entity = scene.spawnMesh("Attendant", "examples/assets/sdk/attendant.obj", "", 0, 0, 0);
    assert(scene.bindAnimation3D(entity, "examples/assets/sdk/attendant.zanim"));
    scene.spawnDirectionalLight3D("Key", 0, 0, 0, -0.4f, -0.6f, -1, "#c8f4ff", 0.8f, false);
    WorldRenderer3D renderer;
    auto snapshot = [&] {
        glClear(GL_COLOR_BUFFER_BIT);
        assert(renderer.draw(scene.world) == 1);
        std::vector<unsigned char> pixels(640 * 360 * 4);
        glReadPixels(0, 0, 640, 360, GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
        assert(glGetError() == GL_NO_ERROR);
        return pixels;
    };
    const auto rest = snapshot();
    assert(scene.playAnimation3D(entity, "greet", false, 0.15f));
    for (int i = 0; i < 36; ++i) scene.updateFrame(1.0f / 60.0f);
    const auto wave = snapshot();
    int changed = 0;
    for (size_t i = 0; i < rest.size(); i += 4) if (rest[i] != wave[i] || rest[i + 1] != wave[i + 1]) ++changed;
    assert(changed > 300);
}

int main() {
    using namespace zenith;
    NativeWindow window;WindowConfig config;config.width=640;config.height=360;
    config.title="Zenith / Engine Scene Render Check";
    assert(window.initialize(config) && wglGetCurrentContext());
    glViewport(0,0,640,360);
    glMatrixMode(GL_PROJECTION);glLoadIdentity();glOrtho(0,640,360,0,-1,1);
    glMatrixMode(GL_MODELVIEW);glLoadIdentity();
    checkLighting();
    checkSkinnedMesh();
    TexturedScene3D scene;
    SceneGame host(scene);host.init();
    Canvas canvas(80,18,true);
    const auto entity=scene.world.meshEntities3D().at(0);
    const auto camera=*scene.world.primaryCamera3D();
    auto colored=[&]() {
        host.draw(canvas);
        std::vector<unsigned char> pixels(640*360*4);
        glReadPixels(0,0,640,360,GL_RGBA,GL_UNSIGNED_BYTE,pixels.data());
        size_t count=0;
        for(size_t i=0;i<pixels.size();i+=4) if(pixels[i]<65 && pixels[i+1]>100 && pixels[i+2]>120) ++count;
        assert(glGetError()==GL_NO_ERROR);
        return count;
    };
    assert(scene.autoRenderWorld3D && !scene.autoRenderWorld2D);
    host.update(1.0f/30);
    assert(static_cast<float>(scene.transform3D(entity).rotationY)>0);
    scene.transform3D(entity).rotationY=0;
    const auto initial=colored();assert(initial>200);
    scene.mesh3D(entity).visible=false;assert(colored()==0);
    scene.mesh3D(entity).visible=true;
    scene.transform3D(entity).x=100;assert(colored()==0);
    scene.transform3D(entity).x=0;scene.transform3D(entity).scaleX=2;
    assert(colored()>initial*1.5f);
    scene.transform3D(entity).scaleX=1;
    auto parent=scene.world.createEntity("Parent");scene.world.addTransform3D(parent).position.x=100;
    assert(scene.world.setParent(entity,parent));assert(colored()==0);
    scene.world.clearParent(entity);assert(colored()>200);
    scene.camera3D(camera).rotationY=3.14159265f;assert(colored()==0);
    scene.camera3D(camera).rotationY=0;
    scene.camera3D(camera).farClip=1;assert(colored()==0);
    scene.camera3D(camera).farClip=1000;
    auto cameraParent = scene.world.createEntity("Camera parent");
    auto& parentPose = scene.world.addTransform3D(cameraParent);
    parentPose.position.z = 14;
    parentPose.rotation.y = 3.14159265f;
    assert(scene.world.setParent(camera, cameraParent));
    assert(colored() == 0);
    scene.camera3D(camera).rotationY = 3.14159265f;
    assert(colored() > 200);
    assert(scene.world.clearParent(camera));
    scene.camera3D(camera).rotationY = 0;
    scene.camera3D(camera).viewportX=0.5f;scene.camera3D(camera).viewportWidth=0.5f;
    assert(colored()>100);
    std::vector<unsigned char> viewportPixels(640*360*4);
    glReadPixels(0,0,640,360,GL_RGBA,GL_UNSIGNED_BYTE,viewportPixels.data());
    size_t leftColor=0,rightColor=0;
    for(size_t i=0;i<viewportPixels.size();i+=4) if(viewportPixels[i]<65 && viewportPixels[i+1]>100 && viewportPixels[i+2]>120) {
        if((i/4)%640<320) ++leftColor;else ++rightColor;
    }
    assert(leftColor==0 && rightColor>100);
    GLint viewport[4];glGetIntegerv(GL_VIEWPORT,viewport);
    assert(viewport[0]==0 && viewport[1]==0 && viewport[2]==640 && viewport[3]==360);
    Renderer2D::drawRect(0,0,16,16,Color::Green());
    unsigned char overlay[4]{};glReadPixels(8,352,1,1,GL_RGBA,GL_UNSIGNED_BYTE,overlay);
    assert(overlay[1]>200 && overlay[0]<30);
    auto clone=scene.world.cloneEntity(entity);
    assert(scene.world.getMeshRenderer3D(clone)->texturePath=="examples/assets/city_car/car.bmp");
    scene.world.destroyEntity(clone);
    scene.mesh3D(entity).texturePath="examples/assets/city_car/missing.bmp";
    bool missingTexture=false;
    try {host.draw(canvas);} catch(const std::runtime_error& e) {missingTexture=std::string(e.what()).find("missing.bmp")!=std::string::npos;}
    assert(missingTexture && glGetError()==GL_NO_ERROR);
    scene.mesh3D(entity).texturePath="examples/assets/city_car/car.bmp";
    auto broken=scene.spawnMesh("Broken","examples/assets/city_car/missing.obj","",0,0,0);
    bool missingMesh=false;
    try {host.draw(canvas);} catch(const std::runtime_error& e) {missingMesh=std::string(e.what()).find("missing.obj")!=std::string::npos;}
    assert(missingMesh);scene.world.destroyEntity(broken);
    WorldRenderer3D renderer;assert(renderer.draw(scene.world)==1 && renderer.textureCount()==1);
    renderer.clear();assert(renderer.textureCount()==0);
    scene.world.removeCamera3D(camera);
    bool missingCamera=false;
    try {host.draw(canvas);} catch(const std::runtime_error& e) {missingCamera=std::string(e.what()).find("primary Camera3D")!=std::string::npos;}
    assert(missingCamera);
    host.shutdown();
    window.shutdown();
    game::Scene invalidScene;invalidScene.autoRenderWorld3D=true;
    bool runtimeCleanup=false;
    try {runScene(invalidScene);} catch(const std::runtime_error&) {runtimeCleanup=wglGetCurrentContext()==nullptr;}
    assert(runtimeCleanup);
    struct ClosingScene:TexturedScene3D {
        int frames=0;
        bool focused=false;
        void onFocusChanged(bool value) override {focused=value;if(!value) zenith::requestGameExit();}
        void onFrame(float dt) override {
            TexturedScene3D::onFrame(dt);
            if(++frames==2) zenith::requestGameExit();
        }
    } closing;
    runScene(closing);
    assert((closing.frames>=2 || !closing.focused) && wglGetCurrentContext()==nullptr);
    std::cout<<"PASS: Zenith-authored textured mesh, directional and point lighting, skinned animation, visibility, transforms, camera projection, overlays and GPU cleanup\n";
}
