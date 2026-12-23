//! Keep the native material behind GPUI's event-handling view.
use objc2::{MainThreadMarker, class, msg_send, runtime::AnyObject};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_quartz_core::CAMetalLayer;

pub(super) fn update(layer: &CAMetalLayer, tag: Option<&gpui::Quad>) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    // SAFETY: AppKit owns these views throughout the synchronous main-thread
    // draw. Only GPUI's popup view gets a sibling, removed on solid reuse.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        let mut view: *mut AnyObject = std::ptr::null_mut();
        for i in 0..count {
            let panel: *mut AnyObject = msg_send![windows, objectAtIndex: i];
            if (*panel).class().name().to_bytes() != b"GPUIBeyondWindowPanel" {
                continue;
            }
            let content: *mut AnyObject = msg_send![panel, contentView];
            let backing: *const CAMetalLayer = msg_send![content, layer];
            if std::ptr::eq(backing, layer) {
                view = content;
                break;
            }
        }
        if view.is_null() {
            return false;
        }
        let parent: *mut AnyObject = msg_send![view, superview];
        if parent.is_null() {
            return false;
        }
        let identifier = objc2_foundation::NSString::from_str("CompressO.popup.blur");
        let views: *mut AnyObject = msg_send![parent, subviews];
        let count: usize = msg_send![views, count];
        let mut effect: *mut AnyObject = std::ptr::null_mut();
        for i in 0..count {
            let child: *mut AnyObject = msg_send![views, objectAtIndex: i];
            if (*child).class().name().to_bytes() == b"NSVisualEffectView" {
                let name: *mut AnyObject = msg_send![child, identifier];
                if name.is_null() {
                    continue;
                }
                let matches: bool = msg_send![name, isEqualToString: &*identifier];
                if !matches {
                    continue;
                }
                effect = child;
                break;
            }
        }
        let Some(q) = tag else {
            if !effect.is_null() {
                let _: () = msg_send![effect, removeFromSuperview];
            }
            return false;
        };
        let scale: f64 = msg_send![layer, contentsScale];
        let frame: CGRect = msg_send![view, frame];
        let w = q.bounds.size.width.0 as f64 / scale;
        let h = q.bounds.size.height.0 as f64 / scale;
        let x = q.bounds.origin.x.0 as f64 / scale;
        let y = q.bounds.origin.y.0 as f64 / scale;
        let flipped: bool = msg_send![parent, isFlipped];
        let origin = CGPoint::new(
            frame.origin.x + x,
            frame.origin.y
                + if flipped {
                    y
                } else {
                    frame.size.height - y - h
                },
        );
        let rect = CGRect::new(origin, CGSize::new(w, h));
        if effect.is_null() {
            let alloc: *mut AnyObject = msg_send![class!(NSVisualEffectView), alloc];
            effect = msg_send![alloc, initWithFrame: rect];
            if effect.is_null() {
                return false;
            }
            let _: () = msg_send![effect, setIdentifier: &*identifier];
            let _: () = msg_send![effect, setBlendingMode: 0isize]; // behind window
            let _: () = msg_send![effect, setMaterial: 5isize]; // menu
            let _: () = msg_send![effect, setState: 1isize]; // active
            let _: () = msg_send![effect, setWantsLayer: true];
            let _: () =
                msg_send![parent, addSubview: effect, positioned: -1isize, relativeTo: view];
            let _: () = msg_send![effect, release];
        } else {
            let _: () = msg_send![effect, setFrame: rect];
        }
        let mask: *mut AnyObject = msg_send![effect, layer];
        let name = objc2_foundation::NSString::from_str(if q.border_color.s == 0.45 {
            "NSAppearanceNameDarkAqua"
        } else {
            "NSAppearanceNameAqua"
        });
        let appearance: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: &*name];
        let _: () = msg_send![effect, setAppearance: appearance];
        let _: () = msg_send![mask, setCornerRadius: q.border_color.l as f64 * 256. / scale];
        let _: () = msg_send![mask, setMasksToBounds: true];
        true
    }
}
