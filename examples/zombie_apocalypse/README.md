# 🧟 Call of Duty: Zombies — 3D First-Person Shooter (Zenith Engine)

A full-fledged, high-performance **3D First-Person Shooter (FPS) Zombie Survival Game** built on the **Zenith Engine**, heavily inspired by classic *Call of Duty: World at War / Black Ops Zombies* (Nacht der Untoten, Kino der Toten, Der Riese).

---

## 🎮 Key Gameplay Features

### 1. True First-Person Perspective & Gunplay
- **3D Weapon Viewmodels**: Fully rendered weapons held in hands right on screen in FPS view.
- **Aim Down Sights (ADS)**: Hold **Right Mouse Button** to zoom FOV from 60° to 44° and look directly through authentic iron sights.
- **Weapon Recoil & Kickback**: Realistic barrel rise, muzzle flash lighting, and weapon bobbing while walking/sprinting.
- **Dynamic Crosshair & Hitmarkers**:
  - Expanding hipfire crosshair that tightens when aiming or stopping.
  - **White Hitmarker ("X")** on body hit with crisp audio tick.
  - **Red Hitmarker ("X")** on critical **HEADSHOT** or lethal kill with deep crunch sound!

### 2. Weapons Arsenal & Pack-a-Punch Upgrades
| Weapon | Type | Mag / Reserve | Damage (Body/Head) | Pack-a-Punch Upgrade ($5000) |
| :--- | :--- | :--- | :--- | :--- |
| **Colt M1911** | Semi-Auto Pistol | 8 / 64 | 38 / 135 | **Mustang & Sally** (Full-Auto, Dual Explosive Micro-Missiles, 180/500 Dmg, 16/120 Mag) |
| **AK-47** | Assault Rifle | 30 / 180 | 60 / 195 | **Reznov's Wrath** (Laser Recoil, 135/420 Dmg, 60/360 Drum Mag, Blue Tracers) |
| **Navy Colt 1851** | Heavy Revolver | 6 / 48 | 160 / 450 | **The Calamity** (Instant Decapitation, 520/1450 Dmg, 12/96 Mag) |
| **Combat Knife** | Melee [V] | Infinite | 150 (Insta early) | Animated Slash Viewmodel, awards **+130 Points** |
| **Pipe Bomb** | Grenade [G] | 2 Grenades | 420 AoE | **Physical Bouncing Projectile** with blinking red fuse |

### 3. Authentic Call of Duty Zombies Systems
- **Pack-a-Punch Machine ($5000)**:
  - Located on the South bunker wall with glowing cyan plasma beam.
  - Transforms weapons into legendary Pack-a-Punched variants with custom stats, increased capacity, and neon tracers!
- **Vertical Movement & Stances**:
  - **Jump [Space]**: Realistic vertical momentum and jumping physics to vault over obstacles or escape corner traps.
  - **Crouch [C / Ctrl]**: Lowers view height for tactical cover and tightens weapon hipfire spread.
- **Window Barricade Defense**:
  - 4 perimeter archway windows with 5 wooden planks each.
  - Zombies spawn outside and claw through boards, tearing splinters off.
  - Hold **`[F]`** near broken windows to hammer planks back on (`+10 Points` per board with wooden mallet sound).
- **Visceral 3D Blood & Particles**:
  - Bullet impacts spray crimson 3D blood droplets with gravity that settle into ground pools.
  - Headshots trigger massive decapitation blood bursts.
  - Splintering wood particles when tearing or repairing boards.
  - Real-time 3D glowing bullet tracers from weapon barrel to impact point.
- **Camera Trauma & Screen Shake**:
  - Quadratic falloff camera shake when taking zombie hits or near grenade explosions.
  - Gun recoil with smooth recovery and mouse-look viewmodel sway.
- **Classic Chalk Tally Round Counter**:
  - Authentic CoD Zombies tally marks (`I`, `II`, `III`, `IIII`, `V`) transitioning to blood-red round text.
- **Round / Wave Progression**:
  - Blood-red chalk round counter (`ROUND 1`, `ROUND 2`...).
  - Round transition bell gong and intermission breather period.
  - Zombie horde count and health scale exponentially each round.
- **Special Dog Rounds (Every 5 Rounds)**:
  - *"FETCH ME THEIR SOULS!"*
  - Fast, leaping **Zombie Hellhounds** spawn in packs.
  - Round clear guarantees a **MAX AMMO** drop!
- **Miniboss Rounds (Round 7+)**:
  - Towering 2.5m **Necromorph Slasher Boss** spawns with top-screen Boss Health Bar.
- **Points & Cash Economy**:
  - Start with `$500`.
  - Bullet Hit: `+10 Points`
  - Body Kill: `+60 Points`
  - Headshot Kill: `+100 Points`
  - Knife Kill: `+130 Points`
- **Interactive Wall Buys & Mystery Box**:
  - **AK-47 Wall Chalk**: `[F]` to buy AK-47 (`$1200`) or refill ammo (`$600`).
  - **Revolver Wall Chalk**: `[F]` to buy Navy Colt (`$1000`) or refill ammo (`$500`).
  - **Mystery Box**: Glowing chest with golden light beam at center bunker. Press `[F]` (`$950`) to spin for a random weapon!
- **Perk-a-Cola Vending Machines**:
  - 🔴 **Juggernog** (`$2500`): Increases Max HP from 100 to **250 HP**!
  - 🟢 **Speed Cola** (`$3000`): Cuts reload times in half (50% faster reload)!
  - 🟡 **Double Tap Root Beer** (`$2000`): **+50% fire rate** and **+35% bullet damage**!
  - 🔵 **Stamin-Up** (`$1500`): **+30% sprint speed** and faster stamina recovery!
- **Classic Power-Up Drops (Spinning 3D Pickups)**:
  - 📦 **MAX AMMO**: Instantly refills all weapon reserve ammunition to maximum!
  - 💀 **INSTA-KILL**: Every bullet or knife slash is a 1-hit kill for 30 seconds!
  - ☢️ **NUKE**: Screen flashes blinding white, kills all active zombies, awards `+400 Points`!
  - ✖️ **DOUBLE POINTS**: 2x multiplier on all points earned for 30 seconds!
  - 🔨 **CARPENTER**: Automatically rebuilds all 4 window barricades, awards `+200 Points`!
- **Window Barricades & Repair**:
  - 4 wooden barricades where zombies spawn and rip planks off.
  - Stand near broken window and press `[F]` to hammer planks back on (`+10 Points` per board).
- **Procedural 44.1kHz Audio Synthesizer**:
  - Pure native WinMM sound generator — zero missing WAV errors!
  - Individual synthesized sounds for gunshots, reload clicks, hitmarker ticks, headshot thwips, knife whooshes, grenade explosions, zombie groans, round bells, mystery box fanfares, and perk chimes.
- **HUD & Visual Atmosphere**:
  - Abandoned military bunker arena with concrete floors, ceiling beams, and overhead lamps.
  - Blood splatter vignette that pulses when taking damage.
  - Classic health regeneration delay (heals to full after 4 seconds without damage).
  - Circular **Minimap Radar** on top left showing player orientation and red zombie blips.

---

## ⌨️ Controls & Keybindings

| Key | Action |
| :--- | :--- |
| **W, A, S, D** | Move Character (Forward, Strafe) |
| **Mouse Look** | Full 360° First-Person Camera |
| **Left Mouse Button** | Fire Weapon (Recoil + Tracers + Flash) |
| **Right Mouse Button** | Aim Down Sights (ADS Zoom) |
| **Space** | Jump |
| **C / Ctrl** | Crouch (Tightens spread, lowers view) |
| **R** | Reload Current Magazine |
| **1, 2, 3** or **Q** | Switch Weapon (Pistol / AK-47 / Revolver) |
| **V** | Knife Melee Attack (+130 Pts) with Viewmodel Animation |
| **G** | Throw Bouncing Pipe Bomb / Grenade (AoE) |
| **F** | Interact (Buy Wall Guns, Perks, Mystery Box, PaP, Rebuild Barricade) |
| **Shift** | Sprint |
| **P** | Pause / Release Mouse Cursor |
| **Escape** | Pause / Exit |
| **R (on Game Over)** | Restart Match |

Switching to another window pauses input and releases the cursor. Return to the game and click inside it, or press **P**, to resume mouse control.

---

## 🚀 How to Run

### Option 1: Run from the Repository Root
From the root of `zenith_lang`:
```bat
examples\zombie_apocalypse\run_zombie_apocalypse.bat
```

### Option 2: Run directly from `examples/zombie_apocalypse`
```bat
cd examples\zombie_apocalypse
run_zombie_apocalypse.bat
```

### Option 3: Zenith Language Verification
```bat
zenith.exe examples/zombie_apocalypse/main.zen
```

---

## 📁 Project Architecture & Files

- `zombie_apocalypse_game.cpp`: High-performance 3D FPS game engine source code with OpenGL, Win32 windowing, WinMM audio synth, and complete Call of Duty Zombies gameplay loop.
- `run_zombie_apocalypse.bat`: Quick compile and launch script for Windows.
- `convert_models.py`: glTF 2.0 binary (`.glb`) to normalized Zenith `.obj` and `.bmp` converter with degenerate triangle filtering and UV normalization.
- `main.zen`: Zenith-language entry point and survival wave simulation.
- `survivor.zen`: Survivor player state, weapons loadout, and perk systems in Zenith language.
- `zombie_swarm.zen`: Wave spawner, flocking AI, and barricade systems in Zenith language.
- `model/`:
  - `weapon_ak47.obj` & `weapon_ak47.bmp`: 3D AK-47 assault rifle viewmodel.
  - `weapon_colt1911.obj` & `weapon_colt1911.bmp`: 3D Colt M1911 starter pistol viewmodel.
  - `weapon_revolver.obj` & `weapon_revolver.bmp`: 3D Navy Colt heavy revolver viewmodel.
  - `zombie_walker.obj` & `zombie_walker.bmp`: 3D Humanoid zombie model.
  - `zombie_dog.obj` & `zombie_dog.bmp`: 3D Hellhound zombie dog model.
  - `zombie_boss.obj` & `zombie_boss.bmp`: 3D Necromorph Slasher boss model.
