//! GPUI's visual HWND includes motion and shadow gutters.
//! Keep Acrylic behind only the content, below both GPUI popup windows.
use std::{cell::Cell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{s, w},
};

#[repr(C)]
struct Attribute {
    kind: i32,
    data: *const i32,
    len: usize,
}

fn acrylic(hwnd: HWND) -> bool {
    // Resolve the optional user32 API at runtime so unsupported hosts stay opaque.
    unsafe {
        let Ok(module) = GetModuleHandleA(s!("user32.dll")) else {
            return false;
        };
        let Some(addr) = GetProcAddress(module, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let set: unsafe extern "system" fn(HWND, *const Attribute) -> i32 =
            std::mem::transmute(addr);
        // ACCENT_ENABLE_ACRYLICBLURBEHIND, no border, minimal tint (GPUI paints the tint).
        let policy = [4, 0, 0x01000000, 0];
        set(
            hwnd,
            &Attribute {
                kind: 19,
                data: policy.as_ptr(),
                len: std::mem::size_of_val(&policy),
            },
        ) != 0
    }
}

pub(super) struct Material {
    visual: HWND,
    plate: HWND,
    bounds: Cell<[i32; 4]>,
    placing: Cell<bool>,
    attached: Cell<bool>,
}

impl Material {
    fn new(visual: HWND) -> Option<Rc<Self>> {
        unsafe {
            let owner = GetWindow(visual, GW_OWNER).ok()?;
            let plate = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                Some(owner),
                None,
                None,
                None,
            )
            .ok()?;
            let m = Rc::new(Self {
                visual,
                plate,
                bounds: Cell::new([0; 4]),
                placing: Cell::new(false),
                attached: Cell::new(false),
            });
            if !acrylic(plate) {
                return None;
            }
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                plate,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&round).cast(),
                std::mem::size_of_val(&round) as u32,
            );
            // The surface owns this stable allocation until the subclass is removed.
            if !SetWindowSubclass(visual, Some(follow), 1, Rc::as_ptr(&m) as usize).as_bool() {
                return None;
            }
            m.attached.set(true);
            Some(m)
        }
    }

    fn place(&self) {
        if self.placing.replace(true) {
            return;
        }
        unsafe {
            let mut r = RECT::default();
            if IsWindowVisible(self.visual).as_bool() && GetWindowRect(self.visual, &mut r).is_ok()
            {
                let [x, y, w, h] = self.bounds.get();
                let _ = SetWindowPos(
                    self.plate,
                    Some(self.visual),
                    r.left + x,
                    r.top + y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(self.plate, SW_HIDE);
            }
        }
        self.placing.set(false);
    }
}

unsafe extern "system" fn follow(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let m = &*(data as *const Material);
        match msg {
            WM_WINDOWPOSCHANGED => m.place(),
            WM_NCDESTROY => {
                m.attached.set(false);
                let _ = RemoveWindowSubclass(hwnd, Some(follow), id);
                let _ = ShowWindow(m.plate, SW_HIDE);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

impl Drop for Material {
    fn drop(&mut self) {
        unsafe {
            if self.attached.get() {
                let _ = RemoveWindowSubclass(self.visual, Some(follow), 1);
            }
            let _ = DestroyWindow(self.plate);
        }
    }
}

pub(super) fn update(hwnd: HWND, scene: &gpui::Scene, active: &mut Option<Rc<Material>>) -> bool {
    let Some(q) = scene.quads.iter().find(|q| crate::backdrop::native(q)) else {
        *active = None;
        return false;
    };
    if active.is_none() && !crate::backdrop::disabled() {
        *active = Material::new(hwnd);
    }
    let Some(m) = active else { return false };
    let b = q.bounds;
    let bounds = [
        b.origin.x.0.round() as i32,
        b.origin.y.0.round() as i32,
        b.size.width.0.round() as i32,
        b.size.height.0.round() as i32,
    ];
    if m.bounds.replace(bounds) != bounds {
        m.place()
    }
    true
}
