#define main zenith_async_file_example_main
#include "../../build/async_file_loading.cpp"
#undef main
#include <cassert>

struct CheckedFileScene : AsyncFileSDKScene {
    std::thread::id owner=std::this_thread::get_id();
    void triggerCallback(std::string name,std::string value="") override {
        assert(std::this_thread::get_id()==owner);
        AsyncFileSDKScene::triggerCallback(std::move(name),std::move(value));
    }
};

int main() {
    using namespace zenith;
    namespace fs=std::filesystem;
    const auto root=fs::temp_directory_path()/("zenith_async_file_"+std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    assert(fs::create_directory(root));
    struct Cleanup {fs::path path;~Cleanup() {std::error_code error;fs::remove_all(path,error);}} cleanup{root};
    const auto file=root/"data.txt";
    auto write=[&](const std::string& contents) {
        std::ofstream output(file,std::ios::binary|std::ios::trunc);
        output.write(contents.data(),static_cast<std::streamsize>(contents.size()));output.close();assert(output);
    };
    CheckedFileScene scene;SceneGame host(scene);host.init();
    auto until=[&](auto condition) {
        const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(3);
        while(!condition() && std::chrono::steady_clock::now()<deadline) {host.tasks.poll();std::this_thread::yield();}
        assert(condition());
    };
    until([&]{return scene.reads==1;});
    assert(scene.contents.find("Zenith asynchronous file loading.")!=std::string::npos);
    auto load=[&](const std::string& contents,int limit) {
        write(contents);const int reads=scene.reads;
        scene.readFileAsync(file.string(),"onLoaded","onError",limit,-1);
        until([&]{return scene.reads==reads+1;});assert(scene.contents==contents);
    };
    load("",1);
    load(std::string("a\0b\r\n",5),5);
    load(std::string(131073,'x'),131073);
    const auto unicode=root/fs::u8path("unicode_\u03bb.txt");
    assert(fs::copy_file(file,unicode));
    const int beforeUnicode=scene.reads;
    scene.readFileAsync(unicode.u8string(),"onLoaded","onError",200000,-1);
    until([&]{return scene.reads==beforeUnicode+1;});assert(scene.contents==std::string(131073,'x'));
    auto reject=[&](const std::string& path,int limit,const std::string& message) {
        const int failures=scene.failures;
        scene.readFileAsync(path,"onLoaded","onError",limit,-1);
        until([&]{return scene.failures==failures+1;});assert(scene.error.find(message)!=std::string::npos);
    };
    reject(file.string(),131072,"exceeds byte limit");
    reject((root/"missing").string(),10,"regular file");
    reject(root.string(),10,"regular file");
    reject("",10,"Invalid file path");
    reject(file.string()+std::string(1,'\0')+"suffix",10,"Invalid file path");
    reject(file.string(),0,"File limit");
    reject(file.string(),32*1024*1024+1,"File limit");
    int failures=scene.failures;
    int id=scene.readFileAsync(file.string(),"onLoaded","onError",200000,-1);
    assert(scene.cancelAsyncTask(id));host.tasks.poll();
    assert(scene.failures==failures+1 && scene.error=="Task cancelled");
    scene.readFileAsync(file.string(),"onLoaded","onError",200000,0);host.tasks.poll();
    assert(scene.failures==failures+2 && scene.error=="Task deadline exceeded");
    const int reads=scene.reads;
    scene.readFileAsync(file.string(),"onLoaded","onError",200000,-1);
    host.shutdown();host.tasks.poll();assert(scene.reads==reads && scene.failures==failures+2);
    std::cout<<"PASS: Zenith async file loading, empty/binary/chunked/exact-limit reads, bounds/path errors, cancellation, deadlines, callback ownership and cleanup\n";
}
