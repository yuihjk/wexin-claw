import SwiftUI
import WebKit

struct WebView: NSViewRepresentable {
    let appState: AppState

    func makeCoordinator() -> Coordinator {
        Coordinator(appState: appState)
    }

    func makeNSView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.add(context.coordinator, name: "xclaw")
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.allowsBackForwardNavigationGestures = false
        configureScrollView(webView)
        DispatchQueue.main.async {
            configureScrollView(webView)
        }
        appState.webView = webView
        loadInitialPage(webView)
        return webView
    }

    func updateNSView(_ nsView: WKWebView, context: Context) {
        configureScrollView(nsView)
    }

    private func loadInitialPage(_ webView: WKWebView) {
        if let url = URL(string: ProcessInfo.processInfo.environment["XCLAW_WEB_URL"] ?? "http://127.0.0.1:5173/") {
            webView.load(URLRequest(url: url))
        }
    }

    private func configureScrollView(_ webView: WKWebView) {
        for scrollView in webView.subviews.compactMap({ $0 as? NSScrollView }) {
            scrollView.automaticallyAdjustsContentInsets = false
            scrollView.contentInsets = NSEdgeInsetsZero
            scrollView.scrollerInsets = NSEdgeInsetsZero
        }
    }

    final class Coordinator: NSObject, WKScriptMessageHandler {
        private let appState: AppState

        init(appState: AppState) {
            self.appState = appState
        }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard message.name == "xclaw" else {
                return
            }
            guard let body = message.body as? [String: Any], let type = body["type"] as? String else {
                appState.emitError("Invalid WebView message")
                return
            }

            switch type {
            case "start":
                appState.start()
            case "stop":
                appState.stop()
            case "send":
                guard let payload = body["payload"] else {
                    appState.emitError("send message missing payload")
                    return
                }
                appState.send(payload)
            default:
                appState.emitError("Unknown WebView message: \(type)")
            }
        }
    }
}
