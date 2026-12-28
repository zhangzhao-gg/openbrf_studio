<h1 align="center"><img src="../icon.svg" width="38" alt="" align="absmiddle"> OpenBRF Studio</h1>

<p align="center">
  <strong>OpenBRF, rebuilt for modders and agents</strong><br>
  Browse a mod's meshes and textures, try gear on troops and move assets between mods without launching Mount &amp; Blade: Warband.<br>
  The same program is a CLI and an MCP server, so an agent can query and edit too.
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/en/#download"><img src="badges/preview.svg" alt="Preview v0.3.2"></a>
  <a href="https://openbrfstudio.okethan.com/en/#download"><img src="badges/desktop.svg" alt="Windows, macOS, Linux"></a>
  <a href="#build-from-source"><img src="badges/stack.svg" alt="Rust, nsh, wgpu"></a>
  <a href="https://openbrfstudio.okethan.com/en/SKILL.md"><img src="badges/agent.svg" alt="Agent Skill and JSON CLI"></a>
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/en/">Home</a> ·
  <a href="#downloads"><strong>Download</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/en/#agent"><strong>Agent Skill</strong></a> ·
  <a href="../README.md">中文</a>
</p>

[![Two troops from Ishin no Arashi in the same camera view, with a loadout inspector and a shared animation timeline.](images/troops.webp)](images/troops.webp)

<p align="center"><sub>Two troops from the Ishin no Arashi mod, shown with the Chinese interface.</sub></p>

## Features

| Feature | What it does |
| --- | --- |
| **Troops and gear** | Try on a troop's inventory, swap items, compare two troops and scrub the timeline to spot clipping |
| **Meshes and textures** | Inspect BRF meshes, LODs, materials and DDS files, or trace a texture back to the materials, items and troops that use it |
| **Transfer between mods** | Copy gear or actions along with their parts, LODs, materials, textures and animations, with their item and troop definitions if you want, or share them as a content pack |
| **3D tool round trips** | Export skinned meshes and animations as SMD, edit them in Blender or 3ds Max and import them back |
| **Rigged models** | Import GLB, glTF, FBX or SMD with their skeleton, see bones, weights and hit capsules in the view, cut actions on the timeline and import the model again later. Split tanks and catapults into scene props |
| **Resource checks** | Find missing materials and textures, damaged archives and helmets that would be misplaced in game |
| **Safe edits** | Preview each change, back up on confirmation and undo later. Base game files stay read-only |

## Downloads

| OS | Build | Requirements |
| --- | --- | --- |
| Windows | [x64 ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-windows-x64.zip) | Windows 10 1809 or later, Direct3D 12 graphics |
| macOS | [Apple silicon ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-macos-arm64.zip) | macOS 14 or later, Apple silicon |
| Ubuntu | [x64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.2_amd64.deb) · [ARM64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.2_arm64.deb) | Ubuntu 24.04 or later, Vulkan graphics |

Unzip and run, no installer needed. [GitHub Releases](https://github.com/zhangzhao-gg/openbrf_studio/releases) carries the same files, which you can check against the [SHA-256 checksums](https://openbrfstudio.okethan.com/downloads/SHA256SUMS).

- This is a preview. The interface follows your system language, Chinese or English, and you can switch it under **⋯ → Language**. The Windows and Linux builds had their CLI checked on build machines. Their desktop apps have not been fully tested on physical PCs.
- The macOS build is not notarized by Apple. If macOS blocks the first launch, allow it in System Settings › Privacy & Security.
- Bring your own Warband installation and mod files. The desktop app checks for updates at startup and [asks before installing one](cli.md#更新应用).

## Compare troop loadouts

1. Click **Open mod** and select a folder containing `module.ini`. If base assets are missing, choose **⋯ → Base game folder** and select the Warband directory containing `CommonRes`.
2. Open **Troops** and search by name or internal ID. Click **Details** and choose a slot in the loadout to try items from the inventory or the whole item library.
3. Click **Compare**. Pick another troop or change gear. Rotate the camera and open **Actions** to scrub the timeline to check clipping and weapon placement in the same pose.

The troop on the right carries a Snider rifle. Open **Ranged** to try the Sharps rifle in the same troop’s inventory. This changes only the preview.

The roster needs `troops.txt` and `item_kinds1.txt`. Scripted gear changes, randomized faces and special shaders still need an in-game check.

## Give an agent the current selection

Select a troop and click **Copy for agent**. Paste the result into an assistant with access to your local terminal, such as Codex. Add a request like this.

> How many parts make up this troop’s uniform? Which ones share a normal map? Check which other troops might use it. Keep this read-only.

In the example above, the uniform on the right has five parts. The main mesh and part `.5` share `pol_torso1_n.dds`. A reverse lookup in this mod found 26 items and 34 troops that may reference that texture.

<p align="center">
  <img src="images/agent.png" width="560" alt="OpenBRF Studio's agent panel for the selected troop, with options for the current selection, a read-only command, or the general Skill.">
</p>

- **Work locally.** The clipboard includes program and project paths, selection details, the Skill and a read-only command. Review it with the arrow next to the button before sharing. OpenBRF Studio does not upload the mod.
- **Query in bulk.** Use the [MCP server](cli.md#常驻服务) to reuse the loaded mod and query troops, equipment and materials in batches. The CLI also works on its own.
- **Share the instructions.** The [English Skill](https://openbrfstudio.okethan.com/en/SKILL.md) and its [ZIP package](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill-en.zip) contain no project paths. The agent needs a local copy of OpenBRF Studio and access to the mod.
- **Transfer and edit.** An agent can move gear and actions with [transfer](cli.md#跨-mod-资源迁移), and use `edit` to reassign materials, change texture slots or transform meshes. Both return a change list first and write only after you confirm. Item and troop definitions stay untouched.

<details>
<summary><strong>Reproduce the example from a terminal</strong></summary>

Put `openbrf-studio` on your PATH and run these commands from the Ishin no Arashi mod folder. For a different mod, use a troop ID from the first command, then choose a texture from the second command’s output.

```sh
openbrf-studio --module . --json list troops
openbrf-studio --module . --json troop trp_yuqinbing
openbrf-studio --module . --json uses texture pol_torso1_n.dds
```

The same index links `outfit.parts`, `references` and `materials`. The reverse lookup includes potential references from item and troop tables. Runtime scripts can change the result. Use `openbrf-studio --help` to explore the CLI.

</details>

## Meshes and materials

| Mesh groups and LODs | Materials and DDS textures |
| --- | --- |
| [![Three armor meshes in their original coordinates](images/armor.webp)](images/armor.webp) | [![Material inspector with shader, texture channels and references](images/material.webp)](images/material.webp) |
| Shift-click a range or press <kbd>G</kbd> for the whole group. Switch between existing LODs or click a single mesh to isolate it. | Follow a material to its source archive, inspect DDS channels and frames, or see which meshes reference a texture. |

## Rigged models and actions

1. Choose **⋯ → Edit and transfer → Import rigged model** or drop a GLB, glTF or FBX file on the window. The report lists bones and limits, lost weights and the skin error of each animation, and updates while you change size, direction, frame rate or the action names. Skeletons stop at 64 bones. If the game has the [limits plugin](https://github.com/Fldicoahkiin/warband-plugin-loader/blob/main/docs/limits.md), **Raise bone limit** keeps up to 255.
2. Turn on **Bones** below the view. Click a bone in the view or in the list to see its number, parent and position at this moment of the action, which scripts need. Color shows how much of the skin it moves.
3. Select a bone and change its hit capsule with numbers or by dragging the dots. Open **Actions → Edit action** to change the frame range, duration, blend and sound points of any action of the mod. Imported models can also have named events for scripts.

Every change is previewed first and can be undone. Importing a file with the same name again replaces the model and keeps your settings and the action, race and item numbers.

To use a model as a race, turn on **Register as race** and check which bones hold helmets and weapons. Tanks, catapults and traps can be split into scene props with **Split into parts**.

## Items, troops and content packs

Copy gear in one window and paste it in another. Under **Definitions** choose **Items** or **Items and troops** to add the rows of `item_kinds1.txt` and `troops.txt` along with the models and textures. The preview lists old and new names and every trigger that was left out because the target lacks its sounds or scripts.

**⋯ → Edit and transfer** can also save the selected item or troop as a content pack, install a pack from a folder with `pack.json` and copy the whole mod to a new folder.

## Build from source

OpenBRF Studio reimplements the core of OpenBRF in Rust and draws previews with wgpu. The desktop window is built with [nsh](https://nsh.dev) on native controls, without a web view. The window and the CLI are one program and share the same parsing, editing and rendering code.

Install stable Rust. Linux also needs `libgtk-4-dev` and `clang`. Open the window from the repository root:

```sh
cargo run --release
```

`scripts/package.sh` builds and checks a package for the current system in `dist/`. For the CLI alone, run `cargo build --release --locked --no-default-features`, and add `--features render` to export PNG previews without a window.

Tests run on public mods. Their assets belong to their authors and stay in `.local/corpus/` on your machine.

```sh
scripts/corpus.sh gekokujo undead-calradia
scripts/check.sh
```

The detailed [desktop guide](desktop.md), [CLI reference](cli.md) and [OpenBRF rendering notes](rendering.md) are currently in Chinese. Please include your OS, app version, reproduction steps and expected result when reporting an issue. Remove private paths first.

Thanks to the contributors to OpenBRF and [OpenBRF Redux](https://github.com/Swyter/openbrf-redux). OpenBRF Studio is an independent community project with no affiliation to TaleWorlds.

The code is released under the [MIT License](../LICENSE). Game and mod assets shown in screenshots belong to their authors and are not covered.
