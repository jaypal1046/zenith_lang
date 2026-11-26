#include "zenith/game/zenith_texture.h"
#include "zenith/game/zenith_async_tasks.h"
#include <cassert>
#include <sstream>

int main() {
    using namespace zenith;
    std::string bytes(78,'\0');
    auto put=[&](int offset,uint32_t value) {for(int i=0;i<4;++i) bytes[offset+i]=static_cast<char>(value>>(8*i));};
    bytes[0]='B';bytes[1]='M';put(2,78);put(10,54);put(14,40);put(18,3);put(22,2);bytes[26]=1;bytes[28]=24;
    const unsigned char rows[]={0,0,255,0,255,0,255,0,0,0,0,0,255,255,255,0,0,0,0,255,255,0,0,0};
    std::copy(std::begin(rows),std::end(rows),bytes.begin()+54);
    const std::vector<unsigned char> expected{255,0,0,0,255,0,0,0,255,255,255,255,0,0,0,255,255,0};
    std::string error;
    DecodedBMP decoded;
    std::thread worker([&] {
        assert(!wglGetCurrentContext());
        std::istringstream input(bytes);decoded=TextureManager::decodeBMP(input,"fixture",error);
    });worker.join();
    assert(decoded.width==3 && decoded.height==2 && decoded.pixels==expected && error.empty());
    put(22,0xfffffffeu);for(int i=0;i<12;++i) std::swap(bytes[54+i],bytes[66+i]);
    std::istringstream topDown(bytes);decoded=TextureManager::decodeBMP(topDown,"fixture",error);
    assert(decoded.pixels==expected);
    auto reject=[&](const std::string& input) {
        std::istringstream stream(input);auto image=TextureManager::decodeBMP(stream,"bad",error);
        assert(!image.width && !error.empty());
    };
    reject("BMbad");reject(bytes.substr(0,60));
    put(18,4097);reject(bytes);put(18,3);bytes[28]=32;reject(bytes);bytes[28]=24;
    put(10,1000);reject(bytes);put(10,54);
    TaskControl control;int checks=0;bool cancelled=false;
    std::istringstream stream(bytes);
    try {TextureManager::decodeBMP(stream,"cancelled",error,[&] {if(++checks==3) control.cancel();control.throwIfStopped();});}
    catch(const TaskCancelled&) {cancelled=true;}assert(cancelled);
    assert(!TextureManager::uploadBMP({},"invalid",error).id && error.find("Invalid decoded")!=std::string::npos);
    assert(!TextureManager::uploadBMP(decoded,"no-context",error).id && error.find("context")!=std::string::npos);
    std::cout<<"PASS: worker-only BMP decode, orientation/padding, invalid/truncated inputs, cancellation and guarded GPU upload\n";
}
