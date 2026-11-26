#include "zenith/game/zenith_resource.h"
#include "zenith/game/zenith_texture.h"
#include <cassert>
#include <chrono>

int main(int argc,char** argv) {
    using namespace zenith;
    MeshData mesh;
    std::string error;
    const std::string sample="examples/assets/city_car/car.obj";
    assert(loadObjMesh(sample,mesh,error) && mesh.hasTexcoords && mesh.vertices.size()>500);
    float minimum=100,maximum=-100;
    for(const auto& v:mesh.vertices) {
        assert(std::fabs(std::hypot(v.nx,v.ny,v.nz)-1)<0.001f);
        assert(v.u>=0 && v.u<=1 && v.v>=0 && v.v<=1);
        minimum=std::min(minimum,v.z);maximum=std::max(maximum,v.z);
    }
    assert(minimum<-2 && maximum>2);
    MeshData character;
    assert(loadObjMesh("examples/assets/city_character/courier.obj",character,error));
    assert(character.hasTexcoords && character.parts.size()==8);
    size_t covered=0;
    for(const auto& part:character.parts) {
        assert(!part.name.empty() && part.first==covered && part.count>0 && part.count%3==0);
        covered+=part.count;
    }
    assert(covered==character.vertices.size());
    const auto unique=std::to_string(std::chrono::steady_clock::now().time_since_epoch().count());
    const auto temp=std::filesystem::temp_directory_path()/("zenith_mesh_"+unique+".obj");
    auto write=[&](const std::string& value) {std::ofstream file(temp);file<<value;file.close();assert(file);};
    const std::string triangle="v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    write(triangle);assert(loadObjMesh(temp.string(),mesh,error) && !mesh.hasTexcoords && mesh.vertices.size()==3);
    const auto old=mesh.vertices;
    for(const auto& bad : {"f 0 2 3\n","f 1 2 99\n","f 1 2\n","f 1 1 2\n","f 1/99 2/99 3/99\n","v nan 0 0\n","curv 1 2 3\n"}) {
        write("v 0 0 0\nv 1 0 0\nv 0 1 0\n"+std::string(bad));
        assert(!loadObjMesh(temp.string(),mesh,error) && !error.empty());
        assert(mesh.vertices.size()==old.size());
    }
    write("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4 -3 -2 -1\n");
    assert(loadObjMesh(temp.string(),mesh,error) && mesh.vertices.size()==6);
    write("v 0 0 0\nv 2 0 0\nv .5 .5 0\nv 0 2 0\nf 1 2 3 4\n");
    assert(!loadObjMesh(temp.string(),mesh,error));
    write("v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nvn 0 0 2\nf -3/-3/1 -2/-2/1 -1/-1/1\n");
    assert(loadObjMesh(temp.string(),mesh,error) && mesh.hasTexcoords && mesh.vertices[0].nz==1);
    auto& resources=resource::ResourceManager::getInstance();
    write(triangle);
    auto cached=resources.loadMesh(temp.string());
    assert(cached && cached->triangleCount==1 && cached->memoryBytes==3*sizeof(MeshVertex));
    write("v 0 0 0\nf 1 1 1\n");
    assert(!resources.reloadAsset(temp.string()) && cached->triangleCount==1);
    write("v 0 0 0\nv 2 0 0\nv 0 2 0\nf 1 2 3\n");
    assert(resources.reloadAsset(temp.string()) && cached->geometry.vertices[1].x==2);
    std::filesystem::remove(temp);
    assert(!loadObjMesh(temp.string(),mesh,error));
    assert(!resources.loadMesh(temp.string()+"_missing.obj"));
    auto texture=TextureManager::loadBMP(temp.string()+".bmp",error);
    assert(!texture.id && !error.empty());
    const auto bmp=std::filesystem::temp_directory_path()/("zenith_bmp_"+unique+".bmp");
    {std::ofstream file(bmp,std::ios::binary);file<<"BMbad";}
    assert(!TextureManager::loadBMP(bmp.string(),error).id && !error.empty());
    std::filesystem::remove(bmp);
    std::cout<<"PASS: car geometry/UVs/normals, OBJ indices/quads/errors, cache/reload preservation, missing/corrupt texture errors\n";
    if(argc>1 && std::string(argv[1])=="--gpu") {
        NativeWindow window;
        assert(window.initialize() && wglGetCurrentContext());
        std::vector<unsigned char> bytes(78,0);
        auto put=[&](int offset,uint32_t value) {for(int i=0;i<4;++i) bytes[offset+i]=static_cast<unsigned char>(value>>(8*i));};
        bytes[0]='B';bytes[1]='M';put(2,78);put(10,54);put(14,40);put(18,3);put(22,2);bytes[26]=1;bytes[28]=24;
        const unsigned char rows[]={0,0,255, 0,255,0, 255,0,0, 0,0,0,
                                    255,255,255, 0,0,0, 0,255,255, 0,0,0};
        std::copy(std::begin(rows),std::end(rows),bytes.begin()+54);
        const std::vector<unsigned char> expected{255,0,0, 0,255,0, 0,0,255, 255,255,255, 0,0,0, 255,255,0};
        for(bool topDown : {false,true}) {
            if(topDown) {put(22,0xfffffffeu);for(int i=0;i<12;++i) std::swap(bytes[54+i],bytes[66+i]);}
            {std::ofstream file(bmp,std::ios::binary);file.write(reinterpret_cast<char*>(bytes.data()),bytes.size());assert(file);}
            glPixelStorei(GL_UNPACK_ALIGNMENT,8);
            auto image=TextureManager::loadBMP(bmp.string(),error);
            assert(image.id && image.width==3 && image.height==2);
            GLint unpack=0,binding=0;
            glGetIntegerv(GL_UNPACK_ALIGNMENT,&unpack);glGetIntegerv(GL_TEXTURE_BINDING_2D,&binding);
            assert(unpack==8 && binding==0);
            glBindTexture(GL_TEXTURE_2D,image.id);glPixelStorei(GL_PACK_ALIGNMENT,1);
            std::vector<unsigned char> actual(18);
            glGetTexImage(GL_TEXTURE_2D,0,GL_RGB,GL_UNSIGNED_BYTE,actual.data());
            assert(actual==expected && glGetError()==GL_NO_ERROR);
            glBindTexture(GL_TEXTURE_2D,0);glDeleteTextures(1,&image.id);
        }
        bytes.resize(60);
        {std::ofstream file(bmp,std::ios::binary);file.write(reinterpret_cast<char*>(bytes.data()),bytes.size());}
        assert(!TextureManager::loadBMP(bmp.string(),error).id && error.find("Truncated")!=std::string::npos);
        std::filesystem::remove(bmp);
        std::cout<<"PASS: BMP top-down/bottom-up orientation, padded rows, upload state restoration, truncated pixels\n";
    }
}
