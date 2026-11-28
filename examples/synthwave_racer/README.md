# Synthwave Racer

Synthwave Racer is a small desktop driving sample. The 3D scene renders a neon road, a chase camera, and a car assembled from box meshes. The HUD shows the current speed and boost charge.

Open this folder in Zenith Studio and press **F5**. Click the Game viewport to focus it.

| Key | Control |
| --- | --- |
| W | Accelerate |
| S | Brake |
| A / D | Steer |
| Space while accelerating | Boost while charge is available |

To run from PowerShell at the SDK root:

```powershell
Set-Location examples/synthwave_racer
..\..\zenith.exe run
```

[main.zen](main.zen) creates the scene and handles input and rendering. [neon_car.zen](neon_car.zen) updates speed and boost. [synth_grid_track.zen](synth_grid_track.zen) scrolls the lane markers.
