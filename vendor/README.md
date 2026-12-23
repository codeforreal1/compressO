# GPUI renderer patches

The three renderer packages are local copies of the Apache-2.0 [gpui-fast](https://github.com/longbridge/gpui-fast) crates from crates.io at 0.1.22. Each includes the published Cargo manifest, build script where applicable, source, README and license. Cargo uses them via the patch table in the app manifest.

| Package | Upstream .crate SHA-256 |
| --- | --- |
| gpui-fast-apple | `6d73a409cf2372fe37eab323b81541ba73ac6524ed72ce44337b91e2ee7c7e4f` |
| gpui-fast-d3d11 | `b9a3ddb41a49eae2cb49e31febcbd1cbfd8d587e58e1afcc7d2a09530ed6a426` |
| gpui-fast-wgpu | `37db284770072dbdf8d1647ba26538f2d79b4bc70597b4122f5400e006306957` |

Windows and Linux use the polychrome sprite shader for eligible limited-range NV12 video frames. The app stores four bytes per BGRA texel with luma rows followed by interleaved chroma rows. The two high bits of the image ID select BT.601 or BT.709 via the returned tile's padding. Keep `nv12.rs`, both atlas adapters and both shaders in sync. Check playback, pause and seek with `COMPRESSO_NV12_SPIKE=0` for a BGRA comparison.

The app's BackdropBlur paints a flat quad with a reserved transparent border color. The border has zero width. Hue 0.8125 (68% tint) or 0.84375 (45% tint in dark mode) and saturation 0.9375–1 identify the request. Saturation encodes 0.9375 plus the physical corner radius divided by 2048. Lightness carries the physical blur radius divided by 256. The shader rounds the flat quad so GPUI does not split it into independently sampled strips. A near-opaque fill avoids GPUI's opaque prepass. Keep these values synchronized with `backdrop.rs` and the two quad shaders.

Each backdrop-capable renderer splits the batch at that quad, copies a bounded crop of the already painted surface, builds its mip chain, and samples it with a tent filter before painting the foreground. The scratch texture belongs to the renderer. Metal resumes the render pass with depth and clip state intact. Direct3D skips partial redraw for frames with a backdrop and reserves t14 for the texture, separate from the t15 rounded clip mask. An unbound texture leaves the theme fill in place.

When upgrading GPUI, rebase the marked changes onto the new renderer sources. Check a scrolled batch with rounded clipping at standard and high DPI. Relaunch with `COMPRESSO_DISABLE_BACKDROP_BLUR=1` to test the solid fallback. Use the component gallery’s Blur page on macOS or Windows to compare the production backdrop with a solid surface.

The main app and gallery enable `native-popup-blur` on macOS and Windows.
In-window overlays use the shader above. Popups that extend past the window use
NSVisualEffectView on macOS or a separate Acrylic window under the card on Windows.
The shared components accept `.blur(false)` for a solid surface.
Run `cargo run --features gallery --bin CompressO -- --gallery overlays --native-popup`
to open the right-edge example in a fixed-size gallery. The popup fill uses hue 0.875,
saturation for tint opacity and lightness for corner radius divided by 256.
Only lower the opacity after native setup succeeds. Linux always uses solid surfaces.
