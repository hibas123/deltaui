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
