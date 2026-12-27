/*
 * [INPUT]: 场景的顶点范围与指针位移
 * [OUTPUT]: Camera 的取景、环绕、平移和投影矩阵
 * [POS]: 桌面视口与出图共用的镜头
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::Scene;
use glam::{Mat4, Quat, Vec2, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub eye: Vec3,
    fov: f32,
    near: f32,
    far: f32,
    pub aspect: f32,
    range: (f32, f32),
}

impl Camera {
    pub fn new(aspect: f32) -> Self {
        Self {
            target: Vec3::ZERO,
            eye: Vec3::Z * 3.,
            fov: 60.,
            near: 0.02,
            far: 20.,
            aspect,
            range: (0.1, 18.),
        }
    }
}

impl Camera {
    pub(super) fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye, self.target, self.up())
    }
    pub(super) fn projection(&self) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(
            self.fov.to_radians(),
            self.aspect,
            self.near,
            self.far,
        )
    }

    /// 正对平铺的贴图，让一个纹素占一个像素。`texels` 是贴图长边，`pixels` 是视口高度。
    pub fn exact(&mut self, texels: f32, pixels: f32) {
        let tan = (self.fov.to_radians() / 2.).tan();
        let away = (self.eye - self.target).normalize_or(Vec3::Z);
        let distance = pixels / (2. * tan * texels);
        self.range.0 = self.range.0.min(distance);
        self.range.1 = self.range.1.max(distance);
        self.near = self.near.min(distance / 2.);
        self.far = self.far.max(distance * 2.);
        self.eye = self.target + away * distance;
    }

    // 正上或正下方看时改用 Z 轴定向。
    fn up(&self) -> Vec3 {
        let d = (self.target - self.eye).normalize_or(Vec3::NEG_Z);
        if d.y.abs() > 0.9999 {
            Vec3::NEG_Z
        } else {
            Vec3::Y
        }
    }

    fn rotation(&self) -> Quat {
        Quat::from_mat4(&self.view().inverse())
    }

    // 分别计算能容下所有顶点的四个视锥侧面，保留透视深度。
    fn fit(&mut self, scenes: &[&Scene], fill: f32) {
        let rotation = self.rotation();
        let inverse = rotation.inverse();
        let y = (self.fov.to_radians() / 2.).tan() * fill;
        let x = y * self.aspect;
        let mut low = Vec3::INFINITY;
        let mut high = Vec3::NEG_INFINITY;
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut bottom, mut top) = (f32::INFINITY, f32::NEG_INFINITY);
        for scene in scenes {
            scene.vertices(|p| {
                let p = inverse * p;
                left = left.min(p.x - x * p.z);
                right = right.max(p.x + x * p.z);
                bottom = bottom.min(p.y - y * p.z);
                top = top.max(p.y + y * p.z);
                low = low.min(p);
                high = high.max(p);
            });
        }
        if !high.z.is_finite() {
            return;
        }
        let center = (high.z + low.z) / 2.;
        self.target = rotation * Vec3::new((left + right) / 2., (top + bottom) / 2., center);
        let z = ((right - left) / (2. * x))
            .max((top - bottom) / (2. * y))
            .max(high.z + self.near * 2.);
        let distance = z - center;
        self.eye = self.target + rotation * Vec3::Z * distance;
        self.range.1 = self.range.1.max(distance * 4.);
        self.far = self.far.max(distance * 5.);
    }

    /// 回到初始视角。`angle` 为绕竖轴的角度，`origin` 时以文件原点为中心。
    pub fn frame(&mut self, scenes: &[&Scene], angle: f32, origin: bool) {
        let Some(first) = scenes.first() else { return };
        let turn = Quat::from_rotation_y(angle.to_radians());
        if first.is_actor() {
            let mounted = scenes.iter().any(|s| s.mounted());
            let height = if mounted { 1.35 } else { 1.03 };
            let distance = (if mounted { 4.25f32 } else { 2.99 }).max(1.35 / self.aspect);
            (self.fov, self.near, self.far) = (48., 0.01, 100.);
            self.range = (0.12, 18.);
            self.target = Vec3::Y * height;
            self.eye = self.target + turn * Vec3::new(0., 0.15, distance);
            self.fit(scenes, 0.8);
            return;
        }
        let Some((min, max)) = first.bounds() else {
            return;
        };
        let center = first
            .orientation
            .matrix()
            .transform_point3((min + max) / 2.);
        let diagonal = match (max - min).length() {
            0. => 1.,
            d => d,
        };
        let scale = if origin {
            (2. * center.length() + diagonal).max(1.)
        } else {
            diagonal
        };
        self.fov = 60.;
        self.target = if origin { Vec3::ZERO } else { center };
        self.range = (0.1 * scale, 3.6 * scale);
        self.near = 0.02 * scale;
        self.far = 20. * scale;
        let side = first.orientation == super::Orientation::Side;
        let distance = if side {
            1.03 / self.aspect.min(1.)
        } else {
            0.78
        };
        let mut offset = Vec3::Z * distance;
        if first.oblique && first.orientation == super::Orientation::Standard && !origin {
            offset += Vec3::new(0.32, 1., 0.);
        }
        self.eye = self.target + turn * offset * scale;
        if !origin && (first.pieces.len() > 1 || first.item) {
            self.fit(scenes, 0.82);
        }
    }

    /// 单件网格出图时按轮廓填满画面。
    pub fn fill(&mut self, scenes: &[&Scene]) {
        self.fit(scenes, 0.86);
    }

    /// 位移以视口高度为单位，拖过整个高度转一圈。
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        let offset = self.eye - self.target;
        let radius = offset.length();
        let yaw = offset.x.atan2(offset.z) - dx * std::f32::consts::TAU;
        let limit = std::f32::consts::FRAC_PI_2 - 1e-3;
        let pitch = ((offset.y / radius).asin() + dy * std::f32::consts::TAU).clamp(-limit, limit);
        let flat = radius * pitch.cos();
        self.eye =
            self.target + Vec3::new(flat * yaw.sin(), radius * pitch.sin(), flat * yaw.cos());
    }

    /// 平移让目标平面上的点跟随指针，位移以视口高度为单位。
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let height = 2. * (self.eye - self.target).length() * (self.fov.to_radians() / 2.).tan();
        let shift = self.rotation() * Vec3::new(-dx * height, dy * height, 0.);
        self.eye += shift;
        self.target += shift;
    }

    pub fn zoom(&mut self, factor: f32) {
        let offset = self.eye - self.target;
        let length = (offset.length() * factor).clamp(self.range.0, self.range.1);
        self.eye = self.target + offset.normalize() * length;
    }

    /// 镜头朝向。
    pub(super) fn sight(&self) -> Vec3 {
        (self.target - self.eye).normalize_or(Vec3::NEG_Z)
    }

    /// 世界坐标中一点在视口里的位置，取 0 到 1，原点在左上。在镜头后面时为空。
    pub fn project(&self, point: Vec3) -> Option<Vec2> {
        let p = self.projection() * self.view() * point.extend(1.);
        let at = p.truncate().truncate() / p.w;
        (p.w > self.near).then(|| Vec2::new((at.x + 1.) / 2., (1. - at.y) / 2.))
    }

    /// 视口中一点对应的射线。坐标取 0 到 1，原点在左上。
    pub fn ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let half = (self.fov.to_radians() / 2.).tan();
        let direction = self.rotation()
            * Vec3::new(
                (2. * x - 1.) * half * self.aspect,
                (1. - 2. * y) * half,
                -1.,
            );
        (self.eye, direction.normalize())
    }
}
