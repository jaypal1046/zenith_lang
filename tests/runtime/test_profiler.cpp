#include "zenith/game/zenith_profiler.h"
#include <cassert>
#include <thread>
#include <type_traits>

int main() {
    using namespace zenith;
    static_assert(!std::is_copy_constructible_v<ProfileScope>);
    Profiler::reset();
    assert(Profiler::getAverageTimeMs("missing")==0);
    Profiler::beginSection("nested");
    Profiler::beginSection("nested");
    Profiler::endSection("nested");
    Profiler::endSection("nested");
    double average=Profiler::getAverageTimeMs("nested");
    Profiler::endSection("nested");
    assert(Profiler::getAverageTimeMs("nested")==average);
    auto work=[] {for(int i=0;i<1000;++i) {ProfileScope scope("shared");}};
    std::thread first(work),second(work);first.join();second.join();
    assert(Profiler::getAverageTimeMs("shared")>=0);
    Profiler::reset();assert(Profiler::getAverageTimeMs("shared")==0);
}
