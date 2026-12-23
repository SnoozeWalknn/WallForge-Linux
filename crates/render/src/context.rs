//! `wgpu` instance, adapter, device, and presentation strategy management.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::error::{RenderError, Result};

/// Flush threshold for staged `queue.write_texture` uploads during scene loading.
///
/// Keeping pending upload batches bounded (~8 MiB) prevents `wgpu`'s DX12 `UPLOAD` heap
/// (counted as Shared GPU Memory on discrete GPUs) from ballooning to the entire scene's
/// combined texture payload before frame 1 submits.
const TEXTURE_UPLOAD_FLUSH_BYTES: usize = 8 * 1024 * 1024;

/// DX12 swapchain presentation mechanism.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dx12PresentationMode {
    /// DirectComposition visual (`IDCompositionVisual`) automatically attached to the HWND.
    /// Preferred on Windows 11 24H2 `Raised Desktop` (`WS_EX_NOREDIRECTIONBITMAP`) for
    /// flip-model zero-redirection composition and transparency compatibility.
    DirectCompositionVisual,
    /// Traditional DXGI swapchain bound directly to the HWND (`CreateSwapChainForHwnd`).
    HwndSwapchain,
    /// Legacy D3D11 Blt-model swapchain (`DXGI_SWAP_EFFECT_DISCARD`) sharing frames zero-copy
    /// from D3D12 (`--presentation blt`). Always copies through DWM's redirection surface and can
    /// never promote to DirectFlip / Independent Flip (issue #30 workaround for Windows 10 NVIDIA).
    BltSwapchain,
}

/// GPU adapter power preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPowerProfile {
    /// Prefer integrated / low-power GPU (e.g., AMD Radeon 780M / Intel iGPU) to avoid
    /// waking a laptop's discrete GPU for wallpapers. Default for maximum efficiency.
    LowPower,
    /// Prefer discrete / high-performance GPU (opt-in for heavy 3D scene wallpapers).
    HighPerformance,
}

/// Graphics backend selection preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsBackendPreference {
    /// DirectX 12 only (native Windows 10/11 backend supporting DirectComposition visuals).
    Dx12,
    /// Vulkan only.
    Vulkan,
    /// Prefer DX12, allow Vulkan fallback if DX12 is unavailable.
    Dx12WithVulkanFallback,
}

/// Configuration for creating a `GpuContext`.
#[derive(Debug, Clone, Copy)]
pub struct GpuContextConfig {
    /// Graphics backend preference.
    pub backend: GraphicsBackendPreference,
    /// DX12 swapchain presentation strategy.
    pub dx12_presentation: Dx12PresentationMode,
    /// Preferred GPU power class.
    pub power_profile: GpuPowerProfile,
    /// Allow falling back to software rasterizer (WARP) when no hardware adapter matches.
    pub allow_software_fallback: bool,
}

impl Default for GpuContextConfig {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            backend: GraphicsBackendPreference::Dx12,
            #[cfg(not(windows))]
            backend: GraphicsBackendPreference::Vulkan,
            dx12_presentation: Dx12PresentationMode::DirectCompositionVisual,
            power_profile: GpuPowerProfile::LowPower,
            allow_software_fallback: true,
        }
    }
}

/// Metadata about the active GPU adapter.
#[derive(Debug, Clone)]
pub struct AdapterSummary {
    /// Adapter human-readable name.
    pub name: String,
    /// Graphics backend (e.g., `Dx12`, `Vulkan`).
    pub backend: wgpu::Backend,
    /// Device class (`IntegratedGpu`, `DiscreteGpu`, `Cpu`, ...).
    pub device_type: wgpu::DeviceType,
    /// Presentation strategy configured on the instance.
    pub dx12_presentation: Dx12PresentationMode,
}

/// Shared GPU context (`wgpu::Instance`, `Adapter`, `Device`, `Queue`) serving all monitors.
pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline_cache: Option<wgpu::PipelineCache>,
    pipeline_cache_path: Option<std::path::PathBuf>,
    summary: AdapterSummary,
    device_lost: Arc<AtomicBool>,
    pending_upload_bytes: AtomicUsize,
    upload_flush_lock: Mutex<()>,
}

impl GpuContext {
    /// Creates a `wgpu::Instance` configured for Windows efficiency and DX12 presentation mode.
    #[must_use]
    pub fn create_instance(config: GpuContextConfig) -> wgpu::Instance {
        let presentation_system = match config.dx12_presentation {
            Dx12PresentationMode::DirectCompositionVisual => {
                wgpu::Dx12SwapchainKind::DxgiFromVisual
            }
            Dx12PresentationMode::HwndSwapchain | Dx12PresentationMode::BltSwapchain => {
                wgpu::Dx12SwapchainKind::DxgiFromHwnd
            }
        };

        let mut backend_options = wgpu::BackendOptions::default();
        backend_options.dx12.presentation_system = presentation_system;

        let backends = match config.backend {
            GraphicsBackendPreference::Dx12 => wgpu::Backends::DX12,
            GraphicsBackendPreference::Vulkan => wgpu::Backends::VULKAN,
            GraphicsBackendPreference::Dx12WithVulkanFallback => {
                wgpu::Backends::DX12 | wgpu::Backends::VULKAN
            }
        };

        let desc = wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options,
            display: None,
        };
        wgpu::Instance::new(desc)
    }

    /// Creates a `wgpu::Surface<'static>` from any window exposing `HasWindowHandle` + `HasDisplayHandle`.
    ///
    /// # Safety
    /// The caller must ensure the underlying Win32 `HWND` outlives the returned `wgpu::Surface<'static>`.
    pub unsafe fn create_surface_for_window<W>(
        instance: &wgpu::Instance,
        window: &W,
    ) -> Result<wgpu::Surface<'static>>
    where
        W: HasWindowHandle + HasDisplayHandle,
    {
        let raw_window_handle = window
            .window_handle()
            .map_err(|e| RenderError::InvalidWindowHandle(e.to_string()))?
            .as_raw();
        let raw_display_handle = window
            .display_handle()
            .map_err(|e| RenderError::InvalidWindowHandle(e.to_string()))?
            .as_raw();

        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(raw_display_handle),
            raw_window_handle,
        };

        // SAFETY: Caller guarantees the native HWND outlives the returned `wgpu::Surface<'static>`.
        unsafe { instance.create_surface_unsafe(target) }
            .map_err(|e| RenderError::SurfaceCreation(e.to_string()))
    }

    /// Initializes a `GpuContext`, optionally ensuring adapter compatibility with `compatible_surface`.
    pub fn new(
        instance: wgpu::Instance,
        compatible_surface: Option<&wgpu::Surface<'_>>,
        config: GpuContextConfig,
    ) -> Result<Self> {
        let power_preference = match config.power_profile {
            GpuPowerProfile::LowPower => wgpu::PowerPreference::LowPower,
            GpuPowerProfile::HighPerformance => wgpu::PowerPreference::HighPerformance,
        };

        let explicit_adapter = select_explicit_adapter(&instance, compatible_surface);
        let adapter = if let Some(a) = explicit_adapter {
            a
        } else {
            let adapter_res =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference,
                    compatible_surface,
                    force_fallback_adapter: false,
                    apply_limit_buckets: false,
                }));

            match adapter_res {
                Ok(a) => a,
                Err(primary_err) if config.allow_software_fallback => {
                    tracing::warn!(
                        error = %primary_err,
                        "primary GPU adapter unavailable; falling back to software rasterizer"
                    );
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference,
                        compatible_surface,
                        force_fallback_adapter: true,
                        apply_limit_buckets: false,
                    }))
                    .map_err(|e| RenderError::AdapterNotFound(e.to_string()))?
                }
                Err(err) => return Err(RenderError::AdapterNotFound(err.to_string())),
            }
        };

        let info = adapter.get_info();
        let vaapi_node = std::env::var("FRAME_VAAPI_DEVICE").ok();
        tracing::info!(
            adapter = %info.name,
            backend = ?info.backend,
            device_type = ?info.device_type,
            render_node = ?vaapi_node,
            dx12_presentation = ?config.dx12_presentation,
            "initialized wgpu adapter"
        );

        let mut required_features = wgpu::Features::empty();
        if adapter
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            required_features |= wgpu::Features::TEXTURE_COMPRESSION_BC;
        }
        let supports_pipeline_cache = adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
            && !std::env::var("FRAME_DISABLE_SHADER_CACHE").is_ok_and(|v| v == "1");
        if supports_pipeline_cache {
            required_features |= wgpu::Features::PIPELINE_CACHE;
        }

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("frame-rust-device"),
            required_features,
            required_limits: wgpu::Limits {
                // Effects passing a neighbourhood of UVs (outlines, oscilloscopes) need more
                // varyings than the downlevel default allows.
                max_inter_stage_shader_variables: adapter.limits().max_inter_stage_shader_variables,
                ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits())
            },
            default_queue: wgpu::QueueDescriptor {
                label: Some("frame-rust-queue"),
            },
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: (4 * 1024 * 1024)..(8 * 1024 * 1024),
            },
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .map_err(|e| RenderError::DeviceRequest(e.to_string()))?;

        let device_lost = Arc::new(AtomicBool::new(false));
        let lost_flag = Arc::clone(&device_lost);
        device.set_device_lost_callback(move |reason, message| {
            tracing::error!(?reason, %message, "GPU device lost");
            lost_flag.store(true, Ordering::Release);
        });

        let (pipeline_cache, pipeline_cache_path) = if supports_pipeline_cache {
            let cache_path = pipeline_cache_file_path(&info);
            let initial_data = cache_path
                .as_ref()
                .and_then(|p| std::fs::read(p).ok());
            // SAFETY: `wgpu::Features::PIPELINE_CACHE` was requested and enabled on `device`;
            // `fallback: true` allows the Vulkan driver to discard stale/incompatible cache data safely.
            let cache = unsafe {
                device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                    label: Some("wallforge-vk-pipeline-cache"),
                    data: initial_data.as_deref(),
                    fallback: true,
                })
            };
            (Some(cache), cache_path)
        } else {
            (None, None)
        };

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            pipeline_cache,
            pipeline_cache_path,
            summary: AdapterSummary {
                name: info.name,
                backend: info.backend,
                device_type: info.device_type,
                dx12_presentation: config.dx12_presentation,
            },
            device_lost,
            pending_upload_bytes: AtomicUsize::new(0),
            upload_flush_lock: Mutex::new(()),
        })
    }

    /// Returns the on-disk Vulkan `PipelineCache` if supported by the active adapter.
    #[must_use]
    pub fn pipeline_cache(&self) -> Option<&wgpu::PipelineCache> {
        self.pipeline_cache.as_ref()
    }

    /// Returns the underlying `wgpu::Instance`.
    #[must_use]
    pub const fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    /// Returns the active `wgpu::Adapter`.
    #[must_use]
    pub const fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// Returns the active `wgpu::Device`.
    #[must_use]
    pub const fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Returns the active `wgpu::Queue`.
    #[must_use]
    pub const fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Returns metadata about the selected GPU adapter.
    #[must_use]
    pub const fn summary(&self) -> &AdapterSummary {
        &self.summary
    }

    /// Returns `true` if `DXGI_ERROR_DEVICE_REMOVED` / `DeviceLost` has been observed.
    #[must_use]
    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    /// Drains in-flight GPU submissions cleanly (bounded wait) so completed command buffers
    /// and transient staging memory can be reclaimed when pausing for fullscreen apps.
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_millis(200)),
        });
    }

    /// Accounts for bytes staged via `queue.write_texture` and flushes once the pending batch
    /// reaches [`TEXTURE_UPLOAD_FLUSH_BYTES`] so D3D12 `UPLOAD` heaps stay compact during load.
    pub(crate) fn record_texture_upload_bytes(&self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        let total = self.pending_upload_bytes.fetch_add(bytes, Ordering::AcqRel) + bytes;
        if total >= TEXTURE_UPLOAD_FLUSH_BYTES
            && let Ok(_guard) = self.upload_flush_lock.lock()
            && self.pending_upload_bytes.load(Ordering::Acquire) >= TEXTURE_UPLOAD_FLUSH_BYTES
        {
            self.pending_upload_bytes.store(0, Ordering::Release);
            self.queue.submit(std::iter::empty());
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }

    /// Flushes all pending staged texture/buffer uploads and waits for GPU copy completion
    /// so `wgpu` reclaims load-time staging buffers immediately.
    pub fn flush_uploads(&self) {
        if let Ok(_guard) = self.upload_flush_lock.lock() {
            self.pending_upload_bytes.store(0, Ordering::Release);
            self.queue.submit(std::iter::empty());
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }

    /// Returns `true` if the active GPU device supports hardware BC1/BC2/BC3 texture compression.
    #[must_use]
    pub fn supports_bc_compression(&self) -> bool {
        self.device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    }

    /// Builds a low-latency `SurfaceConfiguration` preferring non-sRGB `Unorm` formats
    /// (`Bgra8Unorm` / `Rgba8Unorm`), matching Wallpaper Engine's sRGB-space scene shaders.
    pub fn build_unorm_surface_config(
        &self,
        surface: &wgpu::Surface<'_>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration> {
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|fmt| {
                matches!(
                    fmt,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or(RenderError::UnsupportedSurface)?;

        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|&m| m == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        Ok(wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            // Double-buffered flip-model latency prevents DWM/DirectComposition tearing on rapid motion.
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        })
    }

    /// Builds a low-latency, memory-efficient `SurfaceConfiguration` for a monitor surface.
    pub fn build_surface_config(
        &self,
        surface: &wgpu::Surface<'_>,
        width: u32,
        height: u32,
    ) -> Result<wgpu::SurfaceConfiguration> {
        let caps = surface.get_capabilities(&self.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|fmt| {
                matches!(
                    fmt,
                    wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                )
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or(RenderError::UnsupportedSurface)?;

        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|&m| m == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        Ok(wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            // Fifo is VSync-paced and guarantees low GPU/power usage on desktop wallpapers.
            present_mode: wgpu::PresentMode::Fifo,
            // Double-buffered flip-model latency avoids mid-frame tearing on DirectComposition visuals.
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        })
    }
}

impl Drop for GpuContext {
    fn drop(&mut self) {
        if let (Some(cache), Some(path)) = (&self.pipeline_cache, &self.pipeline_cache_path)
            && let Some(data) = cache.get_data()
            && !data.is_empty()
        {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, &data).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }
}

fn pipeline_cache_file_path(info: &wgpu::AdapterInfo) -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache"))
        })?;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in info
        .name
        .as_bytes()
        .iter()
        .chain(info.driver_info.as_bytes())
        .chain(&info.vendor.to_le_bytes())
        .chain(&info.device.to_le_bytes())
    {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Some(
        base.join("frame-rust")
            .join("pipeline-cache")
            .join(format!("vk_{h:016x}.bin")),
    )
}

/// Explicitly selects a `wgpu::Adapter` via `instance.enumerate_adapters` when `FRAME_GPU_PREF`
/// requests `"igpu"`, `"dgpu"`, or an adapter name substring. Returns `None` for `"auto"` or if
/// no matching adapter is available (allowing clean fallback to `request_adapter`).
fn select_explicit_adapter(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'_>>,
) -> Option<wgpu::Adapter> {
    let pref = std::env::var("FRAME_GPU_PREF").ok()?;
    let pref_low = pref.trim().to_ascii_lowercase();
    if pref_low.is_empty() || pref_low == "auto" {
        return None;
    }

    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let is_compat = |a: &wgpu::Adapter| {
        compatible_surface.is_none_or(|s| a.is_surface_supported(s))
    };

    match pref_low.as_str() {
        "igpu" => adapters
            .into_iter()
            .find(|a| a.get_info().device_type == wgpu::DeviceType::IntegratedGpu && is_compat(a)),
        "dgpu" => adapters
            .into_iter()
            .find(|a| a.get_info().device_type == wgpu::DeviceType::DiscreteGpu && is_compat(a)),
        needle => adapters.into_iter().find(|a| {
            a.get_info()
                .name
                .to_ascii_lowercase()
                .contains(needle)
                && is_compat(a)
        }),
    }
}
