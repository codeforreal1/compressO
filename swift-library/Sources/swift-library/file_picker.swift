import AppKit
import Foundation

/// Delegate for `NSOpenPanel` that filters regular files by exact lowercase
/// extension while keeping regular folders enabled and selectable whenever
/// `canChooseDirectories` is true.
///
/// Using `NSOpenSavePanelDelegate` instead of `allowedContentTypes` avoids two
/// macOS AppKit quirks:
/// 1. `allowedContentTypes` causes clicking "Open" on a highlighted folder to
///    navigate into it instead of selecting the folder.
/// 2. Rare/dynamic extensions (e.g. `.m2ts`, `.jxl`, `.opus`, `.srt`) match
///    unreliably through `UTType(filenameExtension:)`.
private final class ExtensionFilterDelegate: NSObject, NSOpenSavePanelDelegate {
    let allowedExtensions: Set<String>

    init(allowedExtensions: Set<String>) {
        self.allowedExtensions = allowedExtensions
        super.init()
    }

    func panel(_ sender: Any, shouldEnable url: URL) -> Bool {
        if allowedExtensions.isEmpty {
            return true
        }
        if let vals = try? url.resourceValues(forKeys: [.isDirectoryKey, .isPackageKey]),
           vals.isDirectory == true,
           vals.isPackage != true {
            return true
        }
        return allowedExtensions.contains(url.pathExtension.lowercased())
    }
}

/// Presents a native macOS `NSOpenPanel` with real extension filtering while
/// still allowing folder selection when `canChooseDirectories` is true.
func openFilteredFilePanel(
    requestId: UInt64,
    prompt: RustString,
    canChooseFiles: Bool,
    canChooseDirectories: Bool,
    allowsMultiple: Bool,
    extensionsCsv: RustString
) {
    let promptText = prompt.toString()
    let extsRaw = extensionsCsv.toString()

    DispatchQueue.main.async {
        let panel = NSOpenPanel()
        panel.canChooseFiles = canChooseFiles
        panel.canChooseDirectories = canChooseDirectories
        panel.allowsMultipleSelection = allowsMultiple
        panel.resolvesAliases = true
        if !promptText.isEmpty {
            panel.message = promptText
        }

        let extensions = Set(
            extsRaw
                .split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
                .filter { !$0.isEmpty }
        )

        // Retain the delegate for the lifetime of the panel (`panel.delegate` is weak).
        var retainedDelegate: ExtensionFilterDelegate? = nil
        if !extensions.isEmpty {
            let delegate = ExtensionFilterDelegate(allowedExtensions: extensions)
            panel.delegate = delegate
            retainedDelegate = delegate
        }

        let finish: (NSApplication.ModalResponse) -> Void = { response in
            // Keep strong reference alive until the panel finishes.
            _ = retainedDelegate
            retainedDelegate = nil

            if response == .OK {
                let paths = panel.urls.map { $0.path }
                if let data = try? JSONSerialization.data(withJSONObject: paths),
                   let json = String(data: data, encoding: .utf8) {
                    on_file_picker_result(requestId, json, true)
                } else {
                    on_file_picker_result(requestId, "[]", true)
                }
            } else {
                on_file_picker_result(requestId, "[]", false)
            }
        }

        if let hostWindow = NSApp.keyWindow ?? NSApp.mainWindow {
            panel.beginSheetModal(for: hostWindow, completionHandler: finish)
        } else {
            panel.begin(completionHandler: finish)
        }
    }
}
