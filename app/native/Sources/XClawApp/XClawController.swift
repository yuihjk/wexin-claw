import Darwin
import Foundation

private typealias XClawRuntimeEventCallback = @convention(c) (
    UnsafeRawPointer?,
    UnsafeMutableRawPointer?
) -> Void
private typealias XClawChannelEventCallback = @convention(c) (
    UnsafeRawPointer?,
    UnsafeMutableRawPointer?
) -> Void
private typealias XClawMessageEventCallback = @convention(c) (
    UnsafeRawPointer?,
    UnsafeMutableRawPointer?
) -> Void

private struct XClawCallbacks {
    let runtime: XClawRuntimeEventCallback?
    let channel: XClawChannelEventCallback?
    let message: XClawMessageEventCallback?
    let userData: UnsafeMutableRawPointer?
}

private typealias XClawCreateFn = @convention(c) (
    UnsafeRawPointer?,
    UnsafeMutablePointer<OpaquePointer?>?
) -> OpaquePointer?

private typealias XClawStartFn = @convention(c) (
    OpaquePointer?,
    UnsafeMutablePointer<OpaquePointer?>?
) -> Bool

private typealias XClawStopFn = @convention(c) (
    OpaquePointer?,
    UnsafeMutablePointer<OpaquePointer?>?
) -> Bool

private typealias XClawChannelStatusFn = @convention(c) (
    OpaquePointer?,
    UnsafeMutablePointer<OpaquePointer?>?
) -> OpaquePointer?
private typealias XClawChannelStatusFreeFn = @convention(c) (OpaquePointer?) -> Void
private typealias XClawChannelStatusBoolFn = @convention(c) (OpaquePointer?) -> Bool
private typealias XClawChannelStatusStringFn = @convention(c) (OpaquePointer?) -> UnsafePointer<CChar>?

private typealias XClawMessagesQueryFn = @convention(c) (
    OpaquePointer?,
    Int32,
    Int64,
    UInt32,
    UnsafeMutablePointer<OpaquePointer?>?
) -> OpaquePointer?
private typealias XClawMessagesHasMoreFn = @convention(c) (OpaquePointer?) -> Bool
private typealias XClawMessagesLenFn = @convention(c) (OpaquePointer?) -> Int
private typealias XClawMessagesGetFn = @convention(c) (OpaquePointer?, Int) -> OpaquePointer?
private typealias XClawMessagesFreeFn = @convention(c) (OpaquePointer?) -> Void
private typealias XClawMessageInt64Fn = @convention(c) (OpaquePointer?) -> Int64
private typealias XClawMessageBoolFn = @convention(c) (OpaquePointer?) -> Bool
private typealias XClawMessageStringFn = @convention(c) (OpaquePointer?) -> UnsafePointer<CChar>?

private typealias XClawFreeFn = @convention(c) (OpaquePointer?) -> Void
private typealias XClawErrorMessageFn = @convention(c) (OpaquePointer?) -> UnsafePointer<CChar>?
private typealias XClawErrorFreeFn = @convention(c) (OpaquePointer?) -> Void

private struct XClawFfiRuntimeEvent {
    let kind: Int32
    let state: Int32
    let message: UnsafePointer<CChar>?
}

private struct XClawFfiChannelEvent {
    let kind: Int32
    let loginStatus: Int32
    let enabled: Bool
    let configured: Bool
    let sessionKey: UnsafePointer<CChar>?
    let message: UnsafePointer<CChar>?
    let qrcodeUrl: UnsafePointer<CChar>?
    let accountId: UnsafePointer<CChar>?
    let baseUrl: UnsafePointer<CChar>?
    let cdnBaseUrl: UnsafePointer<CChar>?
    let name: UnsafePointer<CChar>?
    let error: UnsafePointer<CChar>?
}

private struct XClawFfiMessageRecord {
    let id: Int64
    let kind: UnsafePointer<CChar>?
    let messageId: UnsafePointer<CChar>?
    let senderId: Int64
    let recipientId: Int64
    let text: UnsafePointer<CChar>?
    let hasMedia: Bool
    let hasChannelTimestamp: Bool
    let channelTimestamp: Int64
}

private struct XClawFfiMessageEvent {
    let kind: Int32
    let message: XClawFfiMessageRecord
}

private struct XClawNativeEvent {
    let type: String
    let payload: [String: Any]

    init(runtime event: XClawFfiRuntimeEvent) {
        switch event.kind {
        case 1:
            type = "runtime-status"
            payload = ["status": runtimeStateName(event.state)]
        case 2:
            type = "runtime-ready"
            payload = [:]
        case 3:
            type = "runtime-stopping"
            payload = [:]
        case 4:
            type = "runtime-stopped"
            payload = [:]
        case 5:
            type = "runtime-failed"
            payload = ["message": string(event.message) ?? "xclaw runtime failed"]
        default:
            type = "unknown-runtime"
            payload = ["kind": event.kind]
        }
    }

    init(channel event: XClawFfiChannelEvent) {
        switch event.kind {
        case 20:
            type = "channel-login-started"
            payload = compactPayload([
                "sessionKey": string(event.sessionKey),
                "message": string(event.message),
            ])
        case 21:
            type = "channel-login-qr"
            payload = compactPayload([
                "sessionKey": string(event.sessionKey),
                "message": string(event.message),
                "qrcodeUrl": string(event.qrcodeUrl),
            ])
        case 22:
            type = "channel-login-status"
            payload = compactPayload([
                "sessionKey": string(event.sessionKey),
                "status": loginStatusName(event.loginStatus),
                "message": string(event.message),
            ])
        case 23:
            type = "channel-login-succeeded"
            payload = compactPayload([
                "sessionKey": string(event.sessionKey),
                "accountId": string(event.accountId),
                "baseUrl": string(event.baseUrl),
                "cdnBaseUrl": string(event.cdnBaseUrl),
                "enabled": event.enabled,
                "configured": event.configured,
                "name": string(event.name),
            ])
        case 24:
            type = "channel-login-failed"
            payload = compactPayload([
                "sessionKey": string(event.sessionKey),
                "error": string(event.error),
            ])
        case 25:
            type = "channel-status"
            payload = compactPayload([
                "connected": true,
                "accountId": string(event.accountId),
                "baseUrl": string(event.baseUrl),
                "cdnBaseUrl": string(event.cdnBaseUrl),
                "enabled": event.enabled,
                "configured": event.configured,
                "name": string(event.name),
            ])
        default:
            type = "unknown-channel"
            payload = ["kind": event.kind]
        }
    }

    init(message event: XClawFfiMessageEvent) {
        switch event.kind {
        case 1:
            type = "message-recorded"
            payload = compactPayload([
                "id": event.message.id,
                "kind": string(event.message.kind),
                "messageId": string(event.message.messageId),
                "senderId": event.message.senderId,
                "recipientId": event.message.recipientId,
                "text": string(event.message.text),
                "hasMedia": event.message.hasMedia,
                "channelTimestamp": event.message.hasChannelTimestamp ? event.message.channelTimestamp : nil,
            ])
        default:
            type = "unknown-message"
            payload = ["kind": event.kind]
        }
    }
}

final class XClawController {
    private weak var appState: AppState?
    private var library: XClawLibrary?
    private var handle: OpaquePointer?
    private var runtimeStatus = "idle"
    private let queue = DispatchQueue(label: "xclaw.ffi.controller")

    init(appState: AppState) {
        self.appState = appState
    }

    deinit {
        stop()
    }

    func start() {
        queue.async { [weak self] in
            guard let self else { return }
            guard self.handle == nil else {
                self.appState?.setProcessStatus(self.runtimeStatus)
                self.emitChannelStatus()
                return
            }

            do {
                let library = try XClawLibrary.load()
                var error: OpaquePointer?
                let userData = Unmanaged.passUnretained(self).toOpaque()
                var callbacks = XClawCallbacks(
                    runtime: xclawRuntimeEventCallback,
                    channel: xclawChannelEventCallback,
                    message: xclawMessageEventCallback,
                    userData: userData
                )
                guard let handle = withUnsafePointer(to: &callbacks, { pointer in
                    library.create(pointer, &error)
                }) else {
                    throw XClawControllerError.ffi(library.takeErrorMessage(error))
                }

                self.library = library
                self.handle = handle
                self.runtimeStatus = "starting"
                self.appState?.setProcessStatus("starting")

                error = nil
                guard library.start(handle, &error) else {
                    let message = library.takeErrorMessage(error)
                    library.free(handle)
                    self.handle = nil
                    self.library = nil
                    self.runtimeStatus = "error"
                    throw XClawControllerError.ffi(message)
                }
            } catch {
                self.appState?.emitError(error.localizedDescription)
                self.runtimeStatus = "error"
                self.appState?.setProcessStatus("error")
            }
        }
    }

    func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            guard let handle = self.handle, let library = self.library else {
                self.appState?.setProcessStatus("idle")
                return
            }

            self.runtimeStatus = "stopping"
            self.appState?.setProcessStatus("stopping")
            var error: OpaquePointer?
            if !library.stop(handle, &error) {
                self.appState?.emitError(library.takeErrorMessage(error))
            }
            library.free(handle)
            self.handle = nil
            self.library = nil
            self.runtimeStatus = "idle"
            self.appState?.setProcessStatus("idle")
        }
    }

    func send(_ payload: Any) {
        guard let payload = payload as? [String: Any], let method = payload["method"] as? String else {
            appState?.emitError("Invalid native command")
            return
        }
        let params = payload["params"] as? [String: Any] ?? [:]
        switch method {
        case "channel.status":
            emitChannelStatus()
        case "channel.logout":
            logoutChannel(accountId: params["accountId"] as? String)
        case "history.query":
            queryHistory(requestId: payload["id"], params: params)
        default:
            appState?.emit(type: "native-command-ignored", payload: [
                "reason": "Unsupported native command",
                "method": method,
            ])
        }
    }

    fileprivate func handle(event: XClawNativeEvent) {
        if event.type == "runtime-status",
           let status = event.payload["status"] as? String {
            runtimeStatus = status
            appState?.setProcessStatus(status)
        }
        appState?.emit(type: event.type, payload: event.payload)
        if event.type == "runtime-ready" || event.type == "channel-login-succeeded" {
            emitChannelStatus()
        }
    }

    private func logoutChannel(accountId: String?) {
        queue.async { [weak self] in
            guard let self else { return }
            self.stopRunningHandle()
            self.clearChannelLoginFiles(accountId: accountId)
            self.appState?.emit(type: "channel-logged-out", payload: compactPayload([
                "accountId": accountId,
            ]))
            self.appState?.emit(type: "channel-status", payload: ["connected": false])
        }
    }

    private func stopRunningHandle() {
        guard let handle, let library else {
            runtimeStatus = "idle"
            appState?.setProcessStatus("idle")
            return
        }
        runtimeStatus = "stopping"
        appState?.setProcessStatus("stopping")
        var error: OpaquePointer?
        if !library.stop(handle, &error) {
            appState?.emitError(library.takeErrorMessage(error))
        }
        library.free(handle)
        self.handle = nil
        self.library = nil
        runtimeStatus = "idle"
        appState?.setProcessStatus("idle")
    }

    private func emitChannelStatus() {
        queue.async { [weak self] in
            guard let self else {
                return
            }
            guard let handle = self.handle, let library = self.library else {
                self.appState?.emit(type: "channel-status", payload: [
                    "connected": false,
                    "runtimeStatus": self.runtimeStatus,
                ])
                return
            }
            var error: OpaquePointer?
            guard let status = library.channelStatus(handle, &error) else {
                self.appState?.emitError(library.takeErrorMessage(error))
                return
            }
            defer {
                library.channelStatusFree(status)
            }
            self.appState?.emit(type: "channel-status", payload: compactPayload([
                "connected": library.channelStatusConnected(status),
                "runtimeStatus": self.runtimeStatus,
                "accountId": string(library.channelStatusAccountId(status)),
                "lastError": string(library.channelStatusLastError(status)),
                "baseUrl": string(library.channelStatusBaseUrl(status)),
                "cdnBaseUrl": string(library.channelStatusCdnBaseUrl(status)),
                "enabled": library.channelStatusHasPayload(status) ? library.channelStatusEnabled(status) : nil,
                "configured": library.channelStatusHasPayload(status) ? library.channelStatusConfigured(status) : nil,
                "name": string(library.channelStatusName(status)),
            ]))
        }
    }

    private func queryHistory(requestId: Any?, params: [String: Any]) {
        queue.async { [weak self] in
            guard let self else {
                return
            }
            guard let handle = self.handle, let library = self.library else {
                self.appState?.emit(type: "history-result", payload: compactPayload([
                    "requestId": requestId,
                    "records": [],
                    "hasMore": false,
                ]))
                return
            }

            let mode = historyCursorMode(params["mode"] as? String)
            let cursorId = int64Value(params["cursorId"]) ?? 0
            let limit = UInt32(max(1, min(intValue(params["limit"]) ?? 100, 500)))
            var error: OpaquePointer?
            guard let list = library.messagesQuery(handle, mode, cursorId, limit, &error) else {
                self.appState?.emit(type: "history-result", payload: compactPayload([
                    "requestId": requestId,
                    "error": library.takeErrorMessage(error),
                ]))
                return
            }
            defer {
                library.messagesFree(list)
            }

            let records = (0..<library.messagesLen(list)).compactMap { index -> [String: Any]? in
                guard let record = library.messagesGet(list, index) else {
                    return nil
                }
                return compactPayload([
                    "id": library.messageId(record),
                    "kind": string(library.messageKind(record)),
                    "messageId": string(library.messageExternalId(record)),
                    "senderId": library.messageSenderId(record),
                    "recipientId": library.messageRecipientId(record),
                    "text": string(library.messageText(record)),
                    "hasMedia": library.messageHasMedia(record),
                    "channelTimestamp": library.messageHasChannelTimestamp(record) ? library.messageChannelTimestamp(record) : nil,
                ])
            }

            self.appState?.emit(type: "history-result", payload: compactPayload([
                "requestId": requestId,
                "records": records,
                "hasMore": library.messagesHasMore(list),
            ]))
        }
    }

    private func clearChannelLoginFiles(accountId: String?) {
        let fileManager = FileManager.default
        let home = resolveClawHome()
        let channelDir = home.appendingPathComponent("channel")
        let weixinDir = channelDir.appendingPathComponent("openclaw-weixin")
        let accountsDir = weixinDir.appendingPathComponent("accounts")
        let credentialsDir = channelDir.appendingPathComponent("credentials")

        func remove(_ url: URL) {
            try? fileManager.removeItem(at: url)
        }

        if let accountId, !accountId.isEmpty {
            remove(accountsDir.appendingPathComponent("\(accountId).json"))
            remove(accountsDir.appendingPathComponent("\(accountId).sync.json"))
            remove(accountsDir.appendingPathComponent("\(accountId).context-tokens.json"))
            remove(credentialsDir.appendingPathComponent("openclaw-weixin-\(accountId)-allowFrom.json"))
            remove(weixinDir.appendingPathComponent("accounts.json"))
            return
        }

        remove(accountsDir)
        remove(weixinDir.appendingPathComponent("accounts.json"))
        remove(credentialsDir.appendingPathComponent("openclaw-weixin"))
        if let entries = try? fileManager.contentsOfDirectory(at: credentialsDir, includingPropertiesForKeys: nil) {
            for entry in entries where entry.lastPathComponent.hasPrefix("openclaw-weixin-") {
                remove(entry)
            }
        }
    }

    private func resolveClawHome() -> URL {
        if let override = ProcessInfo.processInfo.environment["CODEX_CLAW_HOME"], !override.isEmpty {
            return URL(fileURLWithPath: override)
        }
        let home = FileManager.default.homeDirectoryForCurrentUser
        return home.appendingPathComponent(".codex-claw")
    }
}

private final class XClawLibrary {
    private let rawHandle: UnsafeMutableRawPointer
    let create: XClawCreateFn
    let start: XClawStartFn
    let stop: XClawStopFn
    let channelStatus: XClawChannelStatusFn
    let channelStatusFree: XClawChannelStatusFreeFn
    let channelStatusConnected: XClawChannelStatusBoolFn
    let channelStatusAccountId: XClawChannelStatusStringFn
    let channelStatusLastError: XClawChannelStatusStringFn
    let channelStatusHasPayload: XClawChannelStatusBoolFn
    let channelStatusBaseUrl: XClawChannelStatusStringFn
    let channelStatusCdnBaseUrl: XClawChannelStatusStringFn
    let channelStatusEnabled: XClawChannelStatusBoolFn
    let channelStatusConfigured: XClawChannelStatusBoolFn
    let channelStatusName: XClawChannelStatusStringFn
    let messagesQuery: XClawMessagesQueryFn
    let messagesHasMore: XClawMessagesHasMoreFn
    let messagesLen: XClawMessagesLenFn
    let messagesGet: XClawMessagesGetFn
    let messagesFree: XClawMessagesFreeFn
    let messageId: XClawMessageInt64Fn
    let messageKind: XClawMessageStringFn
    let messageExternalId: XClawMessageStringFn
    let messageSenderId: XClawMessageInt64Fn
    let messageRecipientId: XClawMessageInt64Fn
    let messageText: XClawMessageStringFn
    let messageHasMedia: XClawMessageBoolFn
    let messageHasChannelTimestamp: XClawMessageBoolFn
    let messageChannelTimestamp: XClawMessageInt64Fn
    let free: XClawFreeFn
    private let errorMessage: XClawErrorMessageFn
    private let errorFree: XClawErrorFreeFn

    private init(rawHandle: UnsafeMutableRawPointer) throws {
        self.rawHandle = rawHandle
        create = try symbol(rawHandle, "xclaw_create")
        start = try symbol(rawHandle, "xclaw_start")
        stop = try symbol(rawHandle, "xclaw_stop")
        channelStatus = try symbol(rawHandle, "xclaw_channel_status")
        channelStatusFree = try symbol(rawHandle, "xclaw_channel_status_free")
        channelStatusConnected = try symbol(rawHandle, "xclaw_channel_status_connected")
        channelStatusAccountId = try symbol(rawHandle, "xclaw_channel_status_account_id")
        channelStatusLastError = try symbol(rawHandle, "xclaw_channel_status_last_error")
        channelStatusHasPayload = try symbol(rawHandle, "xclaw_channel_status_has_payload")
        channelStatusBaseUrl = try symbol(rawHandle, "xclaw_channel_status_base_url")
        channelStatusCdnBaseUrl = try symbol(rawHandle, "xclaw_channel_status_cdn_base_url")
        channelStatusEnabled = try symbol(rawHandle, "xclaw_channel_status_enabled")
        channelStatusConfigured = try symbol(rawHandle, "xclaw_channel_status_configured")
        channelStatusName = try symbol(rawHandle, "xclaw_channel_status_name")
        messagesQuery = try symbol(rawHandle, "xclaw_messages_query")
        messagesHasMore = try symbol(rawHandle, "xclaw_messages_has_more")
        messagesLen = try symbol(rawHandle, "xclaw_messages_len")
        messagesGet = try symbol(rawHandle, "xclaw_messages_get")
        messagesFree = try symbol(rawHandle, "xclaw_messages_free")
        messageId = try symbol(rawHandle, "xclaw_message_id")
        messageKind = try symbol(rawHandle, "xclaw_message_kind")
        messageExternalId = try symbol(rawHandle, "xclaw_message_external_id")
        messageSenderId = try symbol(rawHandle, "xclaw_message_sender_id")
        messageRecipientId = try symbol(rawHandle, "xclaw_message_recipient_id")
        messageText = try symbol(rawHandle, "xclaw_message_text")
        messageHasMedia = try symbol(rawHandle, "xclaw_message_has_media")
        messageHasChannelTimestamp = try symbol(rawHandle, "xclaw_message_has_channel_timestamp")
        messageChannelTimestamp = try symbol(rawHandle, "xclaw_message_channel_timestamp")
        free = try symbol(rawHandle, "xclaw_free")
        errorMessage = try symbol(rawHandle, "xclaw_error_message")
        errorFree = try symbol(rawHandle, "xclaw_error_free")
    }

    deinit {
        dlclose(rawHandle)
    }

    static func load() throws -> XClawLibrary {
        let url = try resolveLibraryURL()
        guard let handle = dlopen(url.path, RTLD_NOW | RTLD_LOCAL) else {
            let message = dlerror().map { String(cString: $0) } ?? "unknown dlopen error"
            throw XClawControllerError.libraryLoadFailed(url.path, message)
        }
        return try XClawLibrary(rawHandle: handle)
    }

    func takeErrorMessage(_ error: OpaquePointer?) -> String {
        guard let error else {
            return "unknown xclaw error"
        }
        defer { errorFree(error) }
        return errorMessage(error).map { String(cString: $0) } ?? "unknown xclaw error"
    }

    private static func resolveLibraryURL() throws -> URL {
        if let override = ProcessInfo.processInfo.environment["XCLAW_LIB_PATH"], !override.isEmpty {
            return URL(fileURLWithPath: override)
        }

        if let bundled = Bundle.main.url(forResource: "libxclaw", withExtension: "dylib") {
            return bundled
        }

        if let framework = Bundle.main.url(forResource: "libxclaw", withExtension: "dylib", subdirectory: "Frameworks") {
            return framework
        }

        let developmentPath = "/Users/rain/.cargo/target/debug/libxclaw.dylib"
        if FileManager.default.fileExists(atPath: developmentPath) {
            return URL(fileURLWithPath: developmentPath)
        }

        throw XClawControllerError.libraryNotFound
    }
}

private let xclawRuntimeEventCallback: XClawRuntimeEventCallback = { eventPointer, userData in
    guard let eventPointer, let userData else {
        return
    }
    let controller = Unmanaged<XClawController>.fromOpaque(userData).takeUnretainedValue()
    let event = XClawNativeEvent(runtime: eventPointer.assumingMemoryBound(to: XClawFfiRuntimeEvent.self).pointee)
    DispatchQueue.main.async {
        controller.handle(event: event)
    }
}

private let xclawChannelEventCallback: XClawChannelEventCallback = { eventPointer, userData in
    guard let eventPointer, let userData else {
        return
    }
    let controller = Unmanaged<XClawController>.fromOpaque(userData).takeUnretainedValue()
    let event = XClawNativeEvent(channel: eventPointer.assumingMemoryBound(to: XClawFfiChannelEvent.self).pointee)
    DispatchQueue.main.async {
        controller.handle(event: event)
    }
}

private let xclawMessageEventCallback: XClawMessageEventCallback = { eventPointer, userData in
    guard let eventPointer, let userData else {
        return
    }
    let controller = Unmanaged<XClawController>.fromOpaque(userData).takeUnretainedValue()
    let event = XClawNativeEvent(message: eventPointer.assumingMemoryBound(to: XClawFfiMessageEvent.self).pointee)
    DispatchQueue.main.async {
        controller.handle(event: event)
    }
}

private func symbol<T>(_ handle: UnsafeMutableRawPointer, _ name: String) throws -> T {
    guard let pointer = dlsym(handle, name) else {
        throw XClawControllerError.symbolNotFound(name)
    }
    return unsafeBitCast(pointer, to: T.self)
}

private func string(_ pointer: UnsafePointer<CChar>?) -> String? {
    guard let pointer else {
        return nil
    }
    return String(cString: pointer)
}

private func compactPayload(_ payload: [String: Any?]) -> [String: Any] {
    payload.compactMapValues { $0 }
}

private func historyCursorMode(_ value: String?) -> Int32 {
    switch value {
    case "before": return 1
    case "after": return 2
    default: return 0
    }
}

private func intValue(_ value: Any?) -> Int? {
    if let value = value as? Int {
        return value
    }
    if let value = value as? NSNumber {
        return value.intValue
    }
    return nil
}

private func int64Value(_ value: Any?) -> Int64? {
    if let value = value as? Int64 {
        return value
    }
    if let value = value as? Int {
        return Int64(value)
    }
    if let value = value as? NSNumber {
        return value.int64Value
    }
    return nil
}

private func runtimeStateName(_ value: Int32) -> String {
    switch value {
    case 0: return "created"
    case 1: return "starting"
    case 2: return "ready"
    case 3: return "stopping"
    case 4: return "stopped"
    case 5: return "failed"
    default: return "unknown"
    }
}

private func loginStatusName(_ value: Int32) -> String {
    switch value {
    case 1: return "wait"
    case 2: return "scaned"
    case 3: return "confirmed"
    case 4: return "expired"
    case 5: return "scaned_but_redirect"
    case 6: return "need_verifycode"
    case 7: return "verify_code_blocked"
    case 8: return "binded_redirect"
    default: return "unknown"
    }
}

enum XClawControllerError: LocalizedError {
    case libraryNotFound
    case libraryLoadFailed(String, String)
    case symbolNotFound(String)
    case ffi(String)

    var errorDescription: String? {
        switch self {
        case .libraryNotFound:
            return "libxclaw.dylib not found. Set XCLAW_LIB_PATH or bundle libxclaw.dylib with the app."
        case .libraryLoadFailed(let path, let message):
            return "Failed to load libxclaw.dylib at \(path): \(message)"
        case .symbolNotFound(let name):
            return "libxclaw.dylib is missing required symbol: \(name)"
        case .ffi(let message):
            return message
        }
    }
}
