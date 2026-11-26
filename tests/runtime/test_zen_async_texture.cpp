#define main zenith_async_texture_example_main
#include "../../build/async_texture_loading.cpp"
#undef main
#include <cassert>

struct CheckedTextureScene : AsyncTextureSDKScene {
    std::thread::id owner=std::this_thread::get_id();
    void triggerCallback(std::string name,std::string value="") override {
        assert(std::this_thread::get_id()==owner && wglGetCurrentContext());
        AsyncTextureSDKScene::triggerCallback(std::move(name),std::move(value));
    }
};

int main() {
    using namespace zenith;
    namespace fs=std::filesystem;
    NativeWindow window;WindowConfig config;config.width=640;config.height=360;
    assert(window.initialize(config));
    GLuint sentinel=0;glGenTextures(1,&sentinel);glBindTexture(GL_TEXTURE_2D,sentinel);
    glPixelStorei(GL_UNPACK_ALIGNMENT,8);
    WorldRenderer3D renderer;DecodedBMP image;image.width=1;image.height=1;image.pixels={255,0,0};
    assert(renderer.setTextureMemoryBudget(2));
    bool rejected=false;
    try {renderer.cacheTexture("blocked.bmp",image);} catch(const std::runtime_error& e) {rejected=std::string(e.what()).find("memory budget")!=std::string::npos;}
    assert(rejected && renderer.textureCount()==0 && renderer.textureMemoryUsage()==0);
    assert(renderer.setTextureMemoryBudget(3));
    GLuint id=renderer.cacheTexture("virtual.bmp",image);assert(id && glIsTexture(id));
    assert(renderer.textureMemoryUsage()==3 && !renderer.setTextureMemoryBudget(2) && renderer.textureMemoryBudget()==3);
    GLint binding=0,alignment=0;glGetIntegerv(GL_TEXTURE_BINDING_2D,&binding);glGetIntegerv(GL_UNPACK_ALIGNMENT,&alignment);
    assert(binding==static_cast<GLint>(sentinel) && alignment==8);
    glBindTexture(GL_TEXTURE_2D,id);glPixelStorei(GL_PACK_ALIGNMENT,1);
    unsigned char pixel[3]{};glGetTexImage(GL_TEXTURE_2D,0,GL_RGB,GL_UNSIGNED_BYTE,pixel);
    assert(pixel[0]==255 && pixel[1]==0 && pixel[2]==0);
    assert(renderer.cacheTexture("./virtual.bmp",{})==id && renderer.textureCount()==1);
    rejected=false;
    try {renderer.cacheTexture("second.bmp",image);} catch(const std::runtime_error&) {rejected=true;}
    assert(rejected && glIsTexture(id) && renderer.textureMemoryUsage()==3);
    assert(renderer.setTextureMemoryBudget(6));GLuint second=renderer.cacheTexture("second.bmp",image);
    assert(renderer.textureMemoryUsage()==6);
    renderer.clear();assert(!glIsTexture(id) && !glIsTexture(second) && renderer.textureMemoryUsage()==0 && renderer.textureMemoryBudget()==6);
    glDeleteTextures(1,&sentinel);glBindTexture(GL_TEXTURE_2D,0);

    const auto root=fs::temp_directory_path()/("zenith_async_texture_"+std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    assert(fs::create_directory(root));
    struct Cleanup {fs::path path;~Cleanup() {std::error_code e;fs::remove_all(path,e);}} cleanup{root};
    const auto file=root/fs::u8path("texture_\u03bb.bmp");
    std::string bytes(58,'\0');
    auto put=[&](int offset,uint32_t value) {for(int i=0;i<4;++i) bytes[offset+i]=static_cast<char>(value>>(8*i));};
    bytes[0]='B';bytes[1]='M';put(2,58);put(10,54);put(14,40);put(18,1);put(22,1);bytes[26]=1;bytes[28]=24;bytes[56]=char(255);
    auto write=[&](const std::string& data) {std::ofstream output(file,std::ios::binary|std::ios::trunc);output.write(data.data(),data.size());output.close();assert(output);};
    write(bytes);
    CheckedTextureScene scene;SceneGame host(scene);host.init();
    auto until=[&](auto condition) {
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(5);
        while(!condition() && std::chrono::steady_clock::now()<deadline) {host.tasks.poll();std::this_thread::yield();}
        assert(condition());
    };
    until([&]{return scene.successes==1;});
    const int initialUsage=scene.texture3DMemoryUsage();
    assert(initialUsage>0 && scene.textureBytes==initialUsage && !scene.setTexture3DMemoryBudget(-1));
    assert(scene.setTexture3DMemoryBudget(initialUsage));
    const int budgetFailures=scene.failures;
    scene.preloadTexture3DAsync(file.u8string(),"onLoaded","onError",1000,-1);
    until([&]{return scene.failures==budgetFailures+1;});
    assert(scene.error.find("memory budget")!=std::string::npos && scene.texture3DMemoryUsage()==initialUsage);
    assert(scene.setTexture3DMemoryBudget(initialUsage+3));
    scene.preloadTexture3DAsync(file.u8string(),"onLoaded","onError",1000,-1);
    until([&]{return scene.successes==2;});assert(fs::remove(file));
    assert(scene.texture3DMemoryUsage()==initialUsage+3 && scene.textureBytes==initialUsage+3);
    assert(!scene.setTexture3DMemoryBudget(initialUsage+2) && scene.texture3DMemoryBudget()==initialUsage+3);
    glViewport(0,0,640,360);Canvas canvas(80,18,true);host.draw(canvas);assert(glGetError()==GL_NO_ERROR);
    scene.preloadTexture3DAsync(file.u8string(),"onLoaded","onError",1,-1);
    until([&]{return scene.successes==3;});host.draw(canvas);assert(glGetError()==GL_NO_ERROR);
    const auto blocked=root/"blocked.bmp";
    {std::ofstream output(blocked,std::ios::binary);output.write(bytes.data(),bytes.size());output.close();assert(output);}
    auto surface=scene.mesh3D(scene.mesh);const std::string previousPath=surface.texturePath;
    surface.texturePath=blocked.u8string();rejected=false;
    try {host.draw(canvas);} catch(const std::runtime_error& e) {rejected=std::string(e.what()).find("memory budget")!=std::string::npos;}
    assert(rejected && scene.texture3DMemoryUsage()==initialUsage+3);
    surface.texturePath=previousPath;host.draw(canvas);assert(glGetError()==GL_NO_ERROR);
    write("BMbad");int failures=scene.failures;
    const auto bad=root/"bad.bmp";fs::copy_file(file,bad);
    scene.preloadTexture3DAsync(bad.u8string(),"onLoaded","onError",1000,-1);
    until([&]{return scene.failures==failures+1;});assert(scene.error.find("header")!=std::string::npos);
    const auto cancelled=root/"cancelled.bmp";write(bytes);fs::copy_file(file,cancelled);
    int task=scene.preloadTexture3DAsync(cancelled.u8string(),"onLoaded","onError",1000,-1);
    assert(scene.cancelAsyncTask(task));host.tasks.poll();assert(scene.error=="Task cancelled");
    scene.preloadTexture3DAsync(cancelled.u8string(),"onLoaded","onError",1000,0);host.tasks.poll();assert(scene.error=="Task deadline exceeded");
    int successes=scene.successes;
    scene.preloadTexture3DAsync(cancelled.u8string(),"onLoaded","onError",1000,-1);
    host.shutdown();host.tasks.poll();assert(scene.successes==successes && glGetError()==GL_NO_ERROR);
    assert(scene.texture3DMemoryUsage()==0 && !scene.setTexture3DMemoryBudget(1000));
    std::cout<<"PASS: Zenith async texture decode/upload, GPU pixels/state/deletion, UTF-8 paths, shared draw cache, cached missing sources, failures and shutdown\n";
}
