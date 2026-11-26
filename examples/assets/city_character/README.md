# Segmented courier character

Original Zenith sample asset, covered by the repository license. No third-party downloads.

`courier.obj` contains eight named, UV-mapped parts: torso, head, upper arm, forearm, upper leg, lower leg, foot, and weapon. Parts use local joint origins and are assembled into a humanoid in the city demo. `courier.bmp` supplies a single clothing/skin/detail atlas.

Rebuild assets with `py examples/assets/city_character/build_asset.py`; gameplay loads the checked-in files directly.

`zenith_locomotion3d.h` provides a reusable distance-driven pose controller with idle, walk, run, airborne, driving, and aiming states. Transitions blend over time. Actual horizontal displacement drives the gait, so holding movement against a wall does not keep the legs walking. Entering a car disables the gait; leaving returns to on-foot states. The same OBJ geometry and texture are shared by the player and guards.

This is rigid-joint animation of imported parts. It does not import animation clips, bone weights, or smoothly skinned meshes. glTF animation/skinning remains a later milestone.

## Checks

```bat
g++ -std=c++17 -O1 -Iinclude tests/runtime/test_locomotion_3d.cpp -o tests/runtime/test_locomotion_3d.exe
tests\runtime\test_locomotion_3d.exe
examples\game_sdk\run_city_demo.bat --self-test
examples\game_sdk\run_city_demo.bat --render-test
```

The pose tests cover transitions, opposing limbs, stopping, airborne and vehicle states, aiming, invalid values, and frame-rate independence. The city render check verifies visible, distinct idle/walk/run poses from the imported body parts.
