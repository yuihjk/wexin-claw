import SwiftUI

@main
struct XClawApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    var body: some Scene {
        Settings {
            EmptyView()
        }
        .commands {
            CommandGroup(replacing: .appTermination) {
                Button("Close Window") {
                    appDelegate.closeMainWindow()
                }
                .keyboardShortcut("q", modifiers: [.command])
            }

            CommandGroup(after: .appInfo) {
                Button("Start xclaw") {
                    appDelegate.appState.start()
                }
                .keyboardShortcut("r", modifiers: [.command])

                Button("Stop xclaw") {
                    appDelegate.appState.stop()
                }
                .keyboardShortcut(".", modifiers: [.command])
            }
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    let appState = AppState()
    private lazy var mainWindowController = MainWindowController(appState: appState)
    private let statusBarController = StatusBarController()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        statusBarController.install { [weak self] in
            self?.mainWindowController.show()
        }
        mainWindowController.show()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        mainWindowController.close()
        return .terminateCancel
    }

    func closeMainWindow() {
        mainWindowController.close()
    }
}
