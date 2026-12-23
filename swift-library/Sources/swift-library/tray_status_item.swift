import AppKit
import Foundation

@MainActor
private final class MenuBarStorage {
    static var statusItem: NSStatusItem? = nil
    static var clickTarget: MenuBarClickTarget? = nil
    static var dropDelegate: MenuBarDropDelegate? = nil
    static var openAppLabel: String = "Open App"
    static var quitAppLabel: String = "Quit App"
}

/// Converts the status bar button's AppKit screen frame (bottom-left origin) into
/// GPUI's top-left screen coordinate space (using the primary display's height).
@MainActor
private func statusButtonTopLeftRect(_ button: NSStatusBarButton) -> (Double, Double, Double, Double) {
    guard let win = button.window else {
        return (0, 24, 24, 22)
    }
    let frame = win.frame
    let primaryH = NSScreen.screens.first?.frame.height ?? NSScreen.main?.frame.height ?? 900.0
    let topY = primaryH - (frame.origin.y + frame.size.height)
    return (Double(frame.origin.x), Double(topY), Double(frame.size.width), Double(frame.size.height))
}

@MainActor
private final class MenuBarClickTarget: NSObject {
    @objc func handleClick(_ sender: Any?) {
        guard let item = MenuBarStorage.statusItem, let button = item.button else { return }
        if let event = NSApp.currentEvent,
           event.type == .rightMouseUp
            || event.type == .rightMouseDown
            || (event.type == .leftMouseUp && event.modifierFlags.contains(.control))
        {
            showContextMenu(item: item, button: button)
            return
        }
        let (x, y, w, h) = statusButtonTopLeftRect(button)
        on_tray_icon_clicked(x, y, w, h, false)
    }

    private func showContextMenu(item: NSStatusItem, button: NSStatusBarButton) {
        let menu = NSMenu()
        let openItem = NSMenuItem(
            title: MenuBarStorage.openAppLabel,
            action: #selector(handleOpenApp(_:)),
            keyEquivalent: ""
        )
        openItem.target = self
        menu.addItem(openItem)

        let quitItem = NSMenuItem(
            title: MenuBarStorage.quitAppLabel,
            action: #selector(handleQuitApp(_:)),
            keyEquivalent: ""
        )
        quitItem.target = self
        menu.addItem(quitItem)

        // Attach temporarily so performClick pops it right under the status bar icon,
        // then clear so normal left-click continues to toggle our popover.
        item.menu = menu
        button.performClick(nil)
        item.menu = nil
    }

    @objc func handleOpenApp(_ sender: Any?) {
        on_tray_menu_action("open")
    }

    @objc func handleQuitApp(_ sender: Any?) {
        on_tray_menu_action("quit")
    }
}

@MainActor
private final class MenuBarDropDelegate: NSObject, NSWindowDelegate, NSDraggingDestination {
    func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        if let button = MenuBarStorage.statusItem?.button {
            let (x, y, w, h) = statusButtonTopLeftRect(button)
            on_tray_icon_clicked(x, y, w, h, true)
        }
        return .copy
    }

    func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        return .copy
    }

    func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let urls =
            sender.draggingPasteboard.readObjects(
                forClasses: [NSURL.self],
                options: [.urlReadingFileURLsOnly: true]
            ) as? [URL] ?? []
        guard !urls.isEmpty,
            let data = try? JSONSerialization.data(withJSONObject: urls.map { $0.path }),
            let pathsJson = String(data: data, encoding: .utf8)
        else { return false }
        on_tray_icon_files_dropped(pathsJson)
        return true
    }
}

public func initMenuBarItem(iconPngPath: RustString, openLabel: RustString, quitLabel: RustString) {
    let iconPath = iconPngPath.toString()
    let openTitle = openLabel.toString()
    let quitTitle = quitLabel.toString()
    DispatchQueue.main.async {
        MenuBarStorage.openAppLabel = openTitle
        MenuBarStorage.quitAppLabel = quitTitle
        if MenuBarStorage.statusItem != nil {
            return
        }
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            if let img = NSImage(contentsOfFile: iconPath) {
                img.size = NSSize(width: 17, height: 18)
                img.isTemplate = true
                button.image = img
                button.imagePosition = .imageLeading
            } else {
                button.title = "C"
            }
            let target = MenuBarClickTarget()
            button.target = target
            button.action = #selector(MenuBarClickTarget.handleClick(_:))
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            MenuBarStorage.clickTarget = target

            if let statusWindow = button.window {
                let dropDel = MenuBarDropDelegate()
                statusWindow.registerForDraggedTypes([.fileURL])
                statusWindow.delegate = dropDel
                MenuBarStorage.dropDelegate = dropDel
            }
        }
        MenuBarStorage.statusItem = item
    }
}

public func destroyMenuBarItem() {
    DispatchQueue.main.async {
        if let item = MenuBarStorage.statusItem {
            NSStatusBar.system.removeStatusItem(item)
            MenuBarStorage.statusItem = nil
            MenuBarStorage.clickTarget = nil
            MenuBarStorage.dropDelegate = nil
        }
    }
}

public func setMenuBarProgressTitle(title: RustString) {
    let titleStr = title.toString()
    DispatchQueue.main.async {
        guard let button = MenuBarStorage.statusItem?.button else { return }
        button.title = titleStr
    }
}

@MainActor
private func applyPopoverVibrancyOnMain() {
    for win in NSApp.windows {
        guard win is NSPanel, win.level.rawValue >= 101 else { continue }
        guard let contentView = win.contentView else { continue }

        if contentView.subviews.contains(where: { $0.identifier?.rawValue == "compresso-popover-vibrancy" }) {
            continue
        }

        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = true
        // Follow macOS system Light/Dark mode regardless of main window theme.
        win.appearance = nil

        let effectView = NSVisualEffectView(frame: contentView.bounds)
        effectView.identifier = NSUserInterfaceItemIdentifier("compresso-popover-vibrancy")
        effectView.autoresizingMask = [.width, .height]
        effectView.material = .popover
        effectView.blendingMode = .behindWindow
        effectView.state = .active
        effectView.wantsLayer = true
        effectView.layer?.cornerRadius = 14.0
        effectView.layer?.masksToBounds = true

        contentView.addSubview(effectView, positioned: .below, relativeTo: nil)
    }
}

public func applyPopoverVibrancy() {
    if Thread.isMainThread {
        MainActor.assumeIsolated {
            applyPopoverVibrancyOnMain()
        }
    }
    DispatchQueue.main.async {
        applyPopoverVibrancyOnMain()
    }
}

public func setDropZonePinned(pinned: Bool) {
    MainActor.assumeIsolated {
        guard let panel = NSApp.currentEvent?.window as? NSPanel else { return }
        panel.isMovable = pinned
        guard !pinned,
              let buttonWindow = MenuBarStorage.statusItem?.button?.window,
              let screen = buttonWindow.screen else { return }
        // Use the current status item frame since progress can change its width.
        let left = screen.frame.minX + 8
        let right = max(left, screen.frame.maxX - panel.frame.width - 8)
        let x = min(max(left, buttonWindow.frame.midX - panel.frame.width / 2), right)
        let top = min(buttonWindow.frame.minY - 6, screen.frame.maxY - 26)
        let origin = NSPoint(x: x, y: top - panel.frame.height)
        let animate = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        // Move after GPUI has finished handling the pin button press.
        DispatchQueue.main.async { [weak panel] in
            guard let panel, panel.isVisible, !panel.isMovable else { return }
            panel.setFrame(NSRect(origin: origin, size: panel.frame.size), display: true, animate: animate)
        }
    }
}
