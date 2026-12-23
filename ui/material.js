/*
 * [INPUT]: BRF 顶点色、切线、材质标志与 DDS 像素
 * [OUTPUT]: createSurface 管理静态材质和纹理生命周期
 * [POS]: 视口的着色层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'

// 在相机空间中照明。采样和输出均用贴图原始值，避免重复做 gamma 转换。
const attributes = `
varying vec2 coords;
varying vec3 tint, facing, along, across;
`
const vertexShader = attributes + `
attribute vec4 tangent;
attribute vec3 rgb;
void main() {
  coords = uv;
  tint = rgb;
  facing = normalize(normalMatrix * normal);
  along = normalMatrix * tangent.xyz;
  across = cross(facing, along) * tangent.w;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}`
const fragmentShader = attributes + `
uniform sampler2D diffuse, normalTex, shine;
uniform bool textured, hasNormal, hasShine, green, iron, flatLight, blending;
uniform int mode;
uniform float cutoff;
uniform vec4 gloss;

vec3 detail() {
  vec4 sampleValue = texture2D(normalTex, coords);
  if (!green) return 2.0 * sampleValue.rgb - 1.0;
  vec2 slope = 2.0 * sampleValue.ag - 1.0;
  return vec3(slope, sqrt(max(0.0, 1.0 - dot(slope, slope))));
}

void main() {
  if (mode == 2) {
    gl_FragColor = vec4(1.0, 0.76, 0.51, 1.0);
    return;
  }
  vec3 axis = normalize(facing);
  if (mode == 0 && hasNormal && dot(along,along) > 0.0001) {
    axis = normalize(mat3(normalize(along), normalize(across), axis) * detail());
  }
  float light = clamp(axis.z, 0.0, 1.0);
  if (mode == 1) {
    gl_FragColor = vec4(vec3(0.76,0.80,0.84) * (0.35 + 0.70 * light), 1.0);
    return;
  }
  vec4 base = textured ? texture2D(diffuse,coords) : vec4(0.75,0.77,0.8,1.0);
  if (base.a <= cutoff) discard;
  vec3 reflection = vec3(0.0);
  if (hasShine) reflection = texture2D(shine,coords).rgb * 0.5;
  else if (iron) reflection = vec3(base.a);
  float lambert = flatLight ? 1.0 : 0.35 + 0.70 * light;
  vec3 highlight = gloss.yzw * reflection * pow(light, max(gloss.x, 0.001));
  gl_FragColor = vec4(base.rgb * tint * (lambert + highlight), blending && !iron ? base.a : 1.0);
}`

// 部分 DXT5 法线以 A/G 保存斜率。采样时不改动缩略图的原始通道。
function greenNormal(pixels) {
  const sum = [0,0,0,0]
  let count=0
  const step=4*Math.max(1,Math.floor(pixels.length/4096))
  for(let i=0;i<pixels.length;i+=step){
    for(let k=0;k<4;k++)sum[k]+=pixels[i+k]
    count++
  }
  const [r,g,b,a]=sum.map(v=>v/count/255)
  return r<=0.1 && b<=0.1 && Math.abs(g-0.5)<=0.1 && Math.abs(a-0.5)<=0.1
}
const slots = {diffuse:['diffuse','textured'],normal:['normalTex','hasNormal'],specular:['shine','hasShine']}
const blends = [
  null, [T.SrcAlphaFactor,T.OneMinusSrcAlphaFactor],
  [T.SrcAlphaFactor,T.OneFactor],[T.ZeroFactor,T.SrcColorFactor],[T.OneFactor,T.OneFactor]
]
export function createSurface(draw){
  const uniforms = {}
  function set(name,value){(uniforms[name]??={}).value=value}
  const mat = new T.ShaderMaterial({uniforms, vertexShader,fragmentShader})
  let flags=0, mode='map'
  function material(next=mode){
    mode=next
    set('mode',{map:0,clay:1,wire:2}[mode])
    mat.wireframe=mode==='wire'
    const f=mode==='map'?flags:0
    mat.depthWrite=!(f&8)
    mat.depthTest=!(f&16)
    const blend=blends[(f>>8)&7]
    set('blending',!!blend)
    mat.transparent=!!blend
    mat.blending=blend?T.CustomBlending:T.NoBlending
    if(blend)[mat.blendSrc,mat.blendDst]=blend
    mat.needsUpdate=true
    draw()
  }
  function configure(def){
    for(const [name,on] of Object.values(slots)){
      uniforms[name]?.value?.dispose()
      set(name,null); set(on,false)
    }
    flags=def?.flags??0
    set('cutoff',[-1,8/256,136/256,251/256][(flags>>12)&3])
    set('flatLight',!!(flags&64))
    set('iron',/iron/i.test(def?.shader??'') && !def.maps.some(m=>m.slot==='specular'))
    set('gloss',new T.Vector4(...(def?.specular??[1,0,0,0])))
    set('green',false)
    material()
  }
  function paint(slot,pixels,width,height){
    if(!slots[slot])return
    const [name,on]=slots[slot]
    const tex=new T.DataTexture(pixels,width,height)
    tex.wrapS=tex.wrapT=T.RepeatWrapping
    tex.generateMipmaps=true
    tex.minFilter=T.LinearMipmapLinearFilter
    tex.magFilter=T.LinearFilter
    tex.needsUpdate=true
    set(name,tex); set(on,true)
    if(slot==='normal')set('green',greenNormal(pixels))
    draw()
  }
  return {mat,material,configure,paint}
}
