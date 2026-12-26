<h1 align="center"><img src="../icon.svg" width="38" alt="" align="absmiddle"> oh-my-openbrf</h1>

<p align="center">
  <strong>OpenBRF, rebuilt for modders and agents</strong><br>
  Try gear on troops and compare animations without launching Mount &amp; Blade: Warband.<br>
  Give your agent the same selection to trace a uniform back to its meshes, materials and textures.
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/en/#download"><img src="badges/preview.svg" alt="Preview v0.3.0"></a>
  <a href="https://openbrfstudio.okethan.com/en/#download"><img src="badges/desktop.svg" alt="Windows, macOS, Linux"></a>
  <a href="#build-from-source"><img src="badges/stack.svg" alt="Rust, nsh, wgpu"></a>
  <a href="https://openbrfstudio.okethan.com/en/SKILL.md"><img src="badges/agent.svg" alt="Agent Skill and JSON CLI"></a>
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/en/">Home</a> ·
  <a href="https://openbrfstudio.okethan.com/en/#download"><strong>Download</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/en/#agent"><strong>Agent Skill</strong></a> ·
  <a href="../README.md">中文</a>
</p>

[![Two troops from Ishin no Arashi in the same camera view, with a loadout inspector and a shared animation timeline.](images/troops.webp)](images/troops.webp)

<p align="center"><sub>Two troops from the Ishin no Arashi mod. The current desktop interface is in Simplified Chinese.</sub></p>

## Compare troop loadouts

1. Click **打开 MOD** (Open mod) and select a folder containing `module.ini`. If base assets are missing, choose **⋯ → 本体目录** and select the Warband directory containing `CommonRes`.
2. Open **兵种** (Troops) and search by name or internal ID. Click **详情** (Details) and choose a slot in the loadout to try items from the inventory or the whole item library.
3. Click **对比** (Compare). Pick another troop or change gear. Rotate the camera and open **动作** (Motion) to scrub the timeline to check clipping and weapon placement in the same pose.

The troop on the right carries a Snider rifle. Open **远程** (Ranged) to try the Sharps rifle in the same troop’s inventory. This changes only the preview.

The roster needs `troops.txt` and `item_kinds1.txt`. Scripted gear changes, randomized faces and special shaders still need an in-game check.

## Give an agent the current selection

Select a troop and click **复制给 Agent** (Copy for agent). Paste the result into an assistant with access to your local terminal, such as Codex. Add a request like this.

> How many parts make up this troop’s uniform? Which ones share a normal map? Check which other troops might use it. Keep this read-only.

In the example above, the uniform on the right has five parts. The main mesh and part `.5` share `pol_torso1_n.dds`. A reverse lookup in this mod found 26 items and 34 troops that may reference that texture.

<p align="center">
  <img src="images/agent.png" width="560" alt="oh-my-openbrf's agent panel for the selected troop, with options for the current selection, a read-only command, or the general Skill.">
</p>

- **Work locally.** The clipboard includes program and project paths, selection details, the Skill and a read-only command. Review it with the arrow next to the button before sharing. oh-my-openbrf does not upload the mod.
- **Query in bulk.** Use the [MCP server](cli.md#常驻服务) to reuse the loaded mod and query troops, equipment and materials in batches. The CLI also works on its own.
- **Share the instructions.** The [English Skill](https://openbrfstudio.okethan.com/en/SKILL.md) and its [ZIP package](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill-en.zip) contain no project paths. The agent needs a local copy of oh-my-openbrf and access to the mod.
- **Transfer assets.** Copy a troop’s equipment, or actions with their animations, between oh-my-openbrf windows. You can also preview a [transfer](cli.md#跨-mod-资源迁移) through the CLI. The item viewer shows each model on its own by default. Open **详情** (Details) to try it on. Item and troop definitions stay untouched.
- **Round-trip with 3D tools.** Export skinned meshes and animations as SMD, edit them in Blender or 3ds Max, and import them back. Bones are matched by name.
- **Review edits.** Preview the changes and affected assets before confirming a material reassignment, texture slot change or mesh transform. Confirmed writes back up the archive. Base game assets stay read-only.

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

## Downloads

[Get the preview](https://openbrfstudio.okethan.com/en/#download) · [SHA-256 checksums](https://openbrfstudio.okethan.com/downloads/SHA256SUMS) · [Report an issue](https://github.com/zhangzhao-gg/openbrf_studio/issues)

| OS | Build | Tested on |
| --- | --- | --- |
| Windows | [x64 ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-windows-x64.zip) | Extract the ZIP and run openbrf-studio.exe. CLI checked on a Windows runner. Desktop testing on a physical PC is pending. |
| macOS | [Apple silicon ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-macos-arm64.zip) | Tested locally on Apple silicon. The build is not notarized by Apple. |
| Ubuntu 24.04 | [x64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.0_amd64.deb) · [ARM64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.0_arm64.deb) | Both architectures built and CLI checked on Ubuntu 24.04. |

Bring your own Warband installation and mod files. The downloads do not include game or mod assets.

## Build from source

oh-my-openbrf reimplements the core of OpenBRF in Rust and draws previews with wgpu. The desktop window is built with [nsh](https://nsh.dev) on native controls, without a web view. The window and the CLI are one program and share the same parsing, editing and rendering code.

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

Thanks to the contributors to OpenBRF and [OpenBRF Redux](https://github.com/Swyter/openbrf-redux). oh-my-openbrf is an independent community project with no affiliation to TaleWorlds.

## Updates

Starting with v0.2.1, the desktop app checks for updates at startup. The agent runs `openbrf-studio update check` once per session, reports both versions and the changes, and waits for your approval each time. Save and quit before installing. If you use an older release, copy the latest agent prompt from the website to check for updates. Set `OPENBRF_NO_UPDATE_CHECK=1` to skip the desktop check.
