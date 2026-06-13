import Foundation
import WebKit

final class AppState: ObservableObject {
    @Published private(set) var processStatus = "idle"
    @Published private(set) var socketStatus = "idle"

    weak var webView: WKWebView?

    private lazy var controller = XClawController(appState: self)

    func start() {
        controller.start()
    }

    func stop() {
        controller.stop()
    }

    func send(_ payload: Any) {
        controller.send(payload)
    }

    func setProcessStatus(_ status: String) {
        DispatchQueue.main.async {
            self.processStatus = status
            self.emit(type: "process-status", payload: ["status": status])
        }
    }

    func setSocketStatus(_ status: String) {
        DispatchQueue.main.async {
            self.socketStatus = status
            self.emit(type: "socket-status", payload: ["status": status])
        }
    }

    func emit(type: String, payload: Any) {
        let event: [String: Any] = [
            "type": type,
            "payload": payload,
        ]
        guard
            let data = try? JSONSerialization.data(withJSONObject: event),
            let json = String(data: data, encoding: .utf8)
        else {
            return
        }
        DispatchQueue.main.async {
            self.webView?.evaluateJavaScript("window.__xclawNativeEvent?.(\(json));")
        }
    }

    func emitError(_ message: String) {
        emit(type: "error", payload: ["message": message])
    }
}
