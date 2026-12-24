/*
 * [INPUT]: 已摆好姿态的 Scene、镜头与输出尺寸
 * [OUTPUT]: 非预乘的 RGBA8 像素
 * [POS]: 无窗口出图，命令行、测试与桌面导出共用
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Renderer, View};
use anyhow::{Context, Result};

pub struct Offscreen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Offscreen {
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .context("没有可用的 GPU")?;
        let wanted = wgpu::Features::TEXTURE_COMPRESSION_BC | wgpu::Features::POLYGON_MODE_LINE;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("offscreen"),
            required_features: adapter.features() & wanted,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .context("无法打开 GPU")?;
        let renderer = Renderer::new(&device, &queue, FORMAT);
        Ok(Self {
            device,
            queue,
            renderer,
        })
    }

    pub fn render(&mut self, width: u32, height: u32, view: &View<'_>) -> Result<Vec<u8>> {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let target = texture.create_view(&Default::default());
        self.renderer
            .render(&mut encoder, &target, (width, height), view);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let (send, receive) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = send.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("GPU 未完成出图")?;
        receive.recv()?.context("无法读回图像")?;
        let mapped = buffer.slice(..).get_mapped_range()?;
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for row in mapped.chunks_exact(stride as usize) {
            for p in row[..width as usize * 4].as_chunks::<4>().0 {
                let a = u32::from(p[3]);
                let straight = |c: u8| match a {
                    0 => 0,
                    _ => ((u32::from(c) * 255 + a / 2) / a).min(255) as u8,
                };
                out.extend([straight(p[0]), straight(p[1]), straight(p[2]), p[3]]);
            }
        }
        Ok(out)
    }
}
