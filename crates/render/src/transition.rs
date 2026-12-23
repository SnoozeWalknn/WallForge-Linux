//! Zero-flicker GPU crossfade / zoom-fade transition pass (`wgpu`).
//!
//! Snapshots the previous wallpaper's rendered texture before hot-swapping pipelines,
//! blends smoothly into the live new frame over `duration_ms` (`0..=1000`), and releases
//! the snapshot texture immediately upon completion.

use std::time::{Duration, Instant};

use crate::GpuContext;

/// Configurable transition curve when switching wallpapers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionMode {
    None,
    Crossfade,
    ZoomFade,
}

impl TransitionMode {
    /// Parses `"none"`, `"crossfade"`, or `"zoom_fade"` (defaults to `Crossfade`).
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Self::None,
            "zoom_fade" | "zoom-fade" | "zoom" => Self::ZoomFade,
            _ => Self::Crossfade,
        }
    }

    fn shader_id(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Crossfade => 1,
            Self::ZoomFade => 2,
        }
    }
}

/// Active transition timing state.
#[derive(Debug, Clone)]
pub struct TransitionState {
    mode: TransitionMode,
    started_at: Instant,
    duration: Duration,
}

impl TransitionState {
    /// Begins a new transition with `mode` and `duration_ms` (clamped to `0..=1000`).
    #[must_use]
    pub fn start(mode: TransitionMode, duration_ms: u32, now: Instant) -> Self {
        Self {
            mode,
            started_at: now,
            duration: Duration::from_millis(u64::from(duration_ms.min(1000))),
        }
    }

    /// Returns normalized progress in `[0.0, 1.0]`.
    #[must_use]
    pub fn progress(&self, now: Instant) -> f32 {
        if self.mode == TransitionMode::None || self.duration.is_zero() {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// Returns `true` when the transition has finished and the snapshot texture can be freed.
    #[must_use]
    pub fn is_complete(&self, now: Instant) -> bool {
        self.progress(now) >= 1.0
    }

    /// Returns the active transition mode.
    #[must_use]
    pub const fn mode(&self) -> TransitionMode {
        self.mode
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TransitionUniform {
    progress: f32,
    mode: u32,
    _pad: [u32; 2],
}

const TRANSITION_WGSL: &str = r#"
struct Uniforms {
    progress: f32,
    mode: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var prev_tex: texture_2d<f32>;
@group(0) @binding(1) var next_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> u: Uniforms;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let p = positions[idx];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = smoothstep(0.0, 1.0, clamp(u.progress, 0.0, 1.0));
    var prev_uv = in.uv;
    var next_uv = in.uv;
    if (u.mode == 2u) {
        let zoom_out = 1.0 + 0.04 * t;
        let zoom_in = 1.0 + 0.04 * (1.0 - t);
        prev_uv = (in.uv - vec2<f32>(0.5)) / zoom_out + vec2<f32>(0.5);
        next_uv = (in.uv - vec2<f32>(0.5)) / zoom_in + vec2<f32>(0.5);
    }
    let a = textureSample(prev_tex, samp, prev_uv);
    let b = textureSample(next_tex, samp, next_uv);
    return mix(a, b, t);
}
"#;

/// GPU crossfade compositor pass holding an optional snapshot texture while a transition runs.
pub struct CrossfadePass {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform_buf: wgpu::Buffer,
    snapshot: Option<wgpu::Texture>,
    state: Option<TransitionState>,
}

impl CrossfadePass {
    /// Creates the fullscreen transition pipeline for `target_format`.
    #[must_use]
    pub fn new(gpu: &GpuContext, target_format: wgpu::TextureFormat) -> Self {
        let device = gpu.device();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wallforge-crossfade-shader"),
            source: wgpu::ShaderSource::Wgsl(TRANSITION_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("wallforge-crossfade-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("wallforge-crossfade-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("wallforge-crossfade-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: gpu.pipeline_cache(),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wallforge-crossfade-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wallforge-crossfade-uniform"),
            size: std::mem::size_of::<TransitionUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            bgl,
            sampler,
            uniform_buf,
            snapshot: None,
            state: None,
        }
    }

    /// Captures a GPU copy of `src_texture` and starts a transition.
    pub fn begin_from_texture(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        src_texture: &wgpu::Texture,
        mode: TransitionMode,
        duration_ms: u32,
    ) {
        if mode == TransitionMode::None || duration_ms == 0 {
            self.release_snapshot();
            return;
        }
        let size = src_texture.size();
        let snap = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("wallforge-transition-snapshot"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: src_texture.format(),
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        encoder.copy_texture_to_texture(
            src_texture.as_image_copy(),
            snap.as_image_copy(),
            size,
        );
        self.snapshot = Some(snap);
        self.state = Some(TransitionState::start(mode, duration_ms, Instant::now()));
    }

    /// Renders the blended transition frame into `dst_view`, releasing the snapshot automatically
    /// once complete. Returns `true` if a transition frame was drawn.
    pub fn render(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        next_view: &wgpu::TextureView,
        dst_view: &wgpu::TextureView,
    ) -> bool {
        let now = Instant::now();
        let Some(ref st) = self.state else {
            return false;
        };
        if st.is_complete(now) {
            self.release_snapshot();
            return false;
        }
        let Some(ref snap) = self.snapshot else {
            self.state = None;
            return false;
        };

        let u = TransitionUniform {
            progress: st.progress(now),
            mode: st.mode().shader_id(),
            _pad: [0; 2],
        };
        gpu.queue()
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));

        let prev_view = snap.create_view(&wgpu::TextureViewDescriptor::default());
        let bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("wallforge-crossfade-bg"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&prev_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(next_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.uniform_buf.as_entire_binding(),
                },
            ],
        });

        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("wallforge-crossfade-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: dst_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.pipeline);
        rp.set_bind_group(0, &bg, &[]);
        rp.draw(0..3, 0..1);
        true
    }

    /// Immediately releases the snapshot texture VRAM.
    pub fn release_snapshot(&mut self) {
        self.snapshot = None;
        self.state = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_state_advances_and_completes() {
        let t0 = Instant::now();
        let st = TransitionState::start(TransitionMode::Crossfade, 400, t0);
        assert!((st.progress(t0) - 0.0).abs() < 0.01);
        assert!(!st.is_complete(t0 + Duration::from_millis(200)));
        assert!((st.progress(t0 + Duration::from_millis(200)) - 0.5).abs() < 0.05);
        assert!(st.is_complete(t0 + Duration::from_millis(400)));
        assert_eq!(TransitionMode::parse("zoom_fade"), TransitionMode::ZoomFade);
        assert_eq!(TransitionMode::parse("none"), TransitionMode::None);
    }
}
