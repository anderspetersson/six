# Six — Game Design Document (Draft v0.1)

*Working title: **Six** (after the S6). Alternatives: "Net Watch", "Signal Order".*

## 1. Overview

**Six** is a systems-driven management/simulation game built in Bevy. You are the **S6 (signal officer) of a mechanized battalion**. Your job: keep the battalion talking, tracking, and seeing. The game begins with a single service — voice radio — and, as the battalion's operations grow, HQ demands more: data links, video feeds, secure networks, jam-resistant comms. Each new service is a new contract with new bandwidth, latency, and resilience requirements, and the communication network you build must serve all of them at once.

**Fantasy:** you're not the one shooting; you're the one making sure everyone else can coordinate. Every failure downstream (a strike called off, a unit going dark) traces back to your network.

**Setting:** the map is the **NATO eastern flank** — a stylized eastern NATO frontier (Polish / Baltic side), not a generic flat field. NATO territory lies west of a marked front line; hostile forces lie east of it, and enemy waves enter from the east, moving west toward the squads. HQ sits on the west (NATO) side.

**Art style:** low-poly, flat-shaded, blocky city-builder aesthetic (reference: angled top-down camera, sage/khaki/sand pastel palette, untextured geometry, dense information HUD) — applied to a stylized battlefield instead of a city.

### Pillars
1. **The network is the game.** Everything fun comes from topology, capacity, and failure — not from controlling units.
2. **Readable systems.** Signal quality, interference, and demand must be visible at a glance on the world and in the HUD.
3. **Escalating complexity, constant clarity.** New services add layers, but the UI never hides *why* something broke.

---

## 2. Tech

| Area | Choice | Notes |
|---|---|---|
| Engine | **Bevy** (current stable, ECS-based) | Rust; all game logic as systems over ECS. |
| Simulation | **Deterministic fixed tick**, pausable, optionally sped up | The "tick" readout in the reference HUD becomes a real feature: deterministic ticks enable replays, undo of placements, and later async multiplayer. Network sim is a pure function of (topology, spectrum assignment, environment, events). |
| Network model | **Graph in ECS**: entities = nodes (radios, relays, antennas, servers), components carry links (edges) with bandwidth/latency/integrity; a `SignalSim` system propagates per-service demands through the graph each tick | Terrain path-loss computed from a heightmap into a precomputed cost grid; jamming is a volumetric "degradation field" added to the grid. |
| Rendering | `bevy_pbr`, roughness 1.0, flat shading, no textures, per-biome pastel palettes | Low-poly blocky meshes; comms overlay rendered as emissive node/link geometry + arc lines above the world. Outline pass (`bevy_mod_outline` or custom) for selection. Angled top-down camera (perspective, ~55°), pan/zoom; optional "plan view" toggle matching the reference screenshot. |
| UI | `bevy_ui` for the game HUD; `bevy_egui` for debug overlays and the dev tooling panel | HUD mirrors the reference: top bar (budget, tick, clock), right-side scrolling service/contract list, bottom tool palette. |
| Physics | None required for v1 | Rapier only if we later add physical projectiles/EMP effects; the signal sim is graph-based, not raycast. |
| Assets | `bevy_asset` + hot reload | Meshes authored in Blender, exported glTF; palettes as materials. |
| Tooling | `bevy-inspector-egui`, custom "net analyser" debug view | Needed because the sim's failures must be diagnosable by the dev, let alone the player. |

---

## 3. Gameplay Loop

The same escalation runs one level down: a squad makes first contact with no way to share it, and the only way to build better communications is to survive contact and spend what you earn on it.

<!---
-1: Friendly units observe an attacking enemy.
-2: Friendly units cant communicate so when one unit see the enemy it can not tell other friendly units about it.
-3: Friendly units can either shout, run to the other friendly units or engage the enemy by themself.
-4: If friendly units survive, they earn XP
-5: XP can be used to research better communications
-6: When a tech is researched a unit can be equiped with the tech, gaining other ways to communicate.
-7: After a cooldown the enemy attacks again and is leveling up, some level they gains EW abilities.
-->

```mermaid
graph TD
    A["Enemy attacks: a friendly unit observes the attacker"]
    A --> B["No comms: the spotter cannot tell the other friendly units"]
    B --> C{"How to respond?"}
    C -- "Shout" --> D["Warn only units within voice range"]
    C -- "Run" --> E["Carry the warning on foot to the other units"]
    C -- "Engage" --> F["Fight the enemy alone"]
    D --> G{"Survive?"}
    E --> G
    F --> G
    G -- "no" --> H["Unit lost"]
    G -- "yes" --> I["Earn XP"]
    I --> J["Spend XP to research better communications"]
    J --> K["Equip a unit with the new tech: new ways to communicate"]
    K --> L["Cooldown: the enemy attacks again, leveled up"]
    H --> L
    L --> M{"Enemy level threshold?"}
    M -- "reached" --> N["Enemy gains EW abilities: jamming and degradation"]
    M -- "not yet" --> A
    N --> A
```

### The map — NATO eastern flank (issue #3)

The map is a recognizable eastern flank, rendered in the same low-poly style (§5):

- **Orientation:** east is +X, north is -Z (the camera sits south, looking north). The front line runs north-south at `x = 18` (`FRONT_LINE_X` in `world.rs`); NATO territory is west of it, hostile territory east. The ground is split at the line — sage NATO ground west, darker hostile ground east — and the line itself is marked with an amber line and posts.
- **Geography:** the **Baltic Sea** occupies the north-west, and the **Vistula** runs north-south through the map (both drawn as raised blue planes). Patchwork fields, hedgerows, trees, and supply roads fill the rest.
- **Named places** come from the streamed background map itself (Warsaw, Gdansk by the Baltic Sea, Poznan, Wroclaw, …); there are no `MapFeature` markers or HUD place list — the tactical overlay only draws the front line, HQ, units and decorations as icons (issue #12).
- **Gameplay consequence:** HQ and all squad starting positions are west of the front line, and every enemy wave spawns in a column down the east edge, moving west — the mission is literally defending the flank: hold west of the line and keep at least one squad alive.

### Moment-to-moment (seconds–minutes)
The escalation loop's atomic cycle, replayed every encounter: a friendly unit makes first contact with the attacker, and with no comms the spotter cannot share what it saw. You choose how the warning travels — **shout** (only units within voice range hear it), **run** (carry the warning on foot to the other units), or **engage** the enemy alone. Then it survives, and surviving earns XP to spend on better communications.

Feedback is immediate and legible: voice range and link quality are visible on the world overlay, and the unit that just survived is clearly the one that earned the XP.

### Mission loop (15–30 min)
A mission is a sequence of these cycles under one escalation rule: after a **cooldown**, the enemy attacks again, leveled up — and at a level threshold it gains **EW abilities** (jamming and degradation fields). XP from the wave's survivors is spent during the fight or between waves on the **research tree** (§7), then the researched tech is **equipped onto units**, which is what grants them new ways to communicate — the only way to widen the net against a smarter enemy.

Mission outcome follows the survival rule: friendly units surviving the enemy wave is success; losing all friendly units fails the operation. The after-action review shows which unit was lost, which contact went unshared, and which research was affordable at the time.

### Campaign loop (hours)
The same loop runs one level up. Each mission's survivors and earned XP build the battalion's communications; the campaign is the sequence of escalating enemy waves, research spend, and equipping that keeps the net one step ahead of the enemy's EW. Campaign success earns budget and reputation, and HQ **unlocks new service contracts** (the progression spine):

| Phase | Services demanded | New pressure |
|---|---|---|
| 1. Training | Voice only — simple radio nets | Distance, terrain, dead spots |
| 2. First contact | Voice + digital messages, blue-force tracking (BFT) | Latency matters now; moving units |
| 3. Combined arms | + Video (UAV feeds), file transfer | Bandwidth contention; LOS planning |
| 4. Contested spectrum | + Frequency hopping, anti-jam, redundant routes | Enemy EW, spectrum allocation puzzles |
| 5. Networked brigade | + Secure nets, QoS policy, cyber hardening | Everything at once; prioritize or lose |

Between missions: spend earned XP on the research tree (§7), equip researched tech onto units, and review the after-action report — which unit was lost, which contact went unshared, which research was affordable at the time. Teaching, not just scoring.

### Fail & win states
- **Mission:** Friendly units survive a enemy wave → success tier. All friendly units dies → operation fails.
- **Campaign:** no hard fail; poor performance constrains budget and delays unlocks, creating a soft difficulty spiral the player can climb out of.

---

## 4. Core Systems (design sketches)

- **Signal propagation:** path loss over a cost grid (terrain + buildings); each link computes SNR → integrity → whether a service class can ride it. Voice tolerates low integrity; video does not. This single rule generates most of the game's decisions.
- **Spectrum:** finite frequency channels per area; assigning the same channel to neighbors causes interference. A light puzzle layer on top of the sim.
- **Demand:** every unit and HQ node generates traffic per its role (voice calls, position reports, video streams). Demand is the load the network must carry — it grows with mission phase.
- **Threats:** jamming volumes (degrade a region), kinetic losses (nodes die), weather (attenuation), and *friendly* friction (allied units competing for spectrum) — the last keeps it from being purely adversarial.
- **QoS policy:** player-set priorities per service; when capacity is short, the network sheds what you didn't protect. Makes triage an active design choice.

---

## 5. Art Direction

From the reference image: **low-poly, blocky, flat-shaded, muted natural palette** (sage greens, khaki, sand, slate), simple extruded geometry with no textures, angled top-down camera, and a dense, dark, information-first HUD with small monospace-ish labels and scrolling lists.

Applied here:
- **World:** the NATO eastern-flank map — the streamed topo background shows the real geography (Baltic Sea, Vistula, cities, vegetation), and the front line is marked with an amber line and posts. Readable silhouette over realism.
- **Units:** flat **NATO APP-6(E) Version 2** map symbols (mechanized infantry, mortar, field artillery, Signal Battalion HQ, hostile infantry, hostile EW) generated via `milsymbol` and rasterized to RGBA textures on ground-anchored planes — kept north-up and unlit for legibility (issue #14). Non-military 2D decorations (trees, hedgerows) are removed since the Esri World Topo Map provides terrain detail.
- **The network overlay is the visual centerpiece:** emissive nodes, arcing link lines colored by quality (green/amber/red), thickness by capacity, pulse animations for active traffic. Jammers render as pulsing dark-red cones.
- **UI:** dark panels over the 3D world, right-side scrolling contract list (directly analogous to the reference's campaign list), top bar with tick/clock/budget, bottom tool palette.

---

## 6. Milestones

| # | Scope | Exit criterion |
|---|---|---|
| M0 — Prototype | NATO eastern-flank map (front line, HQ west, enemy entry from the east), 2–3 squads, no enemy AI. |
| M1 — Prototype | 1 mission, 2-3 squads, one enemy AI, full HUD + overlay |  |
| M2 — Research tree | 1 mission, research tree, XP earned, procurement |
| M3 — Evolved enemy | The enemy gets harder and harder to beat, gains EW abilities |

---

## 7. Research tree

### 7.1 Communications

Research is **global**: buying a node raises the level for the whole battalion at once; there is no per-unit equipping UI. Effects:

| Level | VHF | UHF | HF | Satcom | LTE |
|---|---|---|---|---|---|
| 1 | Old VHF | Old UHF | Old HF | GEO | 3G |
| 2 | New VHF | New UHF | New HF | LEO | 3.5G |
| 3 | New VHF with relay | Mesh UHF | HF with ALE | Star LEO  | 4G |

- **VHF** — comms range: +4 per level (base 18). Wider range = squads can share sensor contacts farther apart.
- **LTE** — comms range: **+6 per level**. LTE is a data link, so it widens the same link range that gates sensor sharing more than VHF does. **LTE does not raise squad HP** (issue #6 removed the old HP bonus — HP is fixed at 10).
- **EW Sensors** — sensor range: **+6 per level** (6 / 12 / 18). The only branch that is not a comms range: it widens the sensor range in which an enemy emitter can be detected by a squad's own sensor (see the SIGINT view below).
- **UHF** — squad speed: +1.2 per level.
- **HF** — jam resistance (Lv2: immune).
- **Satcom** — attack range +1.2 and damage +1 per level.

**Sensor sharing** (issue #6): a squad engages an enemy directly if the enemy is within its own attack range. Otherwise, if another squad *spots* the enemy (within attack range) **and** is within **comms range** (`link_range`, widened by VHF/LTE), the contact is shared and the squad may engage it — dealing +1 damage. Sensor sharing is gated by **comms range only — not BFT**. BFT (Services Lv2) is about *friendly* positions (blue-force tracking), not enemy contacts; see issue #8 for the deferred BFT implementation.

**Indirect fire — Mortar & Artillery (issue #13):** alongside the three mechanized infantry squads, the player commands a **Mortar** section (long range 28, high damage +3 over infantry) and a **Field Artillery** platoon (very long range 55, very high damage +6 over infantry). Neither unit has sensors: they cannot spot enemies, detect emitters in SIGINT, or share contacts. To fire, an artillery or mortar unit must be within comms range (`link_range`, widened by VHF/LTE) of a live sensor-capable unit (infantry) that has sensor/spot range to the enemy, and the enemy must be inside the weapon's own range.

**SIGINT view (issue #1):** once EW Sensors is researched, pressing `V` (or the SIGINT button in the top bar) pulls up a SIGINT view: an emitter list — bearing, range, signal strength and frequency for every enemy emitter within sensor range — with a spectrum strip, and purple fan lines drawn from each detecting squad to its emitters on the world. A squad whose own sensor detects an enemy may engage it even beyond its weapon range.

### 7.2 Services

| Level | Service | Effect |
|---|---|---|
| 1 | Voice | Baseline |
| 2 | BFT | Blue-force tracking — friendly positions shared (not yet implemented; tracked in issue #8) |
| 3 | Plans / Orders | +1 attack range |
| 4 | Digital Fires | +1 damage, faster fire |
| 5 | Digital ISR | +1 damage, +1 speed |


---

## 7. Open Questions (need your call)

1. **Time model:** fully real-time, or tick-based and pausable (my recommendation — fits Bevy's ECS and the reference's "tick" HUD, and makes the sim teachable)?
2. **Camera:** fixed angled top-down like the reference, or free-rotating?
3. **Combat presence:** do enemy units visibly move and threaten nodes, or is combat purely abstracted (off-screen attrition events)?
4. **Scale of abstraction:** battalion-level only (nodes and staff sections), or do we see companies/platoons as traffic sources on the map?
5. **Tone:** grounded-modern or slightly stylized/fictional faction?
