import AppKit

final class StatusBarController: NSObject {
    private var statusItem: NSStatusItem?
    private var onShowMainWindow: (() -> Void)?

    func install(onShowMainWindow: @escaping () -> Void) {
        guard statusItem == nil else {
            return
        }
        self.onShowMainWindow = onShowMainWindow

        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            button.image = loadIcon()
            button.imagePosition = .imageOnly
            button.target = self
            button.action = #selector(showMainWindow)
        }
        statusItem = item
    }

    @objc private func showMainWindow() {
        DispatchQueue.main.async { [weak self] in
            self?.onShowMainWindow?()
        }
    }

    private func loadIcon() -> NSImage? {
        guard let url = Bundle.module.url(forResource: "status-icon", withExtension: "png"),
              let image = NSImage(contentsOf: url)
        else {
            return nil
        }
        image.size = NSSize(width: 18, height: 18)
        image.isTemplate = true
        return image
    }
}
