/*
 * [INPUT]: Catalog、网格编号或已组合的穿戴方案、动作与骑乘状态
 * [OUTPUT]: Scene，包含几何、材质、贴图与每个部件的世界矩阵
 * [POS]: 资源库与 GPU 渲染器之间的场景装配，桌面与出图共用
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    marks::Marks,
    rig::{Rig, carried},
};
use crate::{
    Catalog, Clip, Geometry, dds, parallel,
    warband::{Outfit, Selection},
};
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Vec3};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

/// 文件坐标到视图的变换。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Orientation {
    #[default]
    Standard,
    Helmet,
    Side,
}

impl Orientation {
    pub(super) fn matrix(self) -> Mat4 {
        match self {
            Self::Standard => Mat4::from_cols_array(&[
                -1., 0., 0., 0., 0., 0., 1., 0., 0., 1., 0., 0., 0., 0., 0., 1.,
            ]),
            Self::Helmet => Mat4::IDENTITY,
            Self::Side => Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2),
        }
    }
}

/// 尚未写入的修改，只影响预览。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Draft {
    /// 网格改用的材质名，以及同名定义中的第几份。
    pub material: Option<(usize, String, usize)>,
    /// 网格的一个材质通道改用另一张贴图，`none` 表示清空。
    pub map: Option<(usize, String, String)>,
    /// 网格的缩放、位移和旋转角度。
    pub transform: Option<(usize, f32, [f32; 3], [f32; 3])>,
}

/// 贴图的查看方式。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Channel {
    #[default]
    Rgba,
    Rgb,
    Red,
    Green,
    Blue,
    Alpha,
}

pub(super) struct Look {
    pub flags: u32,
    pub gloss: [f32; 4],
    pub iron: bool,
    pub diffuse: Option<PathBuf>,
    pub normal: Option<PathBuf>,
    pub specular: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Bones {
    Human,
    Horse,
}

pub(super) struct Piece {
    /// 资源库中的网格编号，拾取与属性栏用它定位。
    pub mesh: usize,
    pub geometry: Arc<Geometry>,
    pub look: Option<Look>,
    pub tint: Vec3,
    pub mirror: bool,
    skin: Option<Bones>,
    anchor: Option<(Bones, usize, Mat4)>,
}

struct Body {
    human: Option<Rig>,
    horse: Option<Rig>,
    scale: f32,
    mounted: bool,
}

/// 一名角色，或共用文件坐标的一组网格。
pub struct Scene {
    pub(super) pieces: Vec<Piece>,
    pub(super) images: HashMap<PathBuf, Arc<dds::Texture>>,
    body: Option<Body>,
    bounds: Option<(Vec3, Vec3)>,
    pub orientation: Orientation,
    /// 武器等非穿戴物品从斜上方取景。
    pub oblique: bool,
    /// 单独查看的物品按轮廓取景。
    pub item: bool,
    /// 立在地面上。平铺的贴图不显示地面网格。
    pub ground: bool,
    /// 与手持武器相称的默认动作。
    pub action: &'static str,
    /// 正在使用的骨架在资源库中的编号。
    pub skeleton: Option<usize>,
    pub marks: Marks,
    pub warnings: Vec<String>,
}

/// 一段已解析的动作。
pub struct Motion {
    pub clip: Clip,
    pub start: i32,
    pub end: i32,
    pub seconds: f32,
}

fn tangents(g: &mut Geometry) {
    let n = g.positions.len() / 3;
    let at = |v: &[f32], i: usize| Vec3::from_slice(&v[i * 3..]);
    let (mut along, mut across) = (vec![Vec3::ZERO; n], vec![Vec3::ZERO; n]);
    for face in g.indices.chunks(3) {
        let [a, b, c] = [face[0], face[1], face[2]].map(|i| i as usize);
        let uv = |i: usize| glam::Vec2::from_slice(&g.uv[i * 2..]);
        let (e1, e2) = (
            at(&g.positions, b) - at(&g.positions, a),
            at(&g.positions, c) - at(&g.positions, a),
        );
        let (d1, d2) = (uv(b) - uv(a), uv(c) - uv(a));
        let r = 1. / (d1.x * d2.y - d2.x * d1.y);
        if !r.is_finite() {
            continue;
        }
        let s = (e1 * d2.y - e2 * d1.y) * r;
        let t = (e2 * d1.x - e1 * d2.x) * r;
        for i in [a, b, c] {
            along[i] += s;
            across[i] += t;
        }
    }
    g.tangents = (0..n)
        .flat_map(|i| {
            let normal = at(&g.normals, i);
            let t = (along[i] - normal * normal.dot(along[i])).normalize_or_zero();
            let side = if normal.cross(along[i]).dot(across[i]) < 0. {
                -1.
            } else {
                1.
            };
            [t.x, t.y, t.z, side]
        })
        .collect();
}

// 半张脸的中线存在亚毫米偏移，只在预览副本上焊合镜像缝。
fn weld(g: &mut Geometry) {
    for (p, n) in g.positions.chunks_mut(3).zip(g.normals.chunks_mut(3)) {
        if p[0].abs() <= 0.0008 {
            p[0] = 0.;
            n[0] = 0.;
        }
    }
}

fn color(tint: Option<u32>) -> Vec3 {
    let c = tint.unwrap_or(0xffffff);
    Vec3::new(
        (c >> 16 & 255) as f32,
        (c >> 8 & 255) as f32,
        (c & 255) as f32,
    ) / 255.
}

struct Request {
    mesh: usize,
    frame: u32,
    blend: Vec<(u32, f32)>,
    material: String,
    definition: usize,
    map: Option<(String, String)>,
    transform: Option<(f32, [f32; 3], [f32; 3])>,
    weld: bool,
}

struct Loaded {
    mesh: usize,
    geometry: Arc<Geometry>,
    look: Option<Look>,
}

impl Catalog {
    fn look(&self, r: &Request) -> Option<Look> {
        let source = self.meshes[r.mesh].source;
        let m = self
            .candidates(source, &r.material)
            .into_iter()
            .nth(r.definition)?;
        let path = |slot: &str| {
            let name = match &r.map {
                Some((changed, name)) if changed == slot => name,
                _ => m.maps.iter().find(|map| map.slot == slot)?.name,
            };
            self.texture_path(source, name).cloned()
        };
        let specular = path("specular");
        Some(Look {
            flags: m.flags,
            gloss: m.specular,
            iron: m.shader.to_ascii_lowercase().contains("iron")
                && !m.maps.iter().any(|map| map.slot == "specular"),
            diffuse: path("diffuse"),
            normal: path("normal"),
            specular,
        })
    }

    fn load(&self, requests: &[Request], warnings: &mut Vec<String>) -> Vec<Option<Loaded>> {
        let loaded = parallel::map(requests, |r| {
            let mut g = match r.transform {
                Some((scale, offset, rotate)) => {
                    let m = &self.meshes[r.mesh];
                    let path = &self.summary.archives[m.source].path;
                    m.record.transformed(path, scale, offset, rotate)?
                }
                None => self.preview_geometry(r.mesh, r.frame, &r.blend)?,
            };
            ensure!(!g.indices.is_empty(), "空网格");
            if g.tangents.is_empty() {
                tangents(&mut g);
            }
            if r.weld {
                weld(&mut g);
            }
            Ok::<_, anyhow::Error>(Loaded {
                mesh: r.mesh,
                geometry: Arc::new(g),
                look: self.look(r),
            })
        });
        loaded
            .into_iter()
            .zip(requests)
            .map(|(part, r)| {
                let name = &self.meshes[r.mesh].record.name;
                match part {
                    Ok(part) => {
                        if part.look.is_none() {
                            warnings.push(format!("{name} · 缺少材质 {}", r.material));
                        }
                        Some(part)
                    }
                    Err(e) => {
                        warnings.push(format!("{name} · {e}"));
                        None
                    }
                }
            })
            .collect()
    }

    fn images(
        &self,
        pieces: &[Piece],
        warnings: &mut Vec<String>,
    ) -> HashMap<PathBuf, Arc<dds::Texture>> {
        let mut paths: Vec<_> = pieces
            .iter()
            .filter_map(|p| p.look.as_ref())
            .flat_map(|l| [&l.diffuse, &l.normal, &l.specular])
            .flatten()
            .collect();
        paths.sort_unstable();
        paths.dedup();
        let read = parallel::map(&paths, |p| dds::Surface::open(p)?.texture());
        paths
            .iter()
            .zip(read)
            .filter_map(|(path, image)| match image {
                Ok(image) => Some(((*path).clone(), Arc::new(image))),
                Err(e) => {
                    warnings.push(format!("{} · {e}", crate::filename(path)));
                    None
                }
            })
            .collect()
    }

    /// 按文件坐标合看一组网格。
    pub fn mesh_scene(&self, ids: &[usize]) -> Result<Scene> {
        self.mesh_scene_with(ids, &Draft::default())
    }

    /// 合看网格，并套用尚未写入的修改。
    pub fn mesh_scene_with(&self, ids: &[usize], draft: &Draft) -> Result<Scene> {
        let requests = ids
            .iter()
            .map(|&mesh| {
                let record = &self.meshes.get(mesh).context("无此网格")?.record;
                let material = draft.material.as_ref().filter(|m| m.0 == mesh);
                let map = draft.map.as_ref().filter(|m| m.0 == mesh);
                Ok(Request {
                    mesh,
                    frame: 0,
                    blend: vec![],
                    material: material.map_or(&record.material, |m| &m.1).clone(),
                    definition: material.map_or(0, |m| m.2),
                    map: map.map(|m| (m.1.clone(), m.2.clone())),
                    transform: draft
                        .transform
                        .filter(|t| t.0 == mesh)
                        .map(|t| (t.1, t.2, t.3)),
                    weld: false,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut warnings = vec![];
        let pieces: Vec<_> = self
            .load(&requests, &mut warnings)
            .into_iter()
            .flatten()
            .map(|p| Piece {
                mesh: p.mesh,
                geometry: p.geometry,
                look: p.look,
                tint: Vec3::ONE,
                mirror: false,
                skin: None,
                anchor: None,
            })
            .collect();
        ensure!(!pieces.is_empty(), "没有可绘制的三角面");
        // 首帧所有位置点都参与范围计算，包括未被三角面引用的点。
        let bounds = pieces
            .iter()
            .filter_map(|p| self.meshes[p.mesh].record.bounds.as_ref())
            .map(|b| (Vec3::from(b.min), Vec3::from(b.max)))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        Ok(Scene {
            images: self.images(&pieces, &mut warnings),
            pieces,
            body: None,
            bounds,
            orientation: Orientation::Standard,
            oblique: false,
            item: false,
            ground: true,
            action: "bind",
            skeleton: None,
            marks: Marks::default(),
            warnings,
        })
    }

    /// 把蒙皮网格挂到一副骨架上，之后可以播放动作。省略骨架时按网格判断。
    pub fn rig_scene(&self, ids: &[usize], skeleton: Option<usize>) -> Result<Scene> {
        let mut scene = self.mesh_scene(ids)?;
        let joints = scene.pieces.iter().flat_map(|p| &p.geometry.joints);
        let count = joints.max().map_or(0, |&j| usize::from(j) + 1);
        ensure!(count > 0, "选中的网格没有蒙皮");
        let skeleton = match skeleton {
            Some(id) => &self.skeletons.get(id).context("骨架编号无效")?.record,
            None => self.rig_of(ids, count)?,
        };
        ensure!(
            count <= skeleton.bones.len(),
            "网格用到第 {} 根骨骼，骨架 {} 只有 {} 根",
            count,
            skeleton.name,
            skeleton.bones.len()
        );
        for piece in &mut scene.pieces {
            piece.skin = (!piece.geometry.joints.is_empty()).then_some(Bones::Human);
        }
        let mut all = self.skeletons.iter();
        scene.skeleton = all.position(|s| std::ptr::eq(&s.record, skeleton));
        scene.body = Some(Body {
            human: Some(Rig::new(&skeleton.bones)?),
            horse: None,
            scale: 1.,
            mounted: false,
        });
        Ok(scene)
    }

    /// 把一张贴图平铺成按比例缩放的平面。
    pub fn texture_scene(&self, id: usize, channel: Channel) -> Result<Scene> {
        let image = self.images.get(id).context("贴图编号无效")?;
        let path = image.path.clone().context("未匹配 DDS 文件")?;
        let texture = match channel {
            Channel::Rgba => dds::Surface::open(&path)?.texture()?,
            _ => {
                let mut texture = dds::Surface::open(&path)?.pixels()?;
                for p in texture.bytes.as_chunks_mut::<4>().0 {
                    *p = match channel {
                        Channel::Rgba | Channel::Rgb => [p[0], p[1], p[2], 255],
                        Channel::Red => [p[0], p[0], p[0], 255],
                        Channel::Green => [p[1], p[1], p[1], 255],
                        Channel::Blue => [p[2], p[2], p[2], 255],
                        Channel::Alpha => [p[3], p[3], p[3], 255],
                    };
                }
                texture
            }
        };
        let (w, h) = (texture.width as f32, texture.height as f32);
        let (x, y) = (w / w.max(h) / 2., h / w.max(h) / 2.);
        let geometry = Geometry {
            positions: vec![-x, -y, 0., x, -y, 0., x, y, 0., -x, y, 0.],
            normals: [0., 0., 1.].repeat(4),
            uv: vec![0., 1., 1., 1., 1., 0., 0., 0.],
            colors: vec![255; 12],
            tangents: [1., 0., 0., 1.].repeat(4),
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        // 不受光照，按 alpha 混合
        const FLAT: u32 = 1 << 6 | 1 << 8;
        Ok(Scene {
            pieces: vec![Piece {
                mesh: usize::MAX,
                geometry: Arc::new(geometry),
                look: Some(Look {
                    flags: FLAT,
                    gloss: [1., 0., 0., 0.],
                    iron: false,
                    diffuse: Some(path.clone()),
                    normal: None,
                    specular: None,
                }),
                tint: Vec3::ONE,
                mirror: false,
                skin: None,
                anchor: None,
            }],
            images: HashMap::from([(path, Arc::new(texture))]),
            body: None,
            bounds: Some((Vec3::new(-x, -y, 0.), Vec3::new(x, y, 0.))),
            orientation: Orientation::Helmet,
            oblique: false,
            item: true,
            ground: false,
            action: "bind",
            skeleton: None,
            marks: Marks::default(),
            warnings: vec![],
        })
    }

    /// 兵种或物品的试穿场景。无试穿的物品按静态网格显示。
    pub fn outfit_scene(&self, selection: &Selection, mounted: bool) -> Result<Scene> {
        let outfit = self.outfit(selection)?;
        if outfit.bare {
            ensure!(!outfit.parts.is_empty(), "物品缺少可显示的模型");
            let ids: Vec<_> = outfit.parts.iter().map(|p| p.mesh).collect();
            let mut scene = self.mesh_scene(&ids)?;
            scene.item = true;
            scene.oblique = selection
                .item
                .is_some_and(|i| self.roster.items[i].slot == "other");
            scene.warnings.extend(outfit.warnings);
            return Ok(scene);
        }
        ensure!(
            !mounted || outfit.worn.contains_key("horse"),
            "骑乘需要配备坐骑"
        );
        self.actor(outfit, mounted)
    }

    fn actor(&self, outfit: Outfit, mounted: bool) -> Result<Scene> {
        let held = outfit.worn.get(outfit.hand);
        let action = match held.map(|&i| self.roster.items[i].kind) {
            _ if mounted => "ride_0",
            Some(2) => "stand_single",
            Some(3) => "stand_greatsword",
            Some(4) => "stand_staff",
            Some(9 | 17) => "stand_crossbow",
            _ => "stand",
        };
        let mut warnings = outfit.warnings;
        let skeleton = outfit.skeleton;
        let rig = |i: usize| Rig::new(&self.skeletons[i].record.bones);
        let human = outfit.skeleton.map(rig).transpose()?;
        let horse = self
            .skeletons
            .iter()
            .position(|s| s.record.name.eq_ignore_ascii_case("skel_horse"))
            .filter(|_| outfit.worn.contains_key("horse"))
            .map(rig)
            .transpose()?;
        let requests: Vec<_> = outfit
            .parts
            .iter()
            .map(|p| Request {
                mesh: p.mesh,
                frame: p.frame,
                blend: p.blend.clone(),
                material: p
                    .material
                    .clone()
                    .unwrap_or_else(|| self.meshes[p.mesh].record.material.clone()),
                definition: 0,
                map: None,
                transform: None,
                weld: p.mirror && p.slot == "face",
            })
            .collect();
        let loaded = self.load(&requests, &mut warnings);
        let mut pieces = vec![];
        for (part, loaded) in outfit.parts.iter().zip(loaded) {
            let Some(loaded) = loaded else { continue };
            let (kind, bones) = if part.slot == "horse" {
                (Bones::Horse, horse.as_ref())
            } else {
                (Bones::Human, human.as_ref())
            };
            let place = || -> Result<_> {
                let anchor = if part.carry > 0 {
                    Some(carried(part.carry, part.length)?)
                } else {
                    part.bone.map(|name| (name, Mat4::IDENTITY))
                };
                let anchor = anchor
                    .map(|(name, matrix)| {
                        let bone = bones
                            .and_then(|r| r.bone(name))
                            .with_context(|| format!("未找到挂点 {name}"))?;
                        Ok::<_, anyhow::Error>((kind, bone, matrix))
                    })
                    .transpose()?;
                let joints = &loaded.geometry.joints;
                let count = bones.map_or(0, Rig::len);
                ensure!(
                    joints.iter().all(|&j| usize::from(j) < count),
                    "蒙皮与骨架不匹配"
                );
                Ok((anchor, (!joints.is_empty()).then_some(kind)))
            };
            match place() {
                Ok((anchor, skin)) => pieces.push(Piece {
                    mesh: loaded.mesh,
                    geometry: loaded.geometry,
                    look: loaded.look,
                    tint: color(part.tint),
                    mirror: part.mirror,
                    skin,
                    anchor,
                }),
                Err(e) => {
                    warnings.push(format!("{} · {e}", self.meshes[part.mesh].record.name));
                }
            }
        }
        ensure!(!pieces.is_empty(), "没有可绘制的网格");
        Ok(Scene {
            images: self.images(&pieces, &mut warnings),
            pieces,
            body: Some(Body {
                human,
                horse,
                scale: outfit.scale,
                mounted,
            }),
            bounds: None,
            orientation: Orientation::Standard,
            oblique: false,
            item: false,
            ground: true,
            action,
            skeleton,
            marks: Marks::default(),
            warnings,
        })
    }

    /// 场景里的人物可以播放的动作名，按动作表顺序。
    pub fn playable(&self, scene: &Scene) -> Vec<String> {
        let Some(bones) = scene.bones().0 else {
            return vec![];
        };
        self.roster
            .actions
            .iter()
            .filter(|a| a.name.starts_with("ride_") == scene.mounted())
            .filter(|a| a.variants.iter().any(|s| self.fits(s, bones)))
            .map(|a| a.name.clone())
            .collect()
    }

    /// 动作的每个变体能否用于场景里的人物。
    pub fn variants(&self, scene: &Scene, action: &str) -> Vec<bool> {
        let (Some(bones), Some(row)) = (
            scene.bones().0,
            self.roster.actions.iter().find(|a| a.name == action),
        ) else {
            return vec![];
        };
        row.variants.iter().map(|s| self.fits(s, bones)).collect()
    }

    fn fits(&self, row: &crate::warband::Sequence, bones: usize) -> bool {
        row.seconds > 0.
            && row
                .clip
                .is_some_and(|c| self.animations[c].record.bones as usize == bones)
    }

    /// 材质通道引用的贴图条目。
    pub fn image_named(&self, source: usize, name: &str) -> Option<usize> {
        self.sequence(name).or_else(|| {
            let path = self.texture_path(source, name)?;
            self.images
                .iter()
                .position(|i| i.path.as_ref() == Some(path))
        })
    }

    /// 动作表中与骨架匹配的一段。未指定变体时取第一段可用的。
    pub fn motion(&self, name: &str, bones: usize, variant: Option<usize>) -> Result<Motion> {
        let rows = self
            .roster
            .actions
            .iter()
            .find(|a| a.name == name)
            .map_or(&[][..], |a| &a.variants);
        let fits = |s: &&crate::warband::Sequence| self.fits(s, bones);
        let row = match variant {
            Some(i) => rows.get(i).filter(fits),
            None => rows.iter().find(fits),
        };
        let row = row.with_context(|| match variant {
            Some(i) => format!("无法加载动作 {name} 变体 {i}"),
            None => format!("无法加载动作 {name}"),
        })?;
        Ok(Motion {
            clip: self.clip(row.clip.context("动作缺少轨道")?)?,
            start: row.start,
            end: row.end,
            seconds: row.seconds,
        })
    }
}

impl Scene {
    pub fn is_actor(&self) -> bool {
        self.body.is_some()
    }
    pub fn mounted(&self) -> bool {
        self.body.as_ref().is_some_and(|b| b.mounted)
    }
    /// 人物与坐骑骨架的骨骼数，用来挑选匹配的动作。
    pub fn bones(&self) -> (Option<usize>, Option<usize>) {
        self.body.as_ref().map_or((None, None), |b| {
            (
                b.human.as_ref().map(Rig::len),
                b.horse.as_ref().map(Rig::len),
            )
        })
    }

    /// 按动作名摆好人物与坐骑。未指定动作时依次尝试默认动作、站立和绑定姿势。
    pub fn act(
        &mut self,
        catalog: &Catalog,
        action: Option<&str>,
        variant: Option<usize>,
        phase: f32,
    ) -> Result<()> {
        let (Some(human), _) = self.bones() else {
            return Ok(());
        };
        let name = action.unwrap_or(self.action);
        let mut chosen = None;
        for name in [name, "stand"] {
            if name == "bind" {
                break;
            }
            match catalog.motion(name, human, variant) {
                Ok(motion) => {
                    chosen = Some((name, motion));
                    break;
                }
                Err(e) if action.is_some() || variant.is_some() => return Err(e),
                Err(e) => self.warnings.push(e.to_string()),
            }
        }
        let steed = chosen
            .as_ref()
            .and_then(|(name, _)| self.steed(catalog, name));
        self.pose(chosen.as_ref().map(|c| &c.1), steed.as_ref(), phase)
    }

    fn steed(&mut self, catalog: &Catalog, action: &str) -> Option<Motion> {
        let bones = self.bones().1.filter(|_| self.mounted())?;
        let gait = action
            .strip_prefix("ride_")
            .filter(|n| matches!(*n, "1" | "2" | "3" | "4"))
            .map_or("horse_stand".into(), |n| format!("horse_pace_{n}"));
        catalog
            .motion(&gait, bones, None)
            .map_err(|e| self.warnings.push(e.to_string()))
            .ok()
    }

    /// 人物与坐骑在同一动作下的轨道，供连续播放。
    pub fn motions(
        &mut self,
        catalog: &Catalog,
        action: &str,
        variant: Option<usize>,
    ) -> (Option<Motion>, Option<Motion>) {
        let (Some(bones), true) = (self.bones().0, action != "bind") else {
            return (None, None);
        };
        match catalog.motion(action, bones, variant) {
            Ok(motion) => (Some(motion), self.steed(catalog, action)),
            Err(e) => {
                self.warnings.push(e.to_string());
                (None, None)
            }
        }
    }

    /// 把两套骨架摆到动作的同一进度，`phase` 取 0 到 1。
    pub fn pose(
        &mut self,
        human: Option<&Motion>,
        horse: Option<&Motion>,
        phase: f32,
    ) -> Result<()> {
        let Some(body) = &mut self.body else {
            return Ok(());
        };
        for (rig, motion) in [(&mut body.human, human), (&mut body.horse, horse)] {
            if let Some(rig) = rig {
                let time = motion.map_or(0., |m| m.start as f32 + (m.end - m.start) as f32 * phase);
                rig.pose(motion.map(|m| &m.clip), time)?;
            }
        }
        Ok(())
    }

    /// 人物或所选骨架，以及它的缩放。
    pub(super) fn rig(&self) -> Option<(&Rig, f32)> {
        let body = self.body.as_ref()?;
        Some((body.human.as_ref()?, body.scale))
    }

    /// 选中的骨骼对部件的影响：负数表示不着色，999 表示完全不受影响，1000 表示整个跟着它动，
    /// 其余是按权重着色的骨骼编号。
    pub(super) fn heat(&self, piece: &Piece) -> f32 {
        let Some(bone) = self.marks.selected.filter(|_| self.marks.bones) else {
            return -1.;
        };
        match (piece.skin, piece.anchor) {
            (Some(Bones::Human), _) => bone as f32,
            (None, Some((Bones::Human, at, _))) if at == bone => 1000.,
            _ => 999.,
        }
    }

    /// 骨骼调色板。人物在前，坐骑在后。
    pub(super) fn palettes(&self) -> [Vec<Mat4>; 2] {
        let take = |rig: Option<&Rig>| rig.map_or(vec![], |r| r.palette().collect());
        let body = self.body.as_ref();
        [
            take(body.and_then(|b| b.human.as_ref())),
            take(body.and_then(|b| b.horse.as_ref())),
        ]
    }

    pub(super) fn visible(&self, piece: &Piece) -> bool {
        self.body.as_ref().is_none_or(|b| {
            b.mounted
                || piece.skin != Some(Bones::Horse)
                    && !matches!(piece.anchor, Some((Bones::Horse, ..)))
        })
    }

    pub(super) fn palette_index(piece: &Piece) -> usize {
        usize::from(piece.skin == Some(Bones::Horse))
    }

    pub(super) fn is_skinned(piece: &Piece) -> bool {
        piece.skin.is_some()
    }

    /// 部件到世界空间的矩阵。
    pub(super) fn world(&self, piece: &Piece) -> Mat4 {
        let base = self.orientation.matrix();
        let Some(body) = &self.body else { return base };
        let horse =
            piece.skin == Some(Bones::Horse) || matches!(piece.anchor, Some((Bones::Horse, ..)));
        let scale = if horse { 1. } else { body.scale };
        let place = piece.anchor.map_or(Mat4::IDENTITY, |(kind, bone, matrix)| {
            let rig = if kind == Bones::Horse {
                &body.horse
            } else {
                &body.human
            };
            rig.as_ref().map_or(matrix, |r| r.world[bone] * matrix)
        });
        base * Mat4::from_scale(Vec3::splat(scale)) * place
    }

    /// 当前姿态下全部可见顶点的世界坐标，取景与拾取共用。
    pub(super) fn vertices(&self, mut emit: impl FnMut(Vec3)) {
        let palettes = self.palettes();
        for piece in self.pieces.iter().filter(|p| self.visible(p)) {
            let world = self.world(piece);
            let palette = &palettes[Self::palette_index(piece)];
            for i in 0..piece.geometry.positions.len() / 3 {
                let p = posed(piece, palette, i);
                emit(world.transform_point3(p));
                if piece.mirror {
                    emit(world.transform_point3(p * Vec3::new(-1., 1., 1.)));
                }
            }
        }
    }

    pub(super) fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// 射线命中的最近部件，返回网格编号。
    pub fn pick(&self, origin: Vec3, direction: Vec3) -> Option<usize> {
        let palettes = self.palettes();
        let mut best: Option<(f32, usize)> = None;
        for piece in self.pieces.iter().filter(|p| self.visible(p)) {
            let palette = &palettes[Self::palette_index(piece)];
            let flips: &[f32] = if piece.mirror { &[1., -1.] } else { &[1.] };
            for &flip in flips {
                let inverse =
                    (self.world(piece) * Mat4::from_scale(Vec3::new(flip, 1., 1.))).inverse();
                let (o, d) = (
                    inverse.transform_point3(origin),
                    inverse.transform_vector3(direction),
                );
                for face in piece.geometry.indices.chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| posed(piece, palette, face[k] as usize));
                    if let Some(t) = hit(o, d, a, b, c)
                        && best.is_none_or(|(d, _)| t < d)
                    {
                        best = Some((t, piece.mesh));
                    }
                }
            }
        }
        best.map(|(_, mesh)| mesh)
    }
}

// 与顶点着色器使用同一组矩阵。
fn posed(piece: &Piece, palette: &[Mat4], i: usize) -> Vec3 {
    let g = &piece.geometry;
    let rest = Vec3::from_slice(&g.positions[i * 3..]);
    if piece.skin.is_none() {
        return rest;
    }
    let (mut sum, mut total) = (Vec3::ZERO, 0.);
    for k in i * 4..i * 4 + 4 {
        let w = g.weights[k];
        if w > 0. {
            total += w;
            sum += palette[usize::from(g.joints[k])].transform_point3(rest) * w;
        }
    }
    if total > 0. { sum } else { rest }
}

fn hit(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let m = Mat3::from_cols(-d, b - a, c - a);
    let det = m.determinant();
    if det.abs() < 1e-12 {
        return None;
    }
    let v = m.inverse() * (o - a);
    (v.x > 0. && v.y >= 0. && v.z >= 0. && v.y + v.z <= 1.).then_some(v.x)
}
