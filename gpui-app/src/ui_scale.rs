//! GPUI uses both fixed pixels and rems. Apply zoom at the native window
//! boundary so layout, glyph rasterization and hit testing share one scale.
//! Keep desktop coordinates (window bounds and monitor placement) native.
use gpui_kit::*;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};
use smallvec::SmallVec;
use std::{
    cell::Cell,
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub const STEPS: [u16; 6] = [75, 100, 125, 150, 175, 200];

thread_local! {
    static PERCENT: Cell<Option<u16>> = const { Cell::new(None) };
    static NATIVE: Cell<f32> = const { Cell::new(1.) };
}

// macOS exposes points. Its Retina backing factor controls pixel density,
// so 100% must retain that factor. On Windows and Linux use display DPI.
fn automatic(native: f32) -> f32 {
    if cfg!(target_os = "macos") {
        1.
    } else {
        native
    }
}

fn ratio(percent: Option<u16>, detected: f32) -> f32 {
    percent
        .filter(|p| STEPS.contains(p))
        .map_or(1., |p| p as f32 / 100. / detected)
}

fn zoom(native: f32) -> f32 {
    ratio(PERCENT.get(), automatic(native))
}

pub fn detected_percent() -> u16 {
    (automatic(NATIVE.get()) * 100.).round() as u16
}

pub fn popup_zoom() -> f32 {
    zoom(NATIVE.get())
}

pub fn apply(percent: Option<u16>, window: &mut Window, cx: &mut App) {
    PERCENT.set(percent);
    window.bounds_changed(cx);
    cx.refresh_windows();
}

pub fn application() -> Application {
    let pref = crate::core::settings::load_ui_preferences().ui_scale;
    PERCENT.set(pref.filter(|p| STEPS.contains(p)));
    Application::with_platform(Rc::new(ScaledPlatform {
        inner: platform::current_platform(false),
    }))
}

struct ScaledPlatform {
    inner: Rc<dyn Platform>,
}

struct ScaledWindow {
    inner: Box<dyn PlatformWindow>,
    native: Rc<Cell<f32>>,
    fixed_zoom: Option<f32>,
}

impl HasWindowHandle for ScaledWindow {
    fn window_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        self.inner.window_handle()
    }
}

impl HasDisplayHandle for ScaledWindow {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        self.inner.display_handle()
    }
}

fn scale_input(input: &mut PlatformInput, factor: f32) {
    if factor == 1. {
        return;
    }
    use PlatformInput::*;
    let position = match input {
        MouseDown(e) => &mut e.position,
        MouseUp(e) => &mut e.position,
        MouseMove(e) => &mut e.position,
        MouseExited(e) => &mut e.position,
        MousePressure(e) => &mut e.position,
        Pinch(e) => &mut e.position,
        Scroll(e) => {
            if let ScrollDelta::Pixels(delta) = &mut e.delta {
                *delta = *delta / factor;
            }
            &mut e.position
        }
        Touch(e) => {
            e.predicted_position = e.predicted_position.map(|p| p / factor);
            &mut e.position
        }
        TouchDrag(e) => {
            e.start_position = e.start_position / factor;
            &mut e.position
        }
        LongPress(e) => {
            e.start_position = e.start_position / factor;
            &mut e.position
        }
        BackGesture(e) => &mut e.start_position,
        FileDrop(
            FileDropEvent::Entered { position, .. }
            | FileDropEvent::Pending { position }
            | FileDropEvent::Submit { position },
        ) => position,
        _ => return,
    };
    *position = *position / factor;
}

// Forward platform services unchanged, including optional methods whose
// trait defaults would otherwise disable native integrations.
macro_rules! forward {
    ($($(#[$attr:meta])* $name:ident($this:ident $(,$arg:ident: $ty:ty)*) $(-> $out:ty)?;)*) => {$(
        $(#[$attr])*
        fn $name(&$this, $($arg:$ty),*) $(-> $out)? { $this.inner.$name($($arg),*) }
    )*};
}

impl Platform for ScaledPlatform {
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        let fixed_zoom = (!matches!(options.kind, WindowKind::Normal)).then(popup_zoom);
        let inner = self.inner.open_window(handle, options)?;
        let native = Rc::new(Cell::new(inner.scale_factor()));
        Ok(Box::new(ScaledWindow {
            inner,
            native,
            fixed_zoom,
        }))
    }

    fn update_jump_list(
        &self,
        menus: Vec<MenuItem>,
        entries: Vec<SmallVec<[PathBuf; 2]>>,
    ) -> Task<Vec<SmallVec<[PathBuf; 2]>>> {
        self.inner.update_jump_list(menus, entries)
    }
    forward! {
        platform_info(self) -> PlatformInfo;
        background_executor(self) -> BackgroundExecutor;
        foreground_executor(self) -> ForegroundExecutor;
        text_system(self) -> Arc<dyn PlatformTextSystem>;
        run(self, on_finish_launching: Box<dyn 'static + FnOnce()>);
        quit(self);
        set_initial_windowing(self, _request: WindowingRequest);
        request_windowing(self, _request: WindowingRequest) -> Task<Result<()>>;
        restart(self, binary_path: Option<PathBuf>, arguments: Vec<OsString>);
        activate(self, ignoring_other_apps: bool);
        set_activation_policy(self, _policy: ActivationPolicy);
        hide(self);
        hide_other_apps(self);
        unhide_other_apps(self);
        displays(self) -> Vec<Rc<dyn PlatformDisplay>>;
        primary_display(self) -> Option<Rc<dyn PlatformDisplay>>;
        on_displays_changed(self, callback: Box<dyn FnMut()>);
        active_window(self) -> Option<AnyWindowHandle>;
        window_stack(self) -> Option<Vec<AnyWindowHandle>>;
        is_screen_capture_supported(self) -> bool;
        screen_capture_sources(self) -> futures_channel::oneshot::Receiver<Result<Vec<Rc<dyn ScreenCaptureSource>>>>;
        window_appearance(self) -> WindowAppearance;
        set_window_appearance(self, _appearance: Option<WindowAppearance>);
        button_layout(self) -> Option<WindowButtonLayout>;
        text_scale_factor(self) -> f32;
        on_text_scale_factor_change(self, _callback: Box<dyn FnMut()>);
        open_url(self, url: &str);
        on_open_urls(self, callback: Box<dyn FnMut(Vec<String>)>);
        register_url_scheme(self, url: &str) -> Task<Result<()>>;
        prompt_for_paths(self, options: PathPromptOptions) -> futures_channel::oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
        prompt_for_new_path(self, directory: &Path, suggested_name: Option<&str>) -> futures_channel::oneshot::Receiver<Result<Option<PathBuf>>>;
        can_select_mixed_files_and_dirs(self) -> bool;
        reveal_path(self, path: &Path);
        open_with_system(self, path: &Path);
        on_quit(self, callback: Box<dyn FnMut() -> bool>);
        on_reopen(self, callback: Box<dyn FnMut()>);
        on_system_sleep(self, callback: Box<dyn FnMut()>);
        on_system_wake(self, callback: Box<dyn FnMut()>);
        on_app_lifecycle(self, _callback: Box<dyn FnMut(AppLifecyclePhase)>);
        on_memory_warning(self, _callback: Box<dyn FnMut()>);
        gestures(self) -> Option<Rc<dyn PlatformGestures>>;
        set_menus(self, menus: Vec<Menu>, keymap: &Keymap);
        get_menus(self) -> Option<Vec<OwnedMenu>>;
        set_dock_menu(self, menu: Vec<MenuItem>, keymap: &Keymap);
        perform_dock_menu_action(self, _action: usize);
        add_recent_document(self, _path: &Path);
        on_app_menu_action(self, callback: Box<dyn FnMut(&dyn Action)>);
        on_will_open_app_menu(self, callback: Box<dyn FnMut()>);
        on_validate_app_menu_command(self, callback: Box<dyn FnMut(&dyn Action) -> bool>);
        debug_state(self) -> serde_json::Value;
        thermal_state(self) -> ThermalState;
        on_thermal_state_change(self, callback: Box<dyn FnMut()>);
        prevent_idle_sleep(self, reason: &str) -> Task<Result<ActivityGuard>>;
        power_mode(self) -> PowerMode;
        on_power_mode_change(self, _callback: Box<dyn FnMut()>);
        set_app_identity(self, identifier: &str, name: &str);
        show_system_notification(self, notification: SystemNotification);
        dismiss_system_notification(self, tag: &str) -> Task<()>;
        on_system_notification_response(self, callback: Box<dyn FnMut(SystemNotificationResponse)>);
        compositor_name(self) -> &'static str;
        graphical_environment(self) -> Option<GraphicalEnvironment>;
        app_path(self) -> Result<PathBuf>;
        path_for_auxiliary_executable(self, name: &str) -> Result<PathBuf>;
        set_cursor_style(self, style: CursorStyle);
        hide_cursor_until_mouse_moves(self);
        is_cursor_visible(self) -> bool;
        should_auto_hide_scrollbars(self) -> bool;
        read_from_clipboard(self) -> Option<ClipboardItem>;
        write_to_clipboard(self, item: ClipboardItem);
        read_from_clipboard_async(self) -> Task<Result<Option<ClipboardItem>, ClipboardReadError>>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))] read_from_primary(self) -> Option<ClipboardItem>;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))] write_to_primary(self, item: ClipboardItem);
        #[cfg(target_os = "macos")] read_from_find_pasteboard(self) -> Option<ClipboardItem>;
        #[cfg(target_os = "macos")] write_to_find_pasteboard(self, item: ClipboardItem);
        write_credentials(self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
        #[cfg(target_os = "macos")] write_credentials_if_not_exists(self, _url: &str, _username: &str, _password: &[u8]) -> Task<Result<bool>>;
        read_credentials(self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
        delete_credentials(self, url: &str) -> Task<Result<()>>;
        keyboard_layout(self) -> Box<dyn PlatformKeyboardLayout>;
        keyboard_mapper(self) -> Rc<dyn PlatformKeyboardMapper>;
        on_keyboard_layout_change(self, callback: Box<dyn FnMut()>);
    }
}

impl ScaledWindow {
    fn zoom(&self) -> f32 {
        self.fixed_zoom.unwrap_or_else(|| zoom(self.native.get()))
    }
}

impl PlatformWindow for ScaledWindow {
    fn scale_factor(&self) -> f32 {
        let native = self.inner.scale_factor();
        self.native.set(native);
        if self.fixed_zoom.is_none() {
            NATIVE.set(native);
        }
        native * self.zoom()
    }

    fn content_size(&self) -> Size<Pixels> {
        self.inner.content_size()
            / self
                .fixed_zoom
                .unwrap_or_else(|| zoom(self.inner.scale_factor()))
    }

    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.inner.visual_viewport_bounds().map(|p| p / self.zoom())
    }

    fn resize(&mut self, size: Size<Pixels>) {
        self.inner.resize(size.map(|p| p * self.zoom()));
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.inner.mouse_position() / self.zoom()
    }

    fn on_resize(&self, mut callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        let native = self.native.clone();
        let fixed = self.fixed_zoom;
        self.inner.on_resize(Box::new(move |size, dpi| {
            native.set(dpi);
            let factor = fixed.unwrap_or_else(|| zoom(dpi));
            callback(size / factor, dpi * factor);
        }));
    }

    fn on_input(&self, mut callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        let native = self.native.clone();
        let fixed = self.fixed_zoom;
        self.inner.on_input(Box::new(move |mut input| {
            scale_input(&mut input, fixed.unwrap_or_else(|| zoom(native.get())));
            callback(input)
        }));
    }

    fn update_ime_position(&self, bounds: Bounds<Pixels>) {
        self.inner
            .update_ime_position(bounds.map(|p| p * self.zoom()));
    }

    unsafe fn attach_native_view(
        &self,
        id: NativeViewId,
        view: std::ptr::NonNull<std::ffi::c_void>,
    ) -> Option<Box<dyn std::any::Any>> {
        // SAFETY: the handle and lifetime contract are forwarded unchanged.
        unsafe { self.inner.attach_native_view(id, view) }
    }
    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.inner.set_input_handler(input_handler)
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.inner.take_input_handler()
    }
    fn set_text_input_configuration(&mut self, _configuration: TextInputConfiguration) {
        self.inner.set_text_input_configuration(_configuration)
    }
    fn set_title(&mut self, title: &str) {
        self.inner.set_title(title)
    }
    fn set_edited(&mut self, _edited: bool) {
        self.inner.set_edited(_edited)
    }
    fn set_app_id(&mut self, _app_id: &str) {
        self.inner.set_app_id(_app_id)
    }
    fn map_window(&mut self) -> Result<()> {
        self.inner.map_window()
    }

    forward! {
        bounds(self) -> Bounds<Pixels>;
        is_maximized(self) -> bool;
        window_bounds(self) -> WindowBounds;
        on_visual_viewport_changed(self, _callback: Box<dyn FnMut()>);
        prepare_frame(self) -> bool;
        appearance(self) -> WindowAppearance;
        display(self) -> Option<Rc<dyn PlatformDisplay>>;
        modifiers(self) -> Modifiers;
        capslock(self) -> Capslock;
        prompt(self, level: PromptLevel, msg: &str, detail: Option<&str>, answers: &[PromptButton]) -> Option<futures_channel::oneshot::Receiver<usize>>;
        activate(self);
        request_attention(self);
        is_active(self) -> bool;
        visibility(self) -> WindowVisibility;
        is_hovered(self) -> bool;
        background_appearance(self) -> WindowBackgroundAppearance;
        set_background_appearance(self, background_appearance: WindowBackgroundAppearance);
        minimize(self);
        zoom(self);
        toggle_fullscreen(self);
        is_fullscreen(self) -> bool;
        debug_state(self) -> serde_json::Value;
        frame_waker(self) -> Option<Rc<dyn Fn()>>;
        on_request_frame(self, callback: Box<dyn FnMut(RequestFrameOptions)>);
        on_active_status_change(self, callback: Box<dyn FnMut(bool)>);
        on_visibility_change(self, callback: Box<dyn FnMut(WindowVisibility)>);
        on_hover_status_change(self, callback: Box<dyn FnMut(bool)>);
        on_moved(self, callback: Box<dyn FnMut()>);
        on_display_changed(self, callback: Box<dyn FnMut()>);
        on_should_close(self, callback: Box<dyn FnMut() -> bool>);
        on_hit_test_window_control(self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>);
        on_close(self, callback: Box<dyn FnOnce()>);
        set_focused_native_view(self, _id: Option<NativeViewId>);
        on_hit_test_native_view(self, _callback: Box<dyn FnMut(Point<Pixels>) -> Option<NativeViewId>>);
        on_native_view_focused(self, _callback: Box<dyn FnMut(NativeViewId)>);
        on_key_down_before_native_view(self, _callback: Box<dyn FnMut(KeyDownEvent) -> bool>);
        on_appearance_changed(self, callback: Box<dyn FnMut()>);
        on_button_layout_changed(self, _callback: Box<dyn FnMut()>);
        draw(self, scene: &Scene);
        draw_composed(self, scene: ComposedScene<'_>);
        enable_window_composition(self) -> Result<()>;
        create_native_surface(self) -> Result<Rc<dyn PlatformSurfaceAttachment>>;
        set_composition_order(self, _fast_surfaces: &[PlatformCompositionSurface]) -> Result<()>;
        popup_host(self) -> Option<&dyn PlatformPopupHost>;
        schedule_frame(self);
        sprite_atlas(self) -> Arc<dyn PlatformAtlas>;
        is_subpixel_rendering_supported(self) -> bool;
        get_title(self) -> String;
        tabbed_windows(self) -> Option<Vec<SystemWindowTab>>;
        tab_bar_visible(self) -> bool;
        set_document_path(self, _path: Option<&std::path::Path>);
        can_preview_files(self) -> bool;
        preview_file(self, _path: &Path, _dismiss_keystrokes: Vec<KeybindingKeystroke>);
        toggle_simple_fullscreen(self);
        is_simple_fullscreen(self) -> bool;
        #[cfg(target_os = "macos")] set_traffic_light_position(self, _position: Point<Pixels>);
        #[cfg(target_os = "macos")] set_native_titlebar_visibility(self, _visible: bool);
        show_character_palette(self);
        titlebar_double_click(self, _is_resizable: bool, _is_minimizable: bool);
        on_move_tab_to_new_window(self, _callback: Box<dyn FnMut()>);
        on_merge_all_windows(self, _callback: Box<dyn FnMut()>);
        on_select_previous_tab(self, _callback: Box<dyn FnMut()>);
        on_select_next_tab(self, _callback: Box<dyn FnMut()>);
        on_toggle_tab_bar(self, _callback: Box<dyn FnMut()>);
        merge_all_windows(self);
        move_tab_to_new_window(self);
        toggle_window_tab_overview(self);
        set_tabbing_identifier(self, _identifier: Option<String>);
        native_window_state(self) -> Option<Vec<u8>>;
        restore_native_window_state(self, _state: &[u8]);
        #[cfg(target_os = "windows")] get_raw_handle(self) -> windows::Win32::Foundation::HWND;
        inner_window_bounds(self) -> WindowBounds;
        request_decorations(self, _decorations: WindowDecorations);
        show_window_menu(self, _position: Point<Pixels>);
        start_window_move(self);
        can_start_external_drag(self) -> bool;
        start_external_drag(self, _payload: &ExternalDragPayload) -> bool;
        start_window_resize(self, _edge: ResizeEdge);
        set_exclusive_zone(self, _zone: Pixels);
        #[cfg(target_os = "linux")] set_exclusive_edge(self, _edge: layer_shell::Anchor);
        set_input_region(self, _region: Option<&[Bounds<Pixels>]>);
        window_decorations(self) -> Decorations;
        window_controls(self) -> WindowControls;
        set_client_inset(self, _inset: Pixels);
        set_client_corner_radii(self, _radii: Corners<Pixels>);
        gpu_specs(self) -> Option<GpuSpecs>;
        insets(self) -> WindowInsets;
        on_insets_changed(self, _callback: Box<dyn FnMut(WindowInsets)>);
        set_back_handler(self, _callback: Box<dyn FnMut()>);
        set_back_enabled(self, _enabled: bool);
        show_soft_keyboard(self);
        hide_soft_keyboard(self);
        text_input_state_changed(self, _change: TextInputStateChange);
        play_system_bell(self);
        a11y_init(self, _callbacks: A11yCallbacks);
        a11y_tree_update(self, _tree_update: accesskit::TreeUpdate);
        a11y_update_window_bounds(self);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        point, px, ratio, scale_input, FileDropEvent, MouseDownEvent, PlatformInput, STEPS,
    };

    #[test]
    fn scale_is_absolute_and_invalid_preferences_use_automatic() {
        assert_eq!(ratio(None, 1.5), 1.);
        assert_eq!(ratio(Some(0), 1.5), 1.);
        assert_eq!(ratio(Some(150), 1.5), 1.);
        assert_eq!(ratio(Some(100), 1.5) * 1.5, 1.);
        for percent in STEPS {
            let factor = ratio(Some(percent), 1.);
            assert_eq!(factor * 100., percent as f32);
        }
    }

    #[test]
    fn scaled_clicks_and_drops_land_in_layout_coordinates() {
        let position = point(px(375.), px(125.));
        let expected = point(px(300.), px(100.));
        let mut click = PlatformInput::MouseDown(MouseDownEvent {
            position,
            ..Default::default()
        });
        let mut drop = PlatformInput::FileDrop(FileDropEvent::Submit { position });
        scale_input(&mut click, 1.25);
        scale_input(&mut drop, 1.25);
        assert!(matches!(click, PlatformInput::MouseDown(e) if e.position == expected));
        assert!(
            matches!(drop, PlatformInput::FileDrop(FileDropEvent::Submit{position}) if position == expected)
        );
    }

    #[test]
    fn existing_profiles_default_to_automatic_and_explicit_choice_round_trips() {
        use crate::core::settings::UiPreferences;
        let mut prefs: UiPreferences = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs.ui_scale, None);
        prefs.ui_scale = Some(125);
        let value = serde_json::to_value(prefs).unwrap();
        assert_eq!(value["uiScale"], 125);
        assert_eq!(
            serde_json::from_value::<UiPreferences>(value)
                .unwrap()
                .ui_scale,
            Some(125)
        );
    }
}
