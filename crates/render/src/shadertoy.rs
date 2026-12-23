//! Native Shadertoy (`.glsl` / `.frag`) fragment shader engine compiled via `naga` (GLSL → WGSL)
//! and rendered directly on `wgpu` (iGPU-offloaded).
//!
//! Provides standard Shadertoy uniforms (`iResolution`, `iTime`, `iTimeDelta`, `iFrame`, `iMouse`,
//! `iDate`), optional live audio FFT `iChannel0`, and hardware telemetry `uTelemetry`.

use naga::front::glsl::{Frontend, Options};
use naga::valid::{Capabilities, ValidationFlags, Validator};

/// Hardware telemetry values exposed to Shadertoy shaders via `uTelemetry`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadertoyTelemetry {
    /// `vec4(cpuLoad, cpuTempC, gpuLoad, gpuTempC)`
    pub metrics: [f32; 4],
    /// `gpuVramRatio` (`0.0..=1.0`) + padding
    pub gpu_vram_ratio: f32,
    pub _pad: [f32; 3],
}

/// Uniform block uploaded every frame to compiled Shadertoy shaders.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadertoyUniforms {
    pub i_resolution: [f32; 4],
    pub i_time: f32,
    pub i_time_delta: f32,
    pub i_frame: i32,
    pub _pad0: f32,
    pub i_mouse: [f32; 4],
    pub i_date: [f32; 4],
    pub u_telemetry: [f32; 4],
    pub gpu_vram_ratio: f32,
    pub _pad1: [f32; 3],
}

/// Wraps a Shadertoy `mainImage(out vec4 fragColor, in vec2 fragCoord)` GLSL snippet into a
/// complete GLSL 450 fragment shader and compiles it to WGSL via `naga`.
pub fn compile_shadertoy_glsl_to_wgsl(user_glsl: &str) -> Result<String, String> {
    let wrapped = format!(
        r#"#version 450
layout(set = 0, binding = 0) uniform ShadertoyBlock {{
    vec4 iResolution;
    float iTime;
    float iTimeDelta;
    int iFrame;
    float _pad0;
    vec4 iMouse;
    vec4 iDate;
    vec4 uTelemetry;
    float gpuVramRatio;
    float _pad1;
    float _pad2;
    float _pad3;
}};

layout(location = 0) out vec4 _fragColor;

{user_glsl}

void main() {{
    vec2 fc = vec2(gl_FragCoord.x, iResolution.y - gl_FragCoord.y);
    vec4 col = vec4(0.0, 0.0, 0.0, 1.0);
    mainImage(col, fc);
    _fragColor = vec4(col.rgb, 1.0);
}}
"#
    );

    let mut frontend = Frontend::default();
    let opts = Options::from(naga::ShaderStage::Fragment);
    let module = frontend
        .parse(&opts, &wrapped)
        .map_err(|errs| format!("Shadertoy GLSL parse error: {errs:?}"))?;

    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::empty());
    let info = validator
        .validate(&module)
        .map_err(|e| format!("Shadertoy GLSL validation error: {e}"))?;

    naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
        .map_err(|e| format!("Shadertoy WGSL codegen error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_standard_shadertoy_main_image_to_wgsl() {
        let sample = r#"
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    vec3 col = 0.5 + 0.5 * cos(iTime + uv.xyx + vec3(0.0, 2.0, 4.0));
    col *= (0.75 + 0.25 * uTelemetry.x);
    fragColor = vec4(col, 1.0);
}
"#;
        let wgsl = compile_shadertoy_glsl_to_wgsl(sample).expect("shadertoy GLSL must compile");
        assert!(wgsl.contains("@fragment"));
        assert!(wgsl.contains("iResolution"));
        assert!(wgsl.contains("uTelemetry"));
    }
}
