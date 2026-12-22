// Modified by Longbridge for gpui-fast.
//! Pixel tests of scroll layers: the same content drawn directly and through
//! layer tiles must come out byte for byte the same.
//!
//! [`Harness`] draws scenes without a window: it owns the GPU objects the
//! renderer would, built by the renderer's own constructors, and records
//! through `fast::frame` as the renderer does, into a texture it reads back.

use std::borrow::Cow;
use std::sync::Arc;

use anyhow::Result;
use gpui::{
    AtlasKey, AtlasTile, Bounds, ContentMask, Corners, DevicePixels, Edges, FontId, GlyphId, Hsla,
    ImageId, LayerFrame, LayerKey, MonochromeSprite, PaintedPath, PathBuilder, PlatformAtlas,
    PolychromeSprite, Quad, RenderGlyphParams, RenderImageParams, Rgba, ScaledPixels, Scene,
    SceneLayers, Shadow, Size, SubpixelSprite, TileCoord, TransformationMatrix, Underline,
    layer_tile_id, layer_tile_texture_id, linear_color_stop, linear_gradient, point, px, rgba,
    size,
};

use crate::WgpuAtlas;
use crate::fast::frame::{FrameHost, FrameState, FrameTarget};
use crate::fast::layers::TileCache;
use crate::wgpu_renderer::{
    GammaParams, GlobalParams, RenderingParameters, WgpuBindGroupLayouts, WgpuPipelines,
    WgpuRendererCore,
};

/// Reuse a target and wait for GPU completion, excluding pixel readback.
#[cfg(feature = "test-support")]
#[gpui::test]
#[ignore = "manual GPU performance measurement"]
fn rounded_overflow_frame_cost(cx: &mut gpui::TestAppContext) {
    fn rectangular() -> gpui::Div {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div()
            .flex()
            .flex_wrap()
            .size(px(64.))
            .bg(gpui::white())
            .children((0..64).map(|_| {
                gpui::div()
                    .size(px(8.))
                    .overflow_hidden()
                    .child(gpui::div().size(px(8.)).bg(gpui::black()))
            }))
    }
    for side in [128, 1024] {
        for (name, build) in [
            ("rectangle", rectangular as fn() -> gpui::Div),
            ("rounded", rounded_clip_tests::sibling_fixture),
        ] {
            let mut harness = Harness::new().expect("timing requires a GPU");
            rounded_clip_tests::render_with(cx, build, |scene, _| {
                harness.write_globals(side, side);
                let texture = harness.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("clip_timing_target"),
                    size: wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: harness.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                let mut samples = Vec::new();
                for frame in 0..18 {
                    let start = std::time::Instant::now();
                    let submission = crate::fast::frame::record_into(
                        &mut harness,
                        scene,
                        &view,
                        device_size(side as i32, side as i32),
                        wgpu::Color::WHITE,
                    )
                    .unwrap();
                    let encoded = start.elapsed();
                    harness
                        .device
                        .poll(wgpu::PollType::Wait {
                            submission_index: Some(submission),
                            timeout: None,
                        })
                        .unwrap();
                    if frame >= 3 {
                        samples.push((start.elapsed(), encoded));
                    }
                }
                samples.sort();
                eprintln!(
                    "64 {name} clips, {side}px target: median {:?}, encode {:?}",
                    samples[7].0, samples[7].1
                );
                Vec::new()
            });
        }
    }
}

#[test]
fn harness_renders_a_quad_at_the_right_pixels() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    let mut scene = Scene::default();
    scene.insert_primitive(quad(sp(4., 4., 8., 8.), Hsla::from(rgba(0xff0000ff))));
    scene.finish();
    let pixels = harness.render(&scene, device_size(32, 32), rgba(0xffffffff));
    assert_eq!(pixel(&pixels, 32, 8, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 32, 1, 1), [255, 255, 255, 255]);
}

const TILE: u32 = 512;

#[cfg(feature = "test-support")]
// `rounded_clip_texture_tests` also loads the shared fixtures, for its own tests.
#[allow(clippy::duplicate_mod)]
#[path = "../../../../gpui/src/fast/rounded_clip_fixtures.rs"]
mod rounded_clip_tests;

#[cfg(all(feature = "test-support", not(target_family = "wasm")))]
#[path = "rounded_clip_texture_tests.rs"]
mod rounded_clip_texture_tests;

#[cfg(feature = "test-support")]
#[gpui::test]
fn rounded_overflow_retained_child_follows_ancestor_clip(cx: &mut gpui::TestAppContext) {
    let mut harness = Harness::new().expect("retained clipping regression requires a GPU");
    rounded_clip_tests::retained_frames(cx, |scene, size| {
        harness.render(scene, size, rgba(0xffffffff))
    });
}

#[cfg(feature = "test-support")]
fn render_div_fixture(cx: &mut gpui::TestAppContext, build: fn() -> gpui::Div) -> (Vec<u8>, usize) {
    let mut harness = Harness::new().expect("rounded clipping regression requires a wgpu adapter");
    rounded_clip_tests::render_with(cx, build, |scene, size| {
        harness.render(scene, size, rgba(0xffffffff))
    })
}

#[cfg(feature = "test-support")]
#[gpui::test]
fn rounded_overflow_inside_scroll_tiles_matches_direct_pixels(cx: &mut gpui::TestAppContext) {
    let mut harness = Harness::new().expect("rounded clipping regression requires a wgpu adapter");
    rounded_clip_tests::render_with(cx, rounded_clip_tests::square_fixture, |scene, size| {
        let direct = harness.render(scene, size, rgba(0xffffffff));
        let tiled = rounded_clip_tests::tiled_scene(scene, size);
        let actual = harness.render(&tiled, size, rgba(0xffffffff));
        assert_same_pixels(&actual, &direct, size.width.0 as usize);
        actual
    });
}

#[test]
fn a_rasterized_tile_equals_the_same_content_drawn_directly() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    let direct = harness.render(
        &content(&harness, (0., 0.), no_mask().bounds, Paths::With),
        device_size(1024, 1024),
        background(),
    );
    let tiles = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let content = content(&harness, (0., 0.), no_mask().bounds, Paths::With);
    let assembled = rasterize_and_assemble(&mut harness, content, &tiles);
    assert_same_pixels(&assembled, &direct, 1024);
}

#[test]
fn tiles_of_negative_coordinates_rasterize_like_positive_ones() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    let direct = harness.render(
        &content(&harness, (0., 0.), no_mask().bounds, Paths::With),
        device_size(1024, 1024),
        background(),
    );
    let tiles = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
    let shifted = content(
        &harness,
        (-(TILE as f32), -(TILE as f32)),
        no_mask().bounds,
        Paths::With,
    );
    let assembled = rasterize_and_assemble(&mut harness, shifted, &tiles);
    assert_same_pixels(&assembled, &direct, 1024);
}

#[test]
fn a_composited_layer_equals_direct_drawing() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    composite_and_compare(&mut harness, (37., -91.), Paths::Without);
}

/// Paths are drawn alike when the content moved by an even number of device
/// pixels since its tiles were rasterized (see `assert_same_pixels` for the
/// one level an antialiased path edge may differ by).
#[test]
fn paths_composite_exactly_at_even_translations() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    composite_and_compare(&mut harness, (38., -92.), Paths::With);
}

/// Paths something draws over stay out of the tiles: the core draws them,
/// and what it draws over them, over the composited tiles
/// (`gpui::fast::layers::overlay`), as without a layer. That holds at odd
/// translations too, as the paths are rasterized where they show.
#[test]
fn covered_paths_drawn_over_the_tiles_equal_direct_drawing() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    for translation in [(37., -91.), (38., -92.), (3., 5.), (101., -233.)] {
        composite_and_compare(&mut harness, translation, Paths::Covered);
    }
}

/// Draws a window with a viewport over a scroll layer at `translation`, once
/// from the content directly and once from the layer's tiles, twice (the
/// second frame from the cached tiles), and compares the pixels.
fn composite_and_compare(harness: &mut Harness, translation: (f32, f32), paths: Paths) {
    let window = device_size(700, 500);
    let viewport = sp(40., 30., 600., 400.);
    let panel = quad(sp(0., 0., 700., 500.), Hsla::from(background()));
    let scrollbar = quad(sp(620., 40., 12., 120.), Hsla::from(rgba(0x888888ff)));

    let mut direct = Scene::default();
    direct.insert_primitive(panel);
    add_content(&mut direct, harness, translation, viewport, paths);
    if paths == Paths::Covered {
        add_covered_paths(&mut direct, harness, translation, viewport);
    }
    direct.insert_primitive(scrollbar);
    direct.finish();
    let expected = harness.render(&direct, window, rgba(0x000000ff));

    let key = LayerKey(5);
    let tiles = [coord(0, 0), coord(1, 0), coord(0, 1), coord(1, 1)];
    let layer = layer_frame(
        key,
        1,
        content(harness, (0., 0.), no_mask().bounds, paths),
        &tiles,
    );
    let mut composited = Scene::default();
    composited.insert_primitive(panel);
    composited.push_layer(viewport);
    for tile in tiles {
        let bounds = layer.tile_bounds(tile);
        composited.insert_primitive(PolychromeSprite {
            order: 0,
            pad: 0,
            grayscale: false.into(),
            opacity: 1.,
            bounds: sp(
                bounds.origin.x.0 + translation.0,
                bounds.origin.y.0 + translation.1,
                TILE as f32,
                TILE as f32,
            ),
            content_mask: ContentMask { bounds: viewport },
            corner_radii: Corners::default(),
            tile: AtlasTile {
                texture_id: layer_tile_texture_id(key),
                tile_id: layer_tile_id(tile),
                padding: 0,
                bounds: Bounds {
                    origin: point(DevicePixels(0), DevicePixels(0)),
                    size: device_size(TILE as i32, TILE as i32),
                },
            },
        });
    }
    composited.pop_layer();
    if paths == Paths::Covered {
        add_covered_paths(&mut composited, harness, translation, viewport);
    }
    composited.insert_primitive(scrollbar);
    composited.layers.frames.push(layer);
    composited.finish();
    let actual = harness.render(&composited, window, rgba(0x000000ff));
    assert_same_pixels(&actual, &expected, 700);

    // A frame that only scrolled draws the cached tiles again.
    let actual = harness.render(&composited, window, rgba(0x000000ff));
    assert_same_pixels(&actual, &expected, 700);
}

#[test]
fn dirty_tiles_are_rasterized_once_they_are_shown() {
    let mut cache = TileCache::default();
    let key = LayerKey(3);
    let all = [coord(0, 0), coord(1, 0), coord(0, 1), coord(1, 1)];
    let mut rasterized = 0;
    let mut frame =
        |cache: &mut TileCache, generation, dirty: &[TileCoord], shown: &[TileCoord]| {
            let layers = scene_layers(key, generation, dirty);
            let planned = cache.begin_frame(&layers, shown.iter().map(|tile| (key, *tile)));
            rasterized += planned.len();
            planned
                .into_iter()
                .map(|(_, tile)| tile)
                .collect::<Vec<_>>()
        };

    let [a, b, c, _] = all;
    // A new layer: only the dirty tiles shown. The others wait until they are.
    let mut shown = vec![a, b];
    shown.sort();
    assert_eq!(frame(&mut cache, 1, &all, &[a, b]), shown);
    // The same generation again: nothing.
    assert_eq!(frame(&mut cache, 1, &all, &[a, b]), vec![]);
    // The next generation dirties a held tile that is not shown: it waits.
    assert_eq!(frame(&mut cache, 2, &[b, c], &[a]), vec![]);
    // Shown again, it is rasterized, and only it.
    assert_eq!(frame(&mut cache, 2, &[b, c], &[a, b]), vec![b]);
    // A dirty tile never shown before is rasterized once it is.
    assert_eq!(frame(&mut cache, 3, &[], &[a, b, c]), vec![c]);
    // A skipped generation may have dirtied any tile: shown tiles again.
    assert_eq!(frame(&mut cache, 5, &[], &[a]), vec![a]);
    // A shown tile the cache never had.
    assert_eq!(frame(&mut cache, 5, &[], &[coord(2, 0)]), vec![coord(2, 0)]);
    assert_eq!(rasterized, 6);
}

#[test]
fn tiles_are_evicted_least_recently_composited_first_within_the_budget() {
    const SIDE: u32 = 16;
    let tile_bytes = (SIDE * SIDE * 4) as u64;
    let key = LayerKey(4);
    let mut cache = TileCache::default();
    let layers = SceneLayers {
        frames: vec![LayerFrame {
            tile_size: SIDE,
            ..layer_frame(key, 1, Scene::default(), &[])
        }],
    };
    let frame = |cache: &mut TileCache, shown: &[TileCoord], budget: u64| {
        cache.begin_frame(&layers, shown.iter().map(|tile| (key, *tile)));
        cache.evict_to_budget(budget);
    };
    let (a, b, c, d, e) = (
        coord(0, 0),
        coord(1, 0),
        coord(2, 0),
        coord(3, 0),
        coord(4, 0),
    );

    frame(&mut cache, &[a, b, c], 3 * tile_bytes);
    frame(&mut cache, &[b, c, d], 3 * tile_bytes);
    assert!(
        !cache.holds(key, a),
        "the least recently composited tile goes"
    );
    assert!(cache.holds(key, b) && cache.holds(key, c) && cache.holds(key, d));

    frame(&mut cache, &[c], 3 * tile_bytes);
    frame(&mut cache, &[d, e], tile_bytes);
    assert!(!cache.holds(key, b) && !cache.holds(key, c));
    assert!(
        cache.holds(key, d) && cache.holds(key, e),
        "tiles composited this frame stay, over budget or not"
    );
}

#[test]
fn resize_releases_every_tile() {
    let Some(mut harness) = Harness::new() else {
        eprintln!("skipped: no wgpu adapter");
        return;
    };
    let key = LayerKey(1);
    let tiles = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let content = content(&harness, (0., 0.), no_mask().bounds, Paths::With);
    rasterize_and_assemble(&mut harness, content, &tiles);
    assert!(harness.state().layers.holds(key, coord(0, 0)));

    // What `WgpuRenderer::update_drawable_size` calls.
    TileCache::clear(&mut harness.state().layers);
    assert!(harness.state().layers.is_empty());

    // The next frame rasterizes the tiles it composites again.
    let content = content_again(&harness);
    let assembled = rasterize_and_assemble(&mut harness, content, &tiles);
    let direct = harness.render(
        &content_again(&harness),
        device_size(1024, 1024),
        background(),
    );
    assert_same_pixels(&assembled, &direct, 1024);
}

fn content_again(harness: &Harness) -> Scene {
    content(harness, (0., 0.), no_mask().bounds, Paths::With)
}

// --- layer helpers --- //

fn coord(x: i32, y: i32) -> TileCoord {
    TileCoord { x, y }
}

fn background() -> Rgba {
    rgba(0x336699ff)
}

fn layer_frame(key: LayerKey, generation: u64, content: Scene, dirty: &[TileCoord]) -> LayerFrame {
    LayerFrame {
        key,
        generation,
        background: background(),
        tile_size: TILE,
        content: content.into(),
        dirty_tiles: dirty.to_vec(),
    }
}

fn scene_layers(key: LayerKey, generation: u64, dirty: &[TileCoord]) -> SceneLayers {
    SceneLayers {
        frames: vec![layer_frame(key, generation, Scene::default(), dirty)],
    }
}

/// Draws a frame that rasterizes `tiles` of `content` and puts the tiles
/// together into one image, `tiles[0]` at its top left.
fn rasterize_and_assemble(harness: &mut Harness, content: Scene, tiles: &[(i32, i32)]) -> Vec<u8> {
    let key = LayerKey(1);
    let coords: Vec<TileCoord> = tiles.iter().map(|&(x, y)| coord(x, y)).collect();
    // The frame composites the tiles, where they were painted: tiles are
    // rasterized once a frame shows them.
    let layer = layer_frame(key, 1, content, &coords);
    let mut frame = Scene::default();
    for &tile in &coords {
        let bounds = layer.tile_bounds(tile);
        frame.insert_primitive(PolychromeSprite {
            order: 0,
            pad: 0,
            grayscale: false.into(),
            opacity: 1.,
            bounds,
            content_mask: ContentMask { bounds },
            corner_radii: Corners::default(),
            tile: AtlasTile {
                texture_id: layer_tile_texture_id(key),
                tile_id: layer_tile_id(tile),
                padding: 0,
                bounds: Bounds {
                    origin: point(DevicePixels(0), DevicePixels(0)),
                    size: device_size(TILE as i32, TILE as i32),
                },
            },
        });
    }
    frame.layers.frames.push(layer);
    frame.finish();
    harness.render(&frame, device_size(16, 16), background());

    let (min_x, min_y) = (tiles[0].0, tiles[0].1);
    let side = TILE as usize;
    let width = 2 * side;
    let mut image = vec![0; width * width * 4];
    for tile in coords {
        let texture = harness
            .state()
            .layers
            .tile_texture(key, tile)
            .expect("tile rasterized")
            .clone();
        let pixels = read_back(
            harness.device(),
            harness.queue(),
            &texture,
            harness.format(),
        );
        let x0 = (tile.x - min_x) as usize * side;
        let y0 = (tile.y - min_y) as usize * side;
        for y in 0..side {
            let from = y * side * 4;
            let to = ((y0 + y) * width + x0) * 4;
            image[to..to + side * 4].copy_from_slice(&pixels[from..from + side * 4]);
        }
    }
    image
}

/// Asserts two images are the same but for antialiased path edges one level
/// apart. Upstream's path tile shader evaluates curves at absolute device
/// coordinates, so a path moved into a tile's space rounds its crossings at
/// another f32 magnitude and an edge pixel's coverage can land one level off.
fn assert_same_pixels(actual: &[u8], expected: &[u8], width: usize) {
    assert_eq!(actual.len(), expected.len());
    let differing: Vec<(usize, usize)> = (0..actual.len() / 4)
        .filter(|i| {
            actual[i * 4..i * 4 + 4]
                .iter()
                .zip(&expected[i * 4..i * 4 + 4])
                .any(|(a, b)| a.abs_diff(*b) > 1)
        })
        .map(|i| (i % width, i / width))
        .collect();
    if differing.is_empty() {
        return;
    }
    let (min_x, max_x) = differing
        .iter()
        .fold((usize::MAX, 0), |(lo, hi), (x, _)| (lo.min(*x), hi.max(*x)));
    let (min_y, max_y) = differing
        .iter()
        .fold((usize::MAX, 0), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)));
    panic!(
        "{} pixels differ, within x {min_x}..={max_x}, y {min_y}..={max_y}; first at {:?}: {:?} instead of {:?}",
        differing.len(),
        differing[0],
        pixel(actual, width, differing[0].0, differing[0].1),
        pixel(expected, width, differing[0].0, differing[0].1),
    );
}

/// Content of every primitive kind, spread over the four tiles of
/// (0, 0)..(1024, 1024) and across their edges, moved by `offset` and
/// clipped to `clip`.
fn content(
    harness: &Harness,
    offset: (f32, f32),
    clip: Bounds<ScaledPixels>,
    paths: Paths,
) -> Scene {
    let mut scene = Scene::default();
    add_content(&mut scene, harness, offset, clip, paths);
    scene.finish();
    scene
}

/// Inserts [`content`]'s primitives into `scene`.
#[derive(Clone, Copy, PartialEq)]
enum Paths {
    With,
    Without,
    /// No path in the tiles; [`add_covered_paths`] over them.
    Covered,
}

fn add_content(
    scene: &mut Scene,
    harness: &Harness,
    offset: (f32, f32),
    clip: Bounds<ScaledPixels>,
    paths: Paths,
) {
    let (ox, oy) = offset;
    let at = |x: f32, y: f32, w: f32, h: f32| sp(x + ox, y + oy, w, h);
    let mask = |bounds: Bounds<ScaledPixels>| ContentMask {
        bounds: bounds.intersect(&clip),
    };

    scene.insert_primitive(Quad {
        content_mask: mask(clip),
        ..quad(at(100., 100., 200., 150.), Hsla::from(rgba(0xcc3322ff)))
    });
    scene.insert_primitive(Quad {
        bounds: at(450.5, 60., 150., 120.),
        content_mask: mask(at(0., 0., 1024., 1024.)),
        background: Hsla::from(rgba(0xeeeeeeff)).into(),
        border_color: Hsla::from(rgba(0x222222ff)),
        corner_radii: Corners::all(ScaledPixels(12.)),
        border_widths: Edges::all(ScaledPixels(3.)),
        ..Default::default()
    });
    // The shadow's tail crosses the tile edge its bounds stop short of.
    scene.insert_primitive(Shadow {
        order: 0,
        blur_radius: ScaledPixels(8.),
        bounds: at(380., 420., 120., 70.),
        corner_radii: Corners::all(ScaledPixels(6.)),
        content_mask: mask(clip),
        color: Hsla::from(rgba(0x00000080)),
        shape_bounds: at(380., 420., 120., 70.),
        shape_corner_radii: Corners::all(ScaledPixels(6.)),
        inset: false.into(),
        pad: 0,
    });
    scene.insert_primitive(Quad {
        bounds: at(600., 600., 300., 200.),
        content_mask: mask(clip),
        background: linear_gradient(
            45.,
            linear_color_stop(rgba(0xff0000ff), 0.),
            linear_color_stop(rgba(0x0000ffff), 1.),
        ),
        corner_radii: Corners::all(ScaledPixels(20.)),
        ..Default::default()
    });
    scene.insert_primitive(Underline {
        order: 0,
        pad: 0,
        bounds: at(50., 505., 900., 8.),
        content_mask: mask(clip),
        color: Hsla::from(rgba(0xffcc00ff)),
        thickness: ScaledPixels(2.),
        wavy: true.into(),
    });
    // A clipped quad whose mask crosses a tile edge.
    scene.insert_primitive(Quad {
        bounds: at(700., 200., 200., 200.),
        content_mask: mask(at(490., 250., 300., 100.)),
        background: Hsla::from(rgba(0x44aa44ff)).into(),
        ..Default::default()
    });

    if paths == Paths::With {
        add_path(scene, offset, clip);
    }

    let mono = glyph_tile(harness, 1, false);
    scene.insert_primitive(MonochromeSprite {
        order: 0,
        animation: Default::default(),
        bounds: at(505., 700., 16., 16.),
        content_mask: mask(clip),
        color: Hsla::from(rgba(0xffffffff)),
        tile: mono,
        transformation: TransformationMatrix::unit(),
    });
    if !harness.dual_source_blending {
        eprintln!("no dual-source blending: subpixel sprites left out");
    } else {
        let subpixel = glyph_tile(harness, 2, true);
        scene.insert_primitive(SubpixelSprite {
            order: 0,
            pad: 0,
            bounds: at(520., 505., 16., 16.),
            content_mask: mask(clip),
            color: Hsla::from(rgba(0x000000ff)),
            tile: subpixel,
            transformation: TransformationMatrix::unit(),
        });
    }
    scene.insert_primitive(PolychromeSprite {
        order: 0,
        pad: 0,
        grayscale: false.into(),
        opacity: 1.,
        bounds: at(300., 500., 20., 20.),
        content_mask: mask(clip),
        corner_radii: Corners::all(ScaledPixels(4.)),
        tile: image_tile(harness),
    });
}

/// A path of lines and a curve across a tile edge.
fn add_path(scene: &mut Scene, (ox, oy): (f32, f32), clip: Bounds<ScaledPixels>) {
    let mut path = PathBuilder::fill();
    path.move_to(point(px(480. + ox), px(300. + oy)));
    path.line_to(point(px(560.5 + ox), px(330. + oy)));
    path.curve_to(
        point(px(500. + ox), px(560. + oy)),
        point(px(600. + ox), px(450. + oy)),
    );
    path.line_to(point(px(480. + ox), px(300. + oy)));
    scene.insert_primitive(PaintedPath::new(
        path.build().expect("path"),
        1.,
        ContentMask {
            bounds: clip.map(|c| px(c.0)),
        },
        Hsla::from(rgba(0x8800ffcc)).into(),
    ));
}

/// What GPUI Kit draws for a table's rounded frame: paths filling corner
/// notches, a bordered quad and a glyph drawn over them, and a path nothing
/// covers, moved by `offset` and clipped to `clip`, in drawing order.
fn add_covered_paths(
    scene: &mut Scene,
    harness: &Harness,
    (ox, oy): (f32, f32),
    clip: Bounds<ScaledPixels>,
) {
    let mask = ContentMask { bounds: clip };
    for (x, y, dx, dy) in [
        (200., 330., 1., 1.),
        (330.5, 330., -1., 1.),
        (200., 410.25, 1., -1.),
    ] {
        let corner = point(px(x + ox), px(y + oy));
        let mut path = PathBuilder::fill();
        path.move_to(corner);
        path.line_to(corner + point(px(9. * dx), px(0.)));
        path.curve_to(corner + point(px(0.), px(9. * dy)), corner);
        path.line_to(corner);
        scene.insert_primitive(PaintedPath::new(
            path.build().expect("path"),
            1.,
            ContentMask {
                bounds: clip.map(|c| px(c.0)),
            },
            Hsla::from(rgba(0x3366ccff)).into(),
        ));
    }
    scene.insert_primitive(Quad {
        bounds: sp(200. + ox, 330. + oy, 130.5, 80.25),
        content_mask: mask,
        background: Hsla::from(rgba(0x00000000)).into(),
        border_color: Hsla::from(rgba(0x222222ff)),
        corner_radii: Corners::all(ScaledPixels(9.)),
        border_widths: Edges::all(ScaledPixels(1.)),
        ..Default::default()
    });
    scene.insert_primitive(MonochromeSprite {
        order: 0,
        animation: Default::default(),
        bounds: sp(204. + ox, 334. + oy, 16., 16.),
        content_mask: mask,
        color: Hsla::from(rgba(0xff8800ff)),
        tile: glyph_tile(harness, 1, false),
        transformation: TransformationMatrix::unit(),
    });
    let mut path = PathBuilder::fill();
    path.move_to(point(px(250. + ox), px(360. + oy)));
    path.line_to(point(px(290.5 + ox), px(372. + oy)));
    path.curve_to(
        point(px(255. + ox), px(400. + oy)),
        point(px(300. + ox), px(395. + oy)),
    );
    path.line_to(point(px(250. + ox), px(360. + oy)));
    scene.insert_primitive(PaintedPath::new(
        path.build().expect("path"),
        1.,
        ContentMask {
            bounds: clip.map(|c| px(c.0)),
        },
        Hsla::from(rgba(0x8800ffcc)).into(),
    ));
}

/// A 16×16 glyph of a made-up font, uploaded to the harness's atlas: a
/// monochrome one, or a subpixel one.
fn glyph_tile(harness: &Harness, glyph: u32, subpixel: bool) -> AtlasTile {
    let key = AtlasKey::Glyph(RenderGlyphParams {
        font_id: FontId(9_999),
        glyph_id: GlyphId(glyph),
        font_size: px(12.),
        subpixel_variant: point(0, 0),
        scale_factor: 1.,
        is_emoji: false,
        subpixel_rendering: subpixel,
        dilation: 0,
    });
    let bytes_per_pixel = if subpixel { 4 } else { 1 };
    let bytes: Vec<u8> = (0..16 * 16 * bytes_per_pixel)
        .map(|i| ((i * 37) % 256) as u8)
        .collect();
    harness
        .atlas
        .get_or_insert_with(key, &mut || {
            Ok(Some((device_size(16, 16), Cow::Owned(bytes.clone()))))
        })
        .expect("glyph uploaded")
        .expect("glyph tile")
}

/// A 20×20 image uploaded to the harness's atlas.
fn image_tile(harness: &Harness) -> AtlasTile {
    let key = AtlasKey::Image(RenderImageParams {
        image_id: ImageId(9_999),
        frame_index: 0,
    });
    let bytes: Vec<u8> = (0..20 * 20)
        .flat_map(|i: u32| {
            [
                (i * 7 % 256) as u8,
                (i * 13 % 256) as u8,
                (i * 3 % 256) as u8,
                255,
            ]
        })
        .collect();
    harness
        .atlas
        .get_or_insert_with(key, &mut || {
            Ok(Some((device_size(20, 20), Cow::Owned(bytes.clone()))))
        })
        .expect("image uploaded")
        .expect("image tile")
}

// --- helpers --- //

pub(super) fn sp(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(w), ScaledPixels(h)),
    }
}

/// A content mask that clips nothing the tests draw.
pub(super) fn no_mask() -> ContentMask<ScaledPixels> {
    ContentMask {
        bounds: sp(-10_000., -10_000., 20_000., 20_000.),
    }
}

pub(super) fn quad(bounds: Bounds<ScaledPixels>, color: Hsla) -> Quad {
    Quad {
        bounds,
        content_mask: no_mask(),
        background: color.into(),
        ..Default::default()
    }
}

pub(super) fn device_size(width: i32, height: i32) -> Size<DevicePixels> {
    size(DevicePixels(width), DevicePixels(height))
}

/// The RGBA bytes of the pixel at (`x`, `y`) of a `width`-wide readback.
pub(super) fn pixel(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let at = (y * width + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

const INITIAL_INSTANCE_CAPACITY: u64 = 2 * 1024 * 1024;

/// Draws scenes into textures without a surface, through the renderer's
/// pipelines and frame recording.
pub(super) struct Harness {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    format: wgpu::TextureFormat,
    atlas: WgpuAtlas,
    pipelines: WgpuPipelines,
    bind_group_layouts: WgpuBindGroupLayouts,
    atlas_sampler: wgpu::Sampler,
    rendering_params: RenderingParameters,
    globals_buffer: wgpu::Buffer,
    gamma_offset: u64,
    instance_buffer: wgpu::Buffer,
    instance_capacity: u64,
    instance_alignment: u64,
    state: FrameState,
    dynamic_textures: crate::fast::dynamic_textures::TextureStore,
    dual_source_blending: bool,
}

impl Harness {
    /// A harness on the first adapter wgpu offers without a surface, or
    /// `None` when there is none (the tests then skip).
    pub(super) fn new() -> Option<Harness> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL | wgpu::Backends::METAL,
            flags: wgpu::InstanceFlags::default(),
            backend_options: wgpu::BackendOptions::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            display: None,
        });
        let adapter = gpui::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let (device, queue, dual_source_blending, color_texture_format) =
            gpui::block_on(crate::WgpuContext::create_device(&adapter)).ok()?;
        let (device, queue) = (Arc::new(device), Arc::new(queue));

        // The surface's choice when it offers both.
        let usages = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let format = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ]
        .into_iter()
        .find(|format| {
            adapter
                .get_texture_format_features(*format)
                .allowed_usages
                .contains(usages)
        })?;

        let rendering_params = RenderingParameters::new();
        let bind_group_layouts = WgpuRendererCore::create_bind_group_layouts(&device, false);
        let pipelines = WgpuRendererCore::create_pipelines(
            &device,
            &bind_group_layouts,
            format,
            wgpu::CompositeAlphaMode::Opaque,
            dual_source_blending,
            false,
        );
        let atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let uniform_alignment = device.limits().min_uniform_buffer_offset_alignment as u64;
        let globals_size = size_of::<GlobalParams>() as u64;
        let gamma_size = size_of::<GammaParams>() as u64;
        let gamma_offset = globals_size.next_multiple_of(uniform_alignment);
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals_buffer"),
            size: gamma_offset + gamma_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_alignment = device.limits().min_storage_buffer_offset_alignment as u64;
        let instance_buffer = create_instance_buffer(&device, INITIAL_INSTANCE_CAPACITY);
        let atlas = WgpuAtlas::new(device.clone(), queue.clone(), color_texture_format);

        Some(Harness {
            device,
            queue,
            format,
            atlas,
            pipelines,
            bind_group_layouts,
            atlas_sampler,
            rendering_params,
            globals_buffer,
            gamma_offset,
            instance_buffer,
            instance_capacity: INITIAL_INSTANCE_CAPACITY,
            instance_alignment,
            state: FrameState::default(),
            dynamic_textures: crate::fast::dynamic_textures::TextureStore::default(),
            dual_source_blending,
        })
    }

    pub(super) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub(super) fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub(super) fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub(super) fn state(&mut self) -> &mut FrameState {
        &mut self.state
    }

    /// Draws `scene` into a `size` texture cleared to `clear`, as the
    /// renderer draws a frame, and returns its pixels as RGBA bytes, row by row.
    pub(super) fn render(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
        clear: Rgba,
    ) -> Vec<u8> {
        let (width, height) = (size.width.0 as u32, size.height.0 as u32);
        self.write_globals(width, height);
        self.atlas.before_frame();

        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("harness_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let clear = wgpu::Color {
            r: clear.r as f64,
            g: clear.g as f64,
            b: clear.b as f64,
            a: clear.a as f64,
        };
        crate::fast::frame::record_into(self, scene, &view, size, clear).expect("frame recorded");
        read_back(&self.device, &self.queue, &texture, self.format)
    }

    /// Writes the gamma parameters every scene's globals share.
    fn write_globals(&self, _width: u32, _height: u32) {
        let gamma = GammaParams {
            gamma_ratios: self.rendering_params.gamma_ratios,
            grayscale_enhanced_contrast: self.rendering_params.grayscale_enhanced_contrast,
            subpixel_enhanced_contrast: self.rendering_params.subpixel_enhanced_contrast,
            is_bgr: 0,
            _pad: 0,
        };
        self.queue.write_buffer(
            &self.globals_buffer,
            self.gamma_offset,
            bytemuck::bytes_of(&gamma),
        );
    }
}

impl FrameHost for Harness {
    fn frame_state(&mut self) -> &mut FrameState {
        &mut self.state
    }

    fn instance_data_alignment(&self) -> u64 {
        self.instance_alignment.max(1)
    }

    fn reserve_instance_data(&mut self, size: u64) -> Result<()> {
        if size > self.instance_capacity {
            self.instance_capacity = size.next_power_of_two();
            self.instance_buffer = create_instance_buffer(&self.device, self.instance_capacity);
        }
        Ok(())
    }

    fn target(&self) -> Result<FrameTarget<'_>> {
        Ok(FrameTarget {
            dynamic_textures: &self.dynamic_textures,
            device: &self.device,
            queue: &self.queue,
            pipelines: &self.pipelines,
            bind_group_layouts: &self.bind_group_layouts,
            atlas: &self.atlas,
            atlas_sampler: &self.atlas_sampler,
            instance_data: crate::fast::frame::InstanceSource::Storage(&self.instance_buffer),
            globals_buffer: &self.globals_buffer,
            gamma_offset: self.gamma_offset,
            gamma_size: size_of::<GammaParams>() as u64,
            format: self.format,
            premultiplied_alpha: false,
        })
    }
}

fn create_instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("instance_buffer"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The pixels of `texture` as RGBA bytes, row by row.
pub(super) fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    format: wgpu::TextureFormat,
) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    let row = width * 4;
    let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("harness_readback"),
        size: (padded_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("harness_readback"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| {
        result.expect("readback mapped")
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .expect("device polled");
    let mapped = slice.get_mapped_range().expect("buffer mapped");
    let mut pixels = Vec::with_capacity((row * height) as usize);
    for y in 0..height {
        let start = (y * padded_row) as usize;
        pixels.extend_from_slice(&mapped[start..start + row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    if format == wgpu::TextureFormat::Bgra8Unorm {
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
    }
    pixels
}
