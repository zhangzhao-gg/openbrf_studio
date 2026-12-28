// 在相机空间中照明。采样和输出均用贴图原始值，与战团的伽马空间一致。
struct Frame {
  view: mat4x4f,
  projection: mat4x4f,
}
struct Draw {
  model: mat4x4f,
  // rgb 染色。w 是要显示权重的骨骼，负数不显示，999 起为整个部件的权重
  tone: vec4f,
  gloss: vec4f,
  // x 贴图开关位，y 显示模式，z 透明度阈值，w 是否蒙皮
  options: vec4f,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> pose: array<mat4x4f, 255>;
@group(2) @binding(0) var<uniform> draw: Draw;
@group(2) @binding(1) var linear: sampler;
@group(2) @binding(2) var diffuse: texture_2d<f32>;
@group(2) @binding(3) var bump: texture_2d<f32>;
@group(2) @binding(4) var shine: texture_2d<f32>;

const TEXTURED = 1u;
const BUMPED = 2u;
const SHINY = 4u;
// 部分 DXT5 法线以 A/G 保存斜率
const GREEN = 8u;
const IRON = 16u;
const FLAT = 32u;
const BLENDED = 64u;

struct Vertex {
  @location(0) position: vec3f,
  @location(1) normal: vec3f,
  @location(2) uv: vec2f,
  @location(3) tint: vec4f,
  @location(4) tangent: vec4f,
  @location(5) joints: vec4u,
  @location(6) weights: vec4f,
}
struct Varying {
  @builtin(position) position: vec4f,
  @location(0) uv: vec2f,
  @location(1) tint: vec3f,
  @location(2) normal: vec3f,
  @location(3) along: vec3f,
  @location(4) across: vec3f,
  @location(5) heat: f32,
}

// 选中的骨骼对一个顶点的权重，负数表示不显示
fn share(v: Vertex) -> f32 {
  let bone = draw.tone.w;
  if bone < 0.0 { return -1.0; }
  if bone >= 999.0 { return bone - 999.0; }
  return dot(select(vec4f(0), v.weights, v.joints == vec4u(u32(bone))), vec4f(1));
}

// 权重从暗灰经黄到红
fn warm(heat: f32) -> vec3f {
  let low = mix(vec3f(0.36, 0.41, 0.47), vec3f(0.96, 0.78, 0.36), min(heat * 2.0, 1.0));
  return mix(low, vec3f(0.93, 0.30, 0.20), max(heat * 2.0 - 1.0, 0.0));
}

@vertex fn vertex(v: Vertex) -> Varying {
  var skin = mat4x4f(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
  if draw.options.w > 0.0 && dot(v.weights, vec4f(1)) > 0.0 {
    skin = pose[v.joints.x] * v.weights.x + pose[v.joints.y] * v.weights.y
         + pose[v.joints.z] * v.weights.z + pose[v.joints.w] * v.weights.w;
  }
  let place = frame.view * draw.model * skin;
  let turn = mat3x3f(place[0].xyz, place[1].xyz, place[2].xyz);
  var out: Varying;
  out.position = frame.projection * place * vec4f(v.position, 1);
  out.uv = v.uv;
  out.tint = v.tint.rgb * draw.tone.rgb;
  out.normal = normalize(turn * v.normal);
  out.along = turn * v.tangent.xyz;
  out.across = cross(out.normal, out.along) * v.tangent.w;
  out.heat = share(v);
  return out;
}

@fragment fn fragment(v: Varying) -> @location(0) vec4f {
  let bits = u32(draw.options.x);
  // 采样要求在统一控制流内完成
  let color = textureSample(diffuse, linear, v.uv);
  let slope = textureSample(bump, linear, v.uv);
  let gleam = textureSample(shine, linear, v.uv);
  if draw.options.y == 2.0 {
    return vec4f(select(vec3f(1.0, 0.76, 0.51), warm(v.heat), v.heat >= 0.0), 1.0);
  }
  var axis = normalize(v.normal);
  let map = draw.options.y == 0.0;
  if map && (bits & BUMPED) != 0 && dot(v.along, v.along) > 0.0001 {
    var detail = 2.0 * slope.rgb - 1.0;
    if (bits & GREEN) != 0 {
      let s = 2.0 * slope.ag - 1.0;
      detail = vec3f(s, sqrt(max(0.0, 1.0 - dot(s, s))));
    }
    axis = normalize(mat3x3f(normalize(v.along), normalize(v.across), axis) * detail);
  }
  let light = clamp(axis.z, 0.0, 1.0);
  let warmed = vec4f(warm(v.heat) * (0.45 + 0.55 * light), 1.0);
  if !map && v.heat >= 0.0 { return warmed; }
  if !map {
    return vec4f(vec3f(0.76, 0.80, 0.84) * (0.35 + 0.70 * light), 1.0);
  }
  var base = vec4f(0.75, 0.77, 0.8, 1.0);
  if (bits & TEXTURED) != 0 { base = color; }
  if base.a <= draw.options.z { discard; }
  if v.heat >= 0.0 { return warmed; }
  var reflection = vec3f(0);
  if (bits & SHINY) != 0 { reflection = gleam.rgb * 0.5; }
  else if (bits & IRON) != 0 { reflection = vec3f(base.a); }
  let lambert = select(0.35 + 0.70 * light, 1.0, (bits & FLAT) != 0);
  let highlight = draw.gloss.yzw * reflection * pow(light, max(draw.gloss.x, 0.001));
  let alpha = select(1.0, base.a, (bits & BLENDED) != 0 && (bits & IRON) == 0);
  return vec4f(base.rgb * v.tint * (lambert + highlight), alpha);
}

struct Line {
  @builtin(position) position: vec4f,
  @location(0) color: vec4f,
}
@vertex fn line_vertex(@location(0) position: vec3f, @location(1) color: vec4f) -> Line {
  return Line(frame.projection * frame.view * vec4f(position, 1), color);
}
// 已经换算到屏幕上的骨骼和受击范围
@vertex fn mark_vertex(@location(0) position: vec3f, @location(1) color: vec4f) -> Line {
  return Line(vec4f(position, 1), color);
}
@fragment fn line_fragment(v: Line) -> @location(0) vec4f {
  return vec4f(v.color.rgb * v.color.a, v.color.a);
}
