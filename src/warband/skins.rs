/*
 * [INPUT]: skins.txt 中的体型、脸部材质与滑块范围
 * [OUTPUT]: Skin、Face 及可用的部件与材质
 * [POS]: 战团角色外观的基础定义
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{path::Path, str::SplitWhitespace};

#[derive(Debug, Serialize)]
pub struct Face {
    pub material: String,
    pub tint: u32,
    pub hairs: Vec<String>,
    pub colors: Vec<u32>,
}

#[derive(Debug, Serialize)]
pub struct Skin {
    pub name: String,
    pub flags: u32,
    pub body: String,
    pub calf: String,
    pub hand: String,
    pub head: String,
    pub shapes: Vec<super::Shape>,
    pub hair: Vec<String>,
    pub beard: Vec<String>,
    pub hair_materials: Vec<String>,
    pub beard_materials: Vec<String>,
    pub faces: Vec<Face>,
    /// 声音种类和声音名。
    pub voices: Vec<(u32, String)>,
    pub skeleton: String,
    pub scale: f32,
    /// 受伤时的两种血迹粒子编号。
    pub blood: [i32; 2],
}

struct Tokens<'a>(SplitWhitespace<'a>);
impl<'a> Tokens<'a> {
    fn word(&mut self) -> Result<&'a str> {
        self.0.next().context("皮肤记录截断")
    }
    fn text(&mut self) -> Result<String> {
        Ok(self.word()?.into())
    }
    fn n(&mut self) -> Result<usize> {
        let v = self.word()?.parse()?;
        ensure!(v <= 65536, "皮肤记录数异常");
        Ok(v)
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        if n > 0 {
            self.0.nth(n - 1).context("皮肤记录不完整")?;
        }
        Ok(())
    }
    fn list(&mut self) -> Result<Vec<String>> {
        (0..self.n()?).map(|_| self.text()).collect()
    }
    fn shape(&mut self) -> Result<super::Shape> {
        let name = self.text()?;
        let time = self.word()?.parse()?;
        self.skip(1)?;
        let min: f32 = self.word()?.parse()?;
        let max: f32 = self.word()?.parse()?;
        ensure!(
            min.is_finite() && max.is_finite() && (max - min).is_finite(),
            "无效面部滑块范围"
        );
        self.skip(1)?;
        Ok(super::Shape {
            name,
            time,
            min,
            max,
        })
    }
    fn face(&mut self) -> Result<Face> {
        let material = self.text()?;
        let tint = self.word()?.parse::<i64>()? as u32;
        let (h, c) = (self.n()?, self.n()?);
        let hairs = (0..h).map(|_| self.text()).collect::<Result<_>>()?;
        let colors = (0..c)
            .map(|_| Ok(self.word()?.parse::<i64>()? as u32))
            .collect::<Result<_>>()?;
        Ok(Face {
            material,
            tint,
            hairs,
            colors,
        })
    }
    fn skin(&mut self) -> Result<Skin> {
        let name = self.text()?;
        let flags = self.word()?.parse()?;
        let (body, calf, hand, head) = (self.text()?, self.text()?, self.text()?, self.text()?);
        let shapes = (0..self.n()?)
            .map(|_| self.shape())
            .collect::<Result<_>>()?;
        let (hair, beard, hair_materials, beard_materials) =
            (self.list()?, self.list()?, self.list()?, self.list()?);
        let faces = (0..self.n()?).map(|_| self.face()).collect::<Result<_>>()?;
        let voices = (0..self.n()?)
            .map(|_| Ok((self.word()?.parse()?, self.text()?)))
            .collect::<Result<_>>()?;
        let skeleton = self.text()?;
        let scale: f32 = self.word()?.parse()?;
        ensure!(scale.is_finite() && scale > 0.0, "皮肤比例异常");
        let blood = [self.word()?.parse()?, self.word()?.parse()?];
        for _ in 0..self.n()? {
            self.skip(2)?;
            let pairs = self.n()?;
            self.skip(2 * pairs)?;
        }
        Ok(Skin {
            name,
            flags,
            body,
            calf,
            hand,
            head,
            shapes,
            hair,
            beard,
            hair_materials,
            beard_materials,
            faces,
            voices,
            skeleton,
            scale,
            blood,
        })
    }
}
pub(super) fn load(root: &Path) -> Result<Vec<Skin>> {
    let data = super::tables::read(&root.join("skins.txt"))?;
    let mut t = Tokens(data.split_whitespace());
    ensure!(
        t.word()? == "skins_file" && t.word()? == "version" && t.word()? == "1",
        "需要 skins_file version 1"
    );
    let n = t.n()?;
    // 原版最多 16 个，WSE2 取消了这个限制
    ensure!(n <= 256, "超过 256 个皮肤定义");
    (0..n)
        .map(|i| t.skin().with_context(|| format!("第 {i} 号皮肤")))
        .collect()
}
