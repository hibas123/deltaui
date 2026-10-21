# Patches to masonry_winit

This is masonry_winit from linebender/xilem at rev `271a27a` (Apache-2.0, see `LICENSE`), used
through `[patch]` in the workspace `Cargo.toml`. Everything marked `PATCH (deltaui)` is ours.

Why: on machines without a usable GPU (VMs, remote desktops) wgpu's DX12 backend crashes inside
WARP (`STATUS_ACCESS_VIOLATION` on the first frame). masonry_winit could only render with wgpu.

- `src/event_loop_runner.rs`: an optional CPU renderer (`CpuRendering`: Vello CPU rasterizes the
  frame, softbuffer presents it). `MasonryState::set_cpu_rendering(bool)` switches it on; the
  environment variable `DELTAUI_RENDERER=cpu` does as well. With it on, wgpu is never touched
  (no surface, no device).
- `Cargo.toml`: workspace dependencies spelled out, `softbuffer` and `imaging_vello_cpu` added,
  the `tracy` feature is empty.

deltaui picks the renderer in `desktop.rs` (`prefer_cpu_rendering`): `DELTAUI_RENDERER=cpu|gpu`,
else the CPU when DXGI lists no hardware adapter (Windows only).
- `Cargo.toml`: the default renderer is Vello Hybrid (`imaging_vello_hybrid`); full Vello is the
  `imaging_vello` feature. On a phone (Adreno 660, 1440x3216) full Vello needed 23 ms of GPU time per frame,
  Hybrid 5 ms.
- `src/event_loop_runner.rs`: `present_surface` doesn't wait for the GPU (`device.poll(Poll)`
  instead of `wait_indefinitely`): the CPU prepares the next frame while the GPU draws this one.
  `announce_blur_support`: tells masonry_core's box shadows whether the renderer can blur (Hybrid
  can't: it drops the whole frame on a blurred rounded rectangle).
- `src/frame_stats.rs`: `DELTAUI_FRAME_STATS=1` prints per second how long the phases of a redraw take
  (scene, acquire, encode, present, GPU wait) and which adapter draws.


## No shader debug info by default

`vello_util.rs` removes `InstanceFlags::DEBUG` (which `from_build_config` sets in debug builds) before
`with_env()`. With it, naga writes SPIR-V debug info, and the PowerVR Vulkan driver of the Pixel 10
aborts the process (`SIGABRT` in `libufwriter`, `LLVMDIWriter::Init`, inside
`vkCreateGraphicsPipelines`) on the first frame. `WGPU_DEBUG=1` turns it back on.

The same code removes `InstanceFlags::VALIDATION` (also set by `from_build_config` in debug builds).
The Vulkan validation layer reports `VUID-StandaloneSpirv-None-10684` for several of the SPIR-V
shaders naga generates for Vello Hybrid ("Function storage class has an explicit layout"), at
every start of a debug build; the drivers accept the shaders. `WGPU_VALIDATION=1` turns it back on.
