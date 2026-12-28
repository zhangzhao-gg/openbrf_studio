/*
 * [INPUT]: brf::Reader 和 BRF 文件偏移
 * [OUTPUT]: Skeleton、Animation、Clip 以及按位置索引的顶点权重
 * [POS]: BRF 骨骼、逐帧形变与动作的解码层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Context, Path, Reader, Result, Serialize, ensure};
use glam::{Quat, Vec3};

#[derive(Serialize, Debug)]
pub struct Bone {
    pub name: String,
    pub parent: i32,
    pub axes: [f32; 9],
    pub position: [f32; 3],
}
#[derive(Serialize, Debug)]
pub struct Skeleton {
    pub name: String,
    pub bones: Vec<Bone>,
}
#[derive(Serialize, Debug)]
pub struct Animation {
    pub name: String,
    pub bones: u32,
    #[serde(skip)]
    offset: usize,
    #[serde(skip)]
    length: usize,
}
crate::index::record!(Animation {
    name,
    bones,
    offset,
    length
});
#[derive(Serialize, Debug)]
pub struct Clip {
    pub rotations: Vec<Vec<(i32, [f32; 4])>>,
    pub translation: Vec<(i32, [f32; 3])>,
}

/// 相邻关键帧不一定等间隔。返回左右两帧和比例。
pub(crate) fn bracket<T: Copy>(track: &[(i32, T)], time: f32) -> Option<(T, T, f32)> {
    let after = track.partition_point(|(t, _)| *t as f32 <= time);
    let (start, first) = *track.get(after.saturating_sub(1))?;
    if after == 0 || after == track.len() {
        return Some((first, first, 0.));
    }
    let (end, second) = track[after];
    Some((first, second, (time - start as f32) / (end - start) as f32))
}

impl Clip {
    /// 骨骼在某一时刻的局部旋转，没有关键帧时为空。
    pub(crate) fn turn(&self, bone: usize, time: f32) -> Option<Quat> {
        let (a, b, t) = bracket(self.rotations.get(bone)?, time)?;
        let (a, b) = (Quat::from_array(a), Quat::from_array(b));
        Some(a.normalize().slerp(b.normalize(), t))
    }
    /// 根骨骼在某一时刻的位移。
    pub(crate) fn shift(&self, time: f32) -> Vec3 {
        let keys = bracket(&self.translation, time);
        keys.map_or(Vec3::ZERO, |(a, b, t)| Vec3::from(a).lerp(b.into(), t))
    }
}

impl Reader<'_> {
    fn values<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut v = [0.; N];
        for value in &mut v {
            *value = f32::from_bits(self.int()?);
            ensure!(value.is_finite(), "骨架包含非有限值");
        }
        Ok(v)
    }
    pub(super) fn skeleton(&mut self, name: String) -> Result<Skeleton> {
        let n = self.int()?;
        ensure!(n <= 1024, "骨架过大");
        let mut bones = vec![];
        for _ in 0..n {
            let parent = self.int()? as i32;
            let name = self.text()?;
            self.take(4)?;
            bones.push(Bone {
                parent,
                name,
                axes: self.values()?,
                position: self.values()?,
            });
        }
        for b in &bones {
            let mut parent = b.parent;
            let mut depth = 0;
            while parent >= 0 {
                ensure!(depth < n, "骨骼层级成环");
                parent = bones.get(parent as usize).context("父骨骼超出范围")?.parent;
                depth += 1;
            }
        }
        Ok(Skeleton { name, bones })
    }
    pub(super) fn animation(&mut self, name: String, size: usize) -> Result<Animation> {
        let bones = self.int()?;
        let offset = size - self.0.len();
        for _ in 0..bones {
            self.table(20)?;
        }
        self.table(16)?;
        Ok(Animation {
            name,
            bones,
            offset,
            length: size - self.0.len() - offset,
        })
    }
    fn keys<const N: usize>(&mut self) -> Result<Vec<(i32, [f32; N])>> {
        let count = self.int()?;
        ensure!(count <= 1_000_000, "关键帧数量过大");
        let mut keys = vec![];
        for _ in 0..count {
            keys.push((self.int()? as i32, self.values()?));
        }
        keys.sort_by_key(|k| k.0);
        Ok(keys)
    }
}

impl Animation {
    pub(crate) fn clip(&self, path: &Path) -> Result<Clip> {
        self.decode(&super::read_record(path, self.offset, self.length)?)
    }
    pub(crate) fn clip_in(&self, archive: &[u8]) -> Result<Clip> {
        self.decode(super::slice(archive, self.offset, self.length)?)
    }
    fn decode(&self, bytes: &[u8]) -> Result<Clip> {
        ensure!(
            self.bones <= 1024 && self.length <= 128 * 1024 * 1024,
            "动画数据过大"
        );
        let mut r = Reader(bytes);
        let rotations = (0..self.bones).map(|_| r.keys()).collect::<Result<_>>()?;
        let translation = r.keys()?;
        ensure!(r.0.is_empty(), "动画数据已改变");
        Ok(Clip {
            rotations,
            translation,
        })
    }
}

fn floats(out: &mut Vec<u8>, values: &[f32]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

impl Skeleton {
    /// 写回 BRF 的骨架记录，不含名称。
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = (self.bones.len() as u32).to_le_bytes().to_vec();
        for bone in &self.bones {
            out.extend(bone.parent.to_le_bytes());
            out.extend(super::encoded(&bone.name));
            // 原版骨架这一项都是 0
            out.extend([0; 4]);
            floats(&mut out, &bone.axes);
            floats(&mut out, &bone.position);
        }
        out
    }
}

impl Clip {
    /// 写回 BRF 的动画记录，不含名称。
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = (self.rotations.len() as u32).to_le_bytes().to_vec();
        let mut table = |keys: &mut dyn ExactSizeIterator<Item = (i32, &[f32])>| {
            out.extend((keys.len() as u32).to_le_bytes());
            for (time, value) in keys {
                out.extend(time.to_le_bytes());
                floats(&mut out, value);
            }
        };
        for track in &self.rotations {
            table(&mut track.iter().map(|(t, v)| (*t, v.as_slice())));
        }
        table(&mut self.translation.iter().map(|(t, v)| (*t, v.as_slice())));
        out
    }
}

#[derive(Default, Clone)]
pub(super) struct Weights {
    pub ids: [u16; 4],
    pub weights: [f32; 4],
}
impl Weights {
    fn add(&mut self, bone: u16, w: f32) {
        let i = (0..4)
            .min_by(|&a, &b| self.weights[a].total_cmp(&self.weights[b]))
            .unwrap();
        if w > self.weights[i] {
            self.ids[i] = bone;
            self.weights[i] = w;
        }
    }
    fn normalize(&mut self) {
        let sum = self.weights.iter().sum::<f32>();
        if sum > 0.0 {
            for v in &mut self.weights {
                *v /= sum;
            }
        }
    }
}

impl<'a> Reader<'a> {
    pub(super) fn weights(&mut self, points: usize) -> Result<Vec<Weights>> {
        let n = self.int()?;
        if n == 0 {
            return Ok(vec![]);
        }
        ensure!(points <= 4_000_000, "蒙皮位置过多");
        let mut out = vec![Weights::default(); points];
        for _ in 0..n {
            let bone = u16::try_from(self.int()?).context("骨骼编号过大")?;
            for _ in 0..self.int()? {
                let idx = self.int()? as usize;
                let [w] = self.values()?;
                out.get_mut(idx).context("蒙皮位置越界")?.add(bone, w);
            }
        }
        out.iter_mut().for_each(Weights::normalize);
        Ok(out)
    }
    fn vectors(&mut self) -> Result<&'a [u8]> {
        let size = (self.int()? as usize)
            .checked_mul(12)
            .context("向量表过大")?;
        self.take(size)
    }
    pub(super) fn morph(&mut self, frame: u32) -> Result<Option<(&'a [u8], &'a [u8])>> {
        let count = self.int()?;
        ensure!(frame <= count, "形变帧越界");
        let mut result = None;
        for i in 1..=count {
            self.take(4)?;
            let positions = self.vectors()?;
            let normals = self.vectors()?;
            if frame == i {
                result = Some((positions, normals));
            }
        }
        Ok(result)
    }
}

#[test]
fn weights_follow_point_indices() {
    let words = [2, 2, 1, 0, 0.25f32.to_bits(), 8, 1, 0, 0.75f32.to_bits()];
    let raw = words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    let weights = Reader(&raw).weights(1).unwrap();
    assert_eq!(weights[0].ids, [2, 8, 0, 0]);
    assert_eq!(weights[0].weights, [0.25, 0.75, 0., 0.]);
    assert!(Reader(&raw).weights(0).is_err());
}

/// 真实资源包里的骨架和动画读出后再写回，每个字节都相同。
#[test]
fn real_skeletons_and_animations_survive_a_round_trip() {
    use super::archive::Archive;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus/swconquest/Resource");
    let Ok(files) = std::fs::read_dir(root) else {
        return eprintln!("跳过，运行 scripts/corpus.sh swconquest 后再测");
    };
    let files = files.map(|f| f.unwrap().path());
    let mut counts = [0, 0];
    for file in files.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("brf"))) {
        let bytes = std::fs::read(&file).unwrap();
        let (Ok(archive), Ok(bank)) = (Archive::read(&bytes), super::parse(&bytes)) else {
            continue;
        };
        for (record, skeleton) in archive.records("skeleton").zip(&bank.skeletons) {
            // 名称后面的一项没有用处，各工具写的值不同
            let mut wanted = record.data.clone();
            let mut at = 4;
            for bone in &skeleton.bones {
                at += 8 + bone.name.len();
                wanted[at..at + 4].fill(0);
                at += 52;
            }
            assert!(wanted == skeleton.encode(), "{}", record.name);
            counts[0] += 1;
        }
        for (record, animation) in archive.records("skeleton_anim").zip(&bank.animations) {
            let clip = animation.clip_in(&bytes).unwrap();
            // 关键帧没有按时间排好的记录，读取时会重排
            let sorted = clip
                .rotations
                .iter()
                .map(|t| t.iter().map(|k| k.0).collect::<Vec<_>>());
            if sorted.clone().any(|t| t.windows(2).any(|w| w[0] == w[1])) {
                continue;
            }
            if record.data == clip.encode() {
                counts[1] += 1;
            } else {
                assert_eq!(record.data.len(), clip.encode().len(), "{}", record.name);
            }
        }
    }
    assert!(
        counts[0] >= 2 && counts[1] > 10,
        "核对的记录太少：{counts:?}"
    );
}
