/*
 * [INPUT]: 界面线程放入的场景、动作和镜头操作
 * [OUTPUT]: 随面板宽度自动取景、保留手动镜头的三维视口
 * [POS]: 界面与渲染线程共享的舞台状态
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::viewport::{Camera, Mode, Motion, Orientation, Renderer, Scene, View};
use nsh_gpu::{GpuContext, GpuFrame, GpuRenderer, GpuWaker};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};

/// 人物与坐骑各自的动作。
pub type Motions = (Option<Motion>, Option<Motion>);

pub struct Actor {
    pub scene: Scene,
    pub motions: Motions,
}

pub struct State {
    /// 一个，或并排对比的两个。
    pub actors: Vec<Actor>,
    camera: Camera,
    /// 手动控制和原像素显示期间，改变窗口大小不重设镜头。
    auto_angle: Option<f32>,
    /// 下一帧按这个角度重新取景。
    pub reframe: Option<f32>,
    /// 平铺的贴图按原始像素显示，值为贴图长边的纹素数。
    pub exact: Option<f32>,
    pub mode: Mode,
    pub grid: bool,
    pub origin: bool,
    /// 网格页选定的模型视图。
    pub orientation: Orientation,
    pub phase: f32,
    pub playing: bool,
    posed: Option<f32>,
    last: Option<Instant>,
    waker: Option<GpuWaker>,
}

#[derive(Clone)]
pub struct Stage(Arc<Mutex<State>>);

impl PartialEq for Stage {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for Stage {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State {
            actors: vec![],
            camera: Camera::new(1.),
            auto_angle: None,
            reframe: None,
            exact: None,
            mode: Mode::Map,
            grid: true,
            origin: false,
            orientation: Orientation::Standard,
            phase: 0.,
            playing: false,
            posed: None,
            last: None,
            waker: None,
        })))
    }
}

impl Stage {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 修改后请求重绘。
    pub fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.lock();
        let result = change(&mut state);
        state.posed = None;
        let waker = state.waker.clone();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
        result
    }

    pub fn read<R>(&self, look: impl FnOnce(&State) -> R) -> R {
        look(&self.lock())
    }

    pub fn adjust(&self, change: impl FnOnce(&mut Camera)) {
        self.update(|s| {
            s.auto_angle = None;
            change(&mut s.camera);
        });
    }

    /// 按当前镜头和姿态导出一帧，不改变窗口里的画面。
    pub fn snapshot<R>(&self, width: u32, height: u32, render: impl FnOnce(&View<'_>) -> R) -> R {
        let mut state = self.lock();
        let saved = (state.camera, state.auto_angle, state.reframe, state.exact);
        let grid = std::mem::take(&mut state.grid);
        let result = state.draw(width, height, render);
        (state.camera, state.auto_angle, state.reframe, state.exact) = saved;
        state.grid = grid;
        result
    }

    /// 视口中一点所在的网格。坐标取 0 到 1。
    pub fn pick(&self, x: f32, y: f32) -> Option<usize> {
        let state = self.lock();
        let count = state.actors.len().max(1) as f32;
        let column = (x * count).floor().min(count - 1.);
        let actor = state.actors.get(column as usize)?;
        let (origin, direction) = state.camera.ray(x * count - column, y);
        actor.scene.pick(origin, direction)
    }
}

impl State {
    fn pose(&mut self) {
        if self.posed == Some(self.phase) {
            return;
        }
        for actor in &mut self.actors {
            let (human, horse) = &actor.motions;
            if let Err(e) = actor.scene.pose(human.as_ref(), horse.as_ref(), self.phase) {
                log::warn!("{e:#}");
            }
        }
        self.posed = Some(self.phase);
    }

    fn advance(&mut self) {
        let now = Instant::now();
        let elapsed = self.last.replace(now).map(|t| now - t);
        let seconds = self
            .actors
            .last()
            .and_then(|a| Some(a.motions.0.as_ref()?.seconds));
        match (self.playing, elapsed, seconds) {
            (true, Some(elapsed), Some(seconds)) => {
                self.phase = (self.phase + elapsed.as_secs_f32() / seconds) % 1.;
            }
            (true, None, Some(_)) => {}
            _ => self.last = None,
        }
    }

    /// 供屏幕与导出共用的一帧。
    pub fn draw<R>(&mut self, width: u32, height: u32, render: impl FnOnce(&View<'_>) -> R) -> R {
        self.pose();
        let count = self.actors.len().max(1);
        let aspect = width.max(1) as f32 / height.max(1) as f32 / count as f32;
        if self.camera.aspect != aspect {
            self.reframe = self.reframe.or(self.auto_angle);
            self.camera.aspect = aspect;
        }
        let scenes: Vec<&Scene> = self.actors.iter().map(|a| &a.scene).collect();
        if let Some(angle) = self.reframe.take() {
            self.camera.frame(&scenes, angle, self.origin);
            self.auto_angle = Some(angle);
            // 为悬浮工具留出下边距，平铺的 DDS 保持原有比例。
            if scenes.first().is_some_and(|s| s.ground) && !self.origin {
                self.camera.zoom(1.07);
            }
        }
        if let Some(texels) = self.exact.take() {
            self.auto_angle = None;
            self.camera.exact(texels, height as f32);
        }
        render(&View {
            scenes: &scenes,
            camera: self.camera,
            mode: self.mode,
            grid: self.grid && scenes.iter().all(|s| s.ground),
            axes: self.origin,
            background: [0.; 4],
        })
    }
}

pub struct Viewport {
    stage: Stage,
    renderer: Option<Renderer>,
}

impl Viewport {
    pub fn new(stage: Stage) -> Self {
        Self {
            stage,
            renderer: None,
        }
    }
}

impl GpuRenderer for Viewport {
    fn prepare(&mut self, cx: &GpuContext<'_>) {
        self.stage.lock().waker = Some(cx.waker());
    }

    fn animating(&self) -> bool {
        self.stage.lock().playing
    }

    fn render(&mut self, frame: &mut GpuFrame<'_>) {
        let renderer = self
            .renderer
            .get_or_insert_with(|| Renderer::new(frame.device(), frame.queue(), frame.format()));
        let target = frame.target().clone();
        let (width, height) = (frame.width(), frame.height());
        let mut state = self.stage.lock();
        state.advance();
        state.draw(width, height, |view| {
            renderer.render(frame.encoder(), &target, (width, height), view);
        });
    }
}
