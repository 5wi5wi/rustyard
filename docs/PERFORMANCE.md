# Performance

Rustyard should feel instantaneous and cost nothing while idle. These are the targets and how each is measured. Correctness and security come first: no target justifies skipping verification.

| Metric | Target | How it is measured |
|---|---|---|
| Release binary size | < 30 MiB | CI `Benchmark` step fails above the budget (Linux x86-64 and ARM) |
| CLI cold start (`rustyard search grep`) | < 150 ms | CI `Benchmark` step: mean of 20 runs |
| GUI first frame | < 500 ms | Manual: time from launch to window content |
| GUI scrolling | Smooth at the display's refresh rate | Manual: scroll the full Discover list |
| GUI idle memory | < 80 MiB with the software renderer; GPU renderer reported, not budgeted | Manual: Task Manager / `ps` after start, Discover page |
| Idle CPU | ~0% | No timers or polling; iced redraws only on input or completed work |
| Network on start | 1 conditional request | `If-None-Match` on the registry index; a 304 when unchanged |
| Search | < 5 ms over the full registry | In-memory scan of a few hundred entries; no index structure needed at this size |

## Why these choices

- **GPU rendering (wgpu) with a software fallback (tiny-skia).** The first builds drew everything on the CPU. That was light (about 40 MB) but scrolling the catalogue visibly stuttered on high-DPI screens, which is worse than the memory it saved. The GPU renderer scrolls smoothly; the price is graphics-driver memory and a larger binary. Machines without a usable GPU fall back to tiny-skia automatically, and `ICED_BACKEND=tiny-skia` forces it.
- **Compact JSON index** downloaded once instead of GitHub API calls per application: one request, works offline, no rate limits.
- **Registry snapshot in the binary**: the first start shows the full catalogue without waiting for the network.
- **Logos are shrunk once and cached** as 96 px PNGs, so later starts decode only tiny images and work offline.
- **No database**: a few hundred entries fit in memory; receipts are one small TOML file each.
- **No async runtime of our own**: work runs on short-lived threads that exit when done.
- **Release profile**: `opt-level = "s"`, fat LTO, one codegen unit, `panic = "abort"`, stripped symbols.

## Measured on Windows 11 x86-64 (2026-12-14)

| Metric | Result |
|---|---|
| Release binary (`rustyard.exe`, GUI + CLI) | 9.4 MiB (5.8 MiB with the software renderer only) |
| CLI `rustyard search grep`, mean of 20 runs | 51 ms |
| GUI: window created after launch | 26 ms (first frame not separately instrumented) |
| GUI private memory, idle on Discover, GPU renderer | 206 MB (DirectX 12), 233 MB (Vulkan); mostly graphics-driver allocations |
| GUI working set, idle on Discover, software renderer | 40.8 MB |
| GUI CPU time over 5 s idle | 0 ms |

Results for macOS and Linux come from the CI `Benchmark` step logs; nobody has measured the GUI numbers by hand on those systems yet.

## Window resizing (Windows)

wgpu tries Vulkan first on Windows. On the development machine every Vulkan swapchain resize stalled about 2 s: 60 scripted resize steps took 60 to 120 s, and the first scroll after start could freeze the same way. DX12 did the same 60 steps in about 3.5 s (worst step about 150 ms) with similar CPU time. Rustyard therefore uses DX12 on Windows and builds only that backend there: Vulkan and OpenGL are left out, which makes `rustyard.exe` about 0.8 MB smaller and spares every start loading `opengl32.dll`. Setting `WGPU_BACKEND` to anything else gives software rendering. `mailbox` presentation is not used: some GPUs do not offer it and wgpu aborts.
