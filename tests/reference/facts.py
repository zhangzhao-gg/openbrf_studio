#!/usr/bin/env python3
"""独立读取真实 MOD，写出供 Rust 测试核对的事实。

[INPUT]: 名称与 MOD 目录，例如 facts.py gekokujo .local/corpus/gekokujo
[OUTPUT]: tests/facts/<名称>.json，只含文件摘要、数量与统计值，不含游戏资源
[POS]: 与 Rust 实现无关的参照。BRF 按 Swyter/mab-tools 的 mab_brf_file.bt（Unlicense）读取，DDS 由 Pillow 解码
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
"""

import hashlib
import json
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

Image.MAX_IMAGE_PIXELS = None


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def uint(self):
        (value,) = struct.unpack_from("<I", self.data, self.at)
        self.at += 4
        return value

    def tag(self):
        size = self.uint()
        value = self.data[self.at : self.at + size]
        self.at += size
        return value.rstrip(b"\0")

    def array(self, dtype, count):
        value = np.frombuffer(self.data, dtype, count, self.at)
        self.at += value.nbytes
        return value


def vertex_type(flags, warband):
    # 模板按网格标志 0x20000 区分新旧布局。Persistent Kingdoms 的 cm_grass_meshes.brf 没有 rfver
    # 却带这个标志，只有按文件版本区分才能读通。
    fields = [("position", "<u4"), ("color", "u1", 4), ("normal", "<f4", 3)]
    if not warband:
        return np.dtype(fields + [("uv", "<f4", 2), ("uv2", "<f4", 2)])
    if flags & 0x10000:
        fields += [("tangent", "<f4", 3), ("flip", "u1")]
    return np.dtype(fields + [("uv", "<f4", 2)])


def name_text(raw):
    """游戏早期工具写入的是系统代码页，少数新文件是 UTF-8。"""
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return raw.decode("cp1252")


def mesh(r, facts, warband):
    name, flags, material = r.tag(), r.uint(), r.tag()
    points = r.array("<f4", 3 * r.uint()).reshape(-1, 3)
    for _ in range(r.uint()):
        r.uint()
        r.array("<u4", 2 * r.uint())
    for _ in range(r.uint()):
        r.uint()
        r.array("<f4", 3 * r.uint())
        r.array("<f4", 3 * r.uint())
    vertices = r.array(vertex_type(flags, warband), r.uint())
    faces = r.array("<u4", 3 * r.uint())
    facts["vertices"] += len(vertices)
    facts["faces"] += len(faces) // 3
    used = points[vertices["position"]]
    parts = [vertices["normal"], vertices["uv"]]
    if warband and flags & 0x10000:
        parts.append(vertices["tangent"])
    if not all(np.isfinite(a).all() for a in [used, *parts]):
        facts["invalid"].append(name_text(name))
        return
    uv = vertices["uv"].astype("<f4")
    uv = np.stack([uv[:, 0], np.float32(1) - uv[:, 1]], axis=1).astype("<f4")
    digest = facts["digest"]
    for text in [name, material]:
        digest.update(name_text(text).encode())
    for part in [used, vertices["normal"], uv]:
        digest.update(part.astype("<f4").tobytes())
    digest.update(vertices["color"][:, [2, 1, 0]].tobytes())
    digest.update(faces.tobytes())


def body(r):
    kind = r.tag()
    if kind == b"composite":
        for _ in range(r.uint()):
            body(r)
    elif kind == b"sphere":
        r.array("u1", 20)
    elif kind == b"capsule":
        r.array("u1", 32)
    elif kind == b"face":
        r.array("<f4", 3 * r.uint())
        r.uint()
    elif kind == b"manifold":
        r.array("<f4", 3 * r.uint())
        for _ in range(r.uint()):
            r.array("<u4", 2)
            r.array("<u4", r.uint())
    else:
        raise ValueError(f"未知碰撞体 {kind}")


def skeleton(r):
    r.tag()
    for _ in range(r.uint()):
        r.uint()
        r.tag()
        r.uint()
        r.array("<f4", 12)


def animation(r, digest):
    digest.update(name_text(r.tag()).encode())
    key = lambda width: np.dtype([("time", "<i4"), ("value", "<f4", width)])
    tracks = [r.array(key(4), r.uint()) for _ in range(r.uint())]
    tracks.append(r.array(key(3), r.uint()))
    for track in tracks:
        digest.update(track[np.argsort(track["time"], kind="stable")].tobytes())


def archive(data):
    r = Reader(data)
    facts = {"vertices": 0, "faces": 0, "invalid": [], "digest": hashlib.sha256()}
    motion, counts, warband = hashlib.sha256(), {}, False
    while True:
        section = r.tag().strip()
        if section == b"end":
            break
        if section == b"rfver":
            warband = r.uint() == 1
            continue
        count = r.uint()
        counts[section.decode()] = counts.get(section.decode(), 0) + count
        for _ in range(count):
            if section == b"mesh":
                mesh(r, facts, warband)
            elif section == b"material":
                r.tag(), r.uint(), r.tag(), [r.tag() for _ in range(5)], r.array("<f4", 4)
            elif section == b"texture":
                r.tag(), r.uint()
            elif section == b"shader":
                r.tag(), r.uint(), r.uint(), r.tag()
                [r.tag() for _ in range(r.uint())]
                r.array("<u4", 4 * r.uint())
            elif section == b"body":
                r.tag(), body(r)
            elif section == b"skeleton":
                skeleton(r)
            elif section == b"skeleton_anim":
                animation(r, motion)
            else:
                raise ValueError(f"未知区段 {section}")
    assert r.at == len(data), "末尾有多余字节"
    return {
        "counts": counts,
        "vertices": facts["vertices"],
        "faces": facts["faces"],
        "invalid": facts["invalid"],
        "geometry": facts["digest"].hexdigest(),
        "motion": motion.hexdigest(),
    }


def texture(path):
    with Image.open(path) as image:
        size = image.size
        pixels = np.asarray(image.convert("RGBA"), dtype=np.float64)
    height, width = pixels.shape[:2]
    spots = [(width * i // 9, height * (10 - i) // 11) for i in range(1, 9)]
    return {
        "size": size,
        "mean": [round(v, 3) for v in pixels.reshape(-1, 4).mean(0)],
        "spots": [[x, y, *map(int, pixels[y, x])] for x, y in spots],
    }


def main(name, root, every=1):
    root = Path(root)
    files = sorted(p for p in root.rglob("*") if p.suffix.lower() in (".brf", ".dds"))
    facts = {"archives": {}, "textures": {}, "unread": {}}
    images = [p for p in files if p.suffix.lower() == ".dds"][:: int(every)]
    for path in files:
        if path.suffix.lower() != ".brf" and path not in images:
            continue
        data = path.read_bytes()
        key = path.relative_to(root).as_posix()
        entry = {"sha256": hashlib.sha256(data).hexdigest()}
        try:
            if path.suffix.lower() == ".brf":
                facts["archives"][key] = entry | archive(data)
            else:
                facts["textures"][key] = entry | texture(path)
        except Exception as error:  # 记录参照自己读不了的文件，由测试单独核对
            facts["unread"][key] = f"{type(error).__name__}: {error}"
    target = Path(__file__).parent.parent / "facts" / f"{name}.json"
    target.write_text(json.dumps(facts, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n")
    print(name, len(facts["archives"]), "BRF", len(facts["textures"]), "DDS", "未读", facts["unread"])


if __name__ == "__main__":
    main(*sys.argv[1:])
