#define main zenith_async_mesh_example_main
#include "../../build/async_mesh_loading.cpp"
#undef main
#include <cassert>

struct CheckedMeshScene : AsyncMeshSDKScene {
    std::thread::id owner=std::this_thread::get_id();
    void triggerCallback(std::string name,std::string value="") override {
        assert(std::this_thread::get_id()==owner);
        AsyncMeshSDKScene::triggerCallback(std::move(name),std::move(value));
    }
};

int main() {
    using namespace zenith;
    namespace fs=std::filesystem;
    auto& resources=resource::ResourceManager::getInstance();resources.clearAll();
    const auto root=fs::temp_directory_path()/("zenith_async_mesh_"+std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    assert(fs::create_directory(root));
    struct Cleanup {fs::path path;~Cleanup() {std::error_code e;fs::remove_all(path,e);}} cleanup{root};
    const std::string triangle="v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    auto write=[&](const fs::path& path,const std::string& data) {
        std::ofstream file(path,std::ios::binary);file<<data;file.close();assert(file);
    };
    CheckedMeshScene scene;SceneGame host(scene);host.init();
    assert(resources.memoryUsageByName("Mesh")==0 && resources.importedAssets().empty());
    auto until=[&](auto condition) {
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
        while(!condition() && std::chrono::steady_clock::now()<deadline) {host.tasks.poll();std::this_thread::yield();}
        assert(condition());
    };
    until([&]{return scene.successes==1;});assert(scene.loaded && scene.triangles==1);
    auto load=[&](const fs::path& path,int limit=1048576) {
        int successes=scene.successes;
        scene.loadMeshAsync(path.u8string(),"onLoaded","onError",limit,-1);
        until([&]{return scene.successes==successes+1;});assert(scene.loaded && scene.triangles==1);
        return resources.loadMesh(path.u8string());
    };
    const auto unicode=root/fs::u8path("mesh_\u03bb.obj");write(unicode,triangle);
    assert(resource::assetFileSizeBytes(unicode.u8string())==triangle.size());
    assert(resource::assetFileTimestamp(unicode.u8string())!=0);
    auto cached=load(unicode);assert(cached && cached->vertexCount==3 && cached->memoryBytes==3*sizeof(MeshVertex));
    assert(fs::remove(unicode));auto reused=load(unicode,1);assert(reused==cached);
    auto reject=[&](const fs::path& path,int limit,const std::string& message) {
        const auto usage=resources.memoryUsageByName("Mesh");const int failures=scene.failures;
        scene.loadMeshAsync(path.u8string(),"onLoaded","onError",limit,-1);
        until([&]{return scene.failures==failures+1;});assert(scene.error.find(message)!=std::string::npos);
        assert(resources.memoryUsageByName("Mesh")==usage && cached->triangleCount==1);
    };
    const auto bad=root/"bad.obj";write(bad,"v 0 0 0\nf 1 1 1\n");reject(bad,1000,"Degenerate");
    reject(root/"missing.obj",1000,"regular file");
    reject(root/"unsupported.fbx",1000,"OBJ only");
    const auto bounded=root/"bounded.obj";write(bounded,triangle);reject(bounded,1,"byte limit");
    reject(bounded,0,"file limit");
    const auto budget=root/"budget.obj";write(budget,triangle);
    assert(resources.setMemoryBudgetByName("Mesh",resources.memoryUsageByName("Mesh")));
    reject(budget,1000,"memory budget");
    assert(resources.setMemoryBudgetByName("Mesh",0));load(budget);
    const auto stale=root/"stale.obj";write(stale,triangle);
    int failures=scene.failures;const auto before=resources.memoryUsageByName("Mesh");
    scene.loadMeshAsync(stale.u8string(),"onLoaded","onError",1000,-1);
    assert(resources.reloadAsset(stale.u8string()));
    until([&]{return scene.failures==failures+1;});
    assert(scene.error.find("metadata changed")!=std::string::npos && resources.memoryUsageByName("Mesh")==before);
    assert(load(stale)->version==2);
    const auto cancelled=root/"cancelled.obj";write(cancelled,triangle);
    const auto usage=resources.memoryUsageByName("Mesh");failures=scene.failures;
    int id=scene.loadMeshAsync(cancelled.u8string(),"onLoaded","onError",1000,-1);
    assert(scene.cancelAsyncTask(id));host.tasks.poll();
    assert(scene.failures==failures+1 && scene.error=="Task cancelled");
    scene.loadMeshAsync(cancelled.u8string(),"onLoaded","onError",1000,0);host.tasks.poll();
    assert(scene.failures==failures+2 && scene.error=="Task deadline exceeded");
    int successes=scene.successes;
    scene.loadMeshAsync(cancelled.u8string(),"onLoaded","onError",1000,-1);
    host.shutdown();host.tasks.poll();assert(scene.successes==successes && resources.memoryUsageByName("Mesh")==usage);
    MeshData untouched=cached->geometry;std::istringstream input(triangle);
    TaskControl control;control.cancel();bool cancelledParse=false;
    try {parseObjMesh(input,"cancelled",untouched,scene.error,[control] {control.throwIfStopped();});}
    catch(const TaskCancelled&) {cancelledParse=true;}
    assert(cancelledParse && untouched.vertices.size()==cached->geometry.vertices.size());
    resources.clearAll();
    std::cout<<"PASS: Zenith async OBJ decode, owner-thread cache publication, UTF-8 paths, cache reuse, budgets, stale metadata, failures, cancellation/deadlines and shutdown\n";
}
