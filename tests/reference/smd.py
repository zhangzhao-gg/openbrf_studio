#!/usr/bin/env python3
"""独立计算蒙皮网格和骨骼动画在 SMD 中应有的数值。

[INPUT]: 语料目录，例如 smd.py .local/corpus
[OUTPUT]: tests/facts/smd.json，只含统计值和少量骨骼位置
[POS]: 与 Rust 实现无关的参照。直接从 BRF 用 numpy 计算，不读取 SMD
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
"""

import json
import sys
from pathlib import Path

import numpy as np

import facts as brf

# SMD 沿用 BRF 的坐标轴，1 个单位是 0.1 米
SCALE = 10
# 每根骨骼上固定一个局部点。它的世界位置同时取决于骨骼的位置和朝向
PROBE = np.array([0.1, 0.2, 0.3])


def keys(r, width):
    table = r.array(np.dtype([("time", "<i4"), ("value", "<f4", width)]), r.uint())
    order = np.argsort(table["time"], kind="stable")
    return table["time"][order], table["value"][order].astype(float)


def read(path):
    r, out, warband = brf.Reader(path.read_bytes()), {"mesh": {}, "skeleton": {}, "skeleton_anim": {}}, False
    while (section := r.tag().strip()) != b"end":
        if section == b"rfver":
            warband = r.uint() == 1
            continue
        for _ in range(r.uint()):
            if section == b"mesh":
                name, flags, material = r.tag(), r.uint(), r.tag()
                points = r.array("<f4", 3 * r.uint()).reshape(-1, 3)
                links = [(r.uint(), r.array(np.dtype([("point", "<u4"), ("weight", "<f4")]), r.uint())) for _ in range(r.uint())]
                for _ in range(r.uint()):
                    r.uint(), r.array("<f4", 3 * r.uint()), r.array("<f4", 3 * r.uint())
                vertices = r.array(brf.vertex_type(flags, warband), r.uint())
                faces = r.array("<u4", 3 * r.uint()).reshape(-1, 3)
                out["mesh"][brf.name_text(name)] = (points, links, vertices, faces, brf.name_text(material))
            elif section == b"skeleton":
                name, bones = brf.name_text(r.tag()), []
                for _ in range(r.uint()):
                    parent, label = np.int32(np.uint32(r.uint())), brf.name_text(r.tag())
                    r.uint()
                    # 依次是 X、Y、Z 轴方向和位置
                    frame = r.array("<f4", 12).reshape(4, 3).astype(float)
                    bones.append((label, int(parent), frame[:3].T, frame[3]))
                out["skeleton"][name] = bones
            elif section == b"skeleton_anim":
                name = brf.name_text(r.tag())
                turns = [keys(r, 4) for _ in range(r.uint())]
                out["skeleton_anim"][name] = (turns, keys(r, 3))
            elif section == b"material":
                r.tag(), r.uint(), r.tag(), [r.tag() for _ in range(5)], r.array("<f4", 4)
            elif section == b"texture":
                r.tag(), r.uint()
            else:
                raise ValueError(f"不处理 {section}")
    return out


def matrix(q):
    x, y, z, w = q / np.linalg.norm(q)
    return np.array(
        [
            [1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y)],
            [2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x)],
            [2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y)],
        ]
    )


def probes(bones, turns, shift):
    world = []
    for (_, parent, _, position), turn in zip(bones, turns):
        if parent < 0:
            world.append((turn, position + shift))
        else:
            rotation, origin = world[parent]
            world.append((rotation @ turn, origin + rotation @ position))
    return [[round(float(v) * SCALE, 3) for v in r @ PROBE + p] for r, p in world]


def shape(mesh, bones):
    points, links, vertices, faces, material = mesh
    corners = vertices[faces.reshape(-1)]
    used = points[corners["position"]].astype(float) * SCALE
    share = np.zeros((len(points), len(bones)))
    for bone, table in links:
        np.add.at(share[:, bone], table["point"], table["weight"])
    share /= share.sum(1, keepdims=True)
    share = share[corners["position"]].sum(0)
    uv = corners["uv"].astype(float)
    return {
        "material": material,
        "triangles": len(faces),
        "min": used.min(0).round(3).tolist(),
        "max": used.max(0).round(3).tolist(),
        "mean": used.mean(0).round(3).tolist(),
        "normal": corners["normal"].astype(float).mean(0).round(3).tolist(),
        "uv": [round(uv[:, 0].mean(), 3), round(1 - uv[:, 1].mean(), 3)],
        "weights": {bones[i][0]: round(float(v), 2) for i, v in enumerate(share) if v > 0},
    }


def main(root):
    """swconquest 自带人物骨架，不需要游戏本体。"""
    merged, repeated = {"mesh": {}, "skeleton": {}, "skeleton_anim": {}}, set()
    for path in sorted(Path(root, "swconquest/Resource").glob("*.brf")):
        try:
            found = read(path)
        except ValueError:  # 含碰撞体等其他区段的资源包
            continue
        for kind, records in found.items():
            repeated |= merged[kind].keys() & records.keys()
            merged[kind] |= records
    skeleton = "skel_human_original"
    bones = merged["skeleton"][skeleton]
    result = {"skeleton": skeleton, "rest": probes(bones, [b[2] for b in bones], 0), "meshes": {}, "motions": {}}

    def suitable(name, mesh):
        points, links, *_ = mesh
        if name in repeated or not links or max(b for b, _ in links) >= len(bones):
            return False
        # 每个位置最多 4 根骨骼。超出时取舍规则没有标准，不作比较
        count = np.bincount(np.concatenate([t["point"] for _, t in links]), minlength=len(points))
        return 1 <= count.min() and count.max() <= 4

    skinned = [name for name, mesh in sorted(merged["mesh"].items()) if suitable(name, mesh)]
    for name in skinned[:: max(1, len(skinned) // 24)]:
        result["meshes"][name] = shape(merged["mesh"][name], bones)
    for name, (turns, shifts) in sorted(merged["skeleton_anim"].items()):
        times = sorted({int(t) for track in [*turns, shifts] for t in track[0]})
        # 缺帧时要插值，规则由播放方决定，这里只比较每根骨骼都有的帧
        if name in repeated or len(turns) != len(bones) or any(len(t[0]) != len(times) for t in [*turns, shifts]):
            continue
        poses = {}
        for i in sorted({0, len(times) // 2, len(times) - 1}):
            poses[times[i]] = probes(bones, [matrix(t[1][i]) for t in turns], shifts[1][i])
        result["motions"][name] = {"frames": len(times), "poses": poses}
    target = Path(__file__).parent.parent / "facts/smd.json"
    target.write_text(json.dumps(result, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n")
    print(len(skinned), "个蒙皮网格取", len(result["meshes"]), "个，动画", len(result["motions"]), "段")
    # 左右对称和朝上的轴可以人工核对
    for (name, *_), point in zip(bones, result["rest"]):
        print(f"{name:12}", point)


if __name__ == "__main__":
    main(*sys.argv[1:])
