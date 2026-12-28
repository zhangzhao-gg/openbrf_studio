#!/usr/bin/env python3
"""独立计算 GLB 模型每段动画的蒙皮结果。

[INPUT]: 模型目录，例如 gltf.py .local/models
[OUTPUT]: tests/facts/models.json，每段动画在几个时刻的表面积、散布、重心和高低范围，贴图坐标和法线的统计，形变的大小，以及贴图的平均颜色
[POS]: 与 Rust 实现无关的参照。按 glTF 2.0 规范用 numpy 计算，不读取导入结果
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md

数值都除以初始姿势的高度，与导入时选择的大小无关。面积和重心按三角形计算，与顶点的拆分和顺序无关。
用 Draco 压缩的模型只用来核对提示，这里跳过。
"""

import functools
import io
import json
import re
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

FPS = 30
PARTS = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
# glTF 是 Y 轴向上、面朝 Z 轴，战团是 Z 轴向上、面朝 Y 轴
AXES = np.array([[-1, 0, 0], [0, 0, 1], [0, 1, 0]], float)
SPECULAR = "KHR_materials_pbrSpecularGlossiness"
# 核对贴图变换用的参数，测试把它写进 CesiumMan 的材质
MOVED = {"offset": [0.1, -0.3], "rotation": 0.7, "scale": [0.5, 2.0]}


class Model:
    def __init__(self, path):
        data = path.read_bytes()
        length = struct.unpack_from("<I", data, 12)[0]
        self.json = json.loads(data[20 : 20 + length])
        self.bin = data[28 + length :]
        self.nodes = self.json["nodes"]
        self.parent = {c: i for i, n in enumerate(self.nodes) for c in n.get("children", [])}

    @functools.cache
    def array(self, index):
        a = self.json["accessors"][index]
        view = self.json["bufferViews"][a["bufferView"]]
        kind, width = np.dtype(PARTS[a["componentType"]]), WIDTHS[a["type"]]
        start = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        step = view.get("byteStride", kind.itemsize * width)
        rows = [np.frombuffer(self.bin, kind, width, start + i * step) for i in range(a["count"])]
        out = np.array(rows, float)
        # 有符号整数的负数一侧多一个值，规范规定按 -1 算
        return np.maximum(out / np.iinfo(kind).max, -1) if a.get("normalized") else out

    def rest(self):
        out = []
        for n in self.nodes:
            if "matrix" in n:
                out.append(np.array(n["matrix"], float).reshape(4, 4).T)
            else:
                out.append(compose(n.get("translation", [0, 0, 0]), n.get("rotation", [0, 0, 0, 1]), n.get("scale", [1, 1, 1])))
        return out

    def pose(self, animation, time):
        parts = {}
        for channel in animation["channels"]:
            sampler = animation["samplers"][channel["sampler"]]
            node, path = channel["target"].get("node"), channel["target"]["path"]
            if node is None or path == "weights":
                continue
            times, values = self.array(sampler["input"])[:, 0], self.array(sampler["output"])
            parts.setdefault(node, {})[path] = sample(times, values, time, path, sampler.get("interpolation", "LINEAR"))
        local = self.rest()
        for node, own in parts.items():
            n = self.nodes[node]
            local[node] = compose(
                own.get("translation", n.get("translation", [0, 0, 0])),
                own.get("rotation", n.get("rotation", [0, 0, 0, 1])),
                own.get("scale", n.get("scale", [1, 1, 1])),
            )
        return local

    def world(self, local):
        def get(i):
            return local[i] if i not in self.parent else get(self.parent[i]) @ local[i]

        return [get(i) for i in range(len(local))]

    def depth(self, node):
        return 0 if node not in self.parent else 1 + self.depth(self.parent[node])

    def bound(self, node, world):
        """没有蒙皮的零件跟着最近的关节摆到绑定姿势。"""
        for skin in self.json.get("skins", []):
            joints = skin["joints"]
            at = node
            while at not in joints and at in self.parent:
                at = self.parent[at]
            if at in joints:
                inverse = self.array(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
                top = min(range(len(joints)), key=lambda k: self.depth(joints[k]))
                align = world[joints[top]] @ inverse[top]
                return align @ np.linalg.inv(inverse[joints.index(at)]) @ np.linalg.inv(world[at]) @ world[node]
        return world[node]

    def triangles(self, local=None):
        """一个姿势下的三角形。不给姿势时是绑定姿势，蒙皮保持制作时的样子，只随最上面的关节摆放。"""
        world, out = self.world(local or self.rest()), []
        for i, node in enumerate(self.nodes):
            if "mesh" not in node:
                continue
            for p in self.json["meshes"][node["mesh"]]["primitives"]:
                points = self.array(p["attributes"]["POSITION"])
                points = np.c_[points, np.ones(len(points))]
                if "skin" in node:
                    skin = self.json["skins"][node["skin"]]
                    inverse = self.array(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
                    joints = np.array([world[j] @ inverse[k] for k, j in enumerate(skin["joints"])])
                    if local is None:
                        top = min(range(len(joints)), key=lambda k: self.depth(skin["joints"][k]))
                        joints[:] = joints[top]
                    ids = self.array(p["attributes"]["JOINTS_0"]).astype(int)
                    weights = self.array(p["attributes"]["WEIGHTS_0"])
                    weights = weights / weights.sum(axis=1, keepdims=True)
                    points = np.einsum("vk,vkij,vj->vi", weights, joints[ids], points)
                else:
                    points = points @ (world[i] if local else self.bound(i, world)).T
                order = self.array(p["indices"])[:, 0].astype(int) if "indices" in p else np.arange(len(points))
                out.append((points[:, :3] @ AXES.T)[order].reshape(-1, 3, 3))
        return np.concatenate(out)


    def base(self, material):
        """底色贴图的引用和底色系数。带旧式材质扩展时以扩展为准。"""
        old = material.get("extensions", {}).get(SPECULAR)
        if old is not None:
            return old.get("diffuseTexture"), old.get("diffuseFactor", [1] * 4)
        own = material.get("pbrMetallicRoughness", {})
        return own.get("baseColorTexture"), own.get("baseColorFactor", [1] * 4)

    def corners(self):
        """绑定姿势下每个三角面角的位置、法线和底色贴图坐标，没有的为 0。"""
        world, out = self.world(self.rest()), []
        for i, node in enumerate(self.nodes):
            if "mesh" not in node:
                continue
            for p in self.json["meshes"][node["mesh"]]["primitives"]:
                points = self.array(p["attributes"]["POSITION"])
                turn = self.bound(i, world)
                if "skin" in node:
                    skin = self.json["skins"][node["skin"]]
                    inverse = self.array(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
                    top = min(range(len(inverse)), key=lambda k: self.depth(skin["joints"][k]))
                    turn = world[skin["joints"][top]] @ inverse[top]
                placed = (np.c_[points, np.ones(len(points))] @ turn.T)[:, :3] @ AXES.T
                normals = np.zeros_like(placed)
                if "NORMAL" in p["attributes"]:
                    normals = self.array(p["attributes"]["NORMAL"]) @ np.linalg.inv(turn[:3, :3]) @ AXES.T
                    normals /= np.linalg.norm(normals, axis=1, keepdims=True)
                material = self.json["materials"][p["material"]] if "material" in p else {}
                info = self.base(material)[0] or {}
                change = info.get("extensions", {}).get("KHR_texture_transform", {})
                channel = f"TEXCOORD_{change.get('texCoord', info.get('texCoord', 0))}"
                uv = np.zeros((len(points), 2))
                if channel in p["attributes"]:
                    uv = moved(self.array(p["attributes"][channel]), change)
                order = self.array(p["indices"])[:, 0].astype(int) if "indices" in p else np.arange(len(points))
                out.append(np.c_[placed, normals, uv][order])
        return np.concatenate(out)

    def shapes(self):
        """每种形变让三角面角平均移动多远。"""
        world, total, count = self.world(self.rest()), {}, 0
        for i, node in enumerate(self.nodes):
            mesh = self.json["meshes"][node["mesh"]] if "mesh" in node else {"primitives": []}
            for p in (p for p in mesh["primitives"] if "targets" in p):
                order = self.array(p["indices"])[:, 0].astype(int)
                count += len(order)
                for name, target in zip(mesh["extras"]["targetNames"], p["targets"]):
                    far = np.linalg.norm(self.array(target["POSITION"]) @ self.bound(i, world)[:3, :3].T, axis=1)
                    total[name] = total.get(name, 0) + far[order].sum()
        return {name: value / count for name, value in total.items()}


def moved(uv, change):
    """KHR_texture_transform，矩阵的写法与 Khronos 的 glTF-Sample-Renderer 相同。"""
    (x, y), (w, h), angle = change.get("offset", [0, 0]), change.get("scale", [1, 1]), change.get("rotation", 0)
    c, s = np.cos(angle), np.sin(angle)
    matrix = np.array([[1, 0, x], [0, 1, y], [0, 0, 1]]) @ np.array([[c, s, 0], [-s, c, 0], [0, 0, 1]]) @ np.diag([w, h, 1])
    return (np.c_[uv, np.ones(len(uv))] @ matrix.T)[:, :2]


def compose(t, r, s):
    x, y, z, w = np.array(r, float) / np.linalg.norm(r)
    turn = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    out = np.eye(4)
    out[:3, :3], out[:3, 3] = turn * np.array(s, float), t
    return out


def sample(times, values, time, path, how):
    if how == "CUBICSPLINE":
        values = values.reshape(len(times), 3, -1)
    at = int(np.clip(np.searchsorted(times, time, "right") - 1, 0, len(times) - 1))
    after = min(at + 1, len(times) - 1)
    span = times[after] - times[at]
    t = 0 if after == at or time <= times[at] else (time - times[at]) / span
    if how == "CUBICSPLINE":
        a, out, enter, b = values[at, 1], values[at, 2] * span, values[after, 0] * span, values[after, 1]
        got = (2 * t**3 - 3 * t**2 + 1) * a + (t**3 - 2 * t**2 + t) * out + (3 * t**2 - 2 * t**3) * b + (t**3 - t**2) * enter
        return got / np.linalg.norm(got) if path == "rotation" else got
    a, b = values[at], values[after]
    if how == "STEP":
        return a
    if path != "rotation":
        return a + (b - a) * t
    dot = a @ b
    if dot < 0:
        b, dot = -b, -dot
    if dot > 0.9999:
        got = a + (b - a) * t
        return got / np.linalg.norm(got)
    angle = np.arccos(dot)
    return (np.sin((1 - t) * angle) * a + np.sin(t * angle) * b) / np.sin(angle)


def cells(model, number, factor=(1, 1, 1)):
    """一张图片乘上线性的底色系数，缩到 4×4 的平均颜色。"""
    view = model.json["bufferViews"][model.json["images"][number]["bufferView"]]
    start = view.get("byteOffset", 0)
    with Image.open(io.BytesIO(model.bin[start : start + view["byteLength"]])) as picture:
        colour = np.asarray(picture.convert("RGB"), float) / 255
    # 底色系数是线性值，贴图按 sRGB 保存
    linear = np.where(colour <= 0.04045, colour / 12.92, ((colour + 0.055) / 1.055) ** 2.4) * np.array(factor)
    colour = np.where(linear <= 0.0031308, linear * 12.92, 1.055 * linear ** (1 / 2.4) - 0.055) * 255
    height, width = (n // 4 * 4 for n in colour.shape[:2])
    means = colour[:height, :width].reshape(4, height // 4, 4, width // 4, 3).mean(axis=(1, 3))
    return means.round().astype(int).reshape(-1).tolist()


def pictures(model):
    """每张底色贴图的平均颜色，按材质列出。"""
    out = {}
    for number, m in enumerate(model.json.get("materials", [])):
        used, factor = model.base(m)
        source = used and model.json["textures"][used["index"]].get("source")
        if source is not None:
            out[m.get("name", f"material_{number}")] = cells(model, source, factor[:3])
    return out


def moments(model, center, height):
    """贴图坐标和法线的平均值，以及它们与位置的乘积的平均值，坐标或法线对错了顶点也看得出来。"""
    rows = model.corners()
    place, normals, uv = (rows[:, :3] - center) / height, rows[:, 3:6], rows[:, 6:]
    listed = [*uv.T, *(uv**2).T, uv[:, 0] * uv[:, 1], *(uv[:, :1] * place).T, *(uv[:, 1:] * place).T]
    listed += [*normals.T, *(normals * place).T]
    return [round(float(v.mean()), 5) for v in listed]


def summary(faces):
    area = np.linalg.norm(np.cross(faces[:, 1] - faces[:, 0], faces[:, 2] - faces[:, 0]), axis=1) / 2
    middle = faces.mean(axis=1)
    center = (middle * area[:, None]).sum(axis=0) / area.sum()
    spread = np.sqrt((((middle - center) ** 2).sum(axis=1) * area).sum() / area.sum())
    return area.sum(), center, spread, faces[..., 2].min(), faces[..., 2].max()


def facts(path):
    model = Model(path)
    rest = model.triangles()
    area, center, spread, low, high = summary(rest)
    height = high - low
    out = {"triangles": len(rest), "rest": {"area": area / height**2, "spread": spread / height}, "clips": {}, "pictures": pictures(model)}
    for number, animation in enumerate(model.json.get("animations", [])):
        inputs = [animation["samplers"][c["sampler"]]["input"] for c in animation["channels"]]
        seconds = max(float(model.array(i).max()) for i in set(inputs))
        frames = max(1, int(seconds * FPS + 0.5))
        rows = []
        for frame in sorted({frames * k // 4 for k in range(5)}):
            a, c, s, bottom, top = summary(model.triangles(model.pose(animation, seconds * frame / frames)))
            shift = (c - center) / height
            row = [a / height**2, s / height, *shift, (bottom - low) / height, (top - low) / height]
            rows.append([frame, *(round(float(v), 5) for v in row)])
        out["clips"][animation.get("name", str(number))] = {"frames": frames, "poses": rows}
    out["rest"] = {k: round(float(v), 5) for k, v in out["rest"].items()}
    out["corners"] = moments(model, center, height)
    out["shapes"] = {k: round(float(v) / height, 7) for k, v in model.shapes().items()}
    if path.stem == "CesiumMan":
        info = model.base(model.json["materials"][0])[0]
        info["extensions"] = {"KHR_texture_transform": MOVED}
        out["moved"] = {**MOVED, "corners": moments(model, center, height)}
    webp = [i for i, m in enumerate(model.json.get("images", [])) if m.get("mimeType") == "image/webp"]
    if webp:
        out["webp"] = [cells(model, i) for i in webp]
    return out


def readable(path):
    data = path.read_bytes()
    length = struct.unpack_from("<I", data, 12)[0]
    return "KHR_draco_mesh_compression" not in json.loads(data[20 : 20 + length]).get("extensionsRequired", [])


def main():
    folder = Path(sys.argv[1])
    target = Path(__file__).parent.parent / "facts/models.json"
    # 规范里的例子：只用图片左下角的四分之一，顺时针转 90 度
    example = moved(np.array([[0, 0], [1, 0], [0, 1], [1, 1]]), {"offset": [0, 1], "rotation": np.pi / 2, "scale": [0.5, 0.5]})
    assert np.allclose(example, [[0, 1], [0, 0.5], [0.5, 1], [0.5, 0.5]]), example
    result = {p.stem: facts(p) for p in sorted(folder.glob("*.glb")) if readable(p)}
    text = json.dumps(result, ensure_ascii=False, indent=1)
    # 一行一个时刻
    text = re.sub(r"\[\s*([-\d.,\s]+?)\s*\]", lambda m: "[" + re.sub(r"\s+", " ", m[1]) + "]", text)
    target.write_text(text + "\n")
    for name, value in result.items():
        print(name, value["triangles"], len(value["clips"]))


if __name__ == "__main__":
    main()
