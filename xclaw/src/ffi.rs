use std::{
    ffi::{CString, c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
};

use tokio::{runtime::Runtime, task::JoinHandle};

use crate::{
    ChannelStatusSnapshot, MessageCursor, MessageRecord, XClawRuntime,
    channel::ChannelLoginStatus,
    event::{ChannelEvent, MessageEvent, RuntimeEvent, RuntimeState},
};

pub type XClawRuntimeEventCallback =
    Option<extern "C" fn(event: *const XClawFfiRuntimeEvent, user_data: *mut c_void)>;
pub type XClawChannelEventCallback =
    Option<extern "C" fn(event: *const XClawFfiChannelEvent, user_data: *mut c_void)>;
pub type XClawMessageEventCallback =
    Option<extern "C" fn(event: *const XClawFfiMessageEvent, user_data: *mut c_void)>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct XClawCallbacks {
    pub runtime: XClawRuntimeEventCallback,
    pub channel: XClawChannelEventCallback,
    pub message: XClawMessageEventCallback,
    pub user_data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum XClawFfiRuntimeEventKind {
    StatusChanged = 1,
    Ready = 2,
    Stopping = 3,
    Stopped = 4,
    Failed = 5,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum XClawFfiChannelEventKind {
    LoginStarted = 20,
    LoginQr = 21,
    LoginStatus = 22,
    LoginSucceeded = 23,
    LoginFailed = 24,
    Ready = 25,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum XClawFfiMessageEventKind {
    Recorded = 1,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum XClawFfiRuntimeState {
    Created = 0,
    Starting = 1,
    Ready = 2,
    Stopping = 3,
    Stopped = 4,
    Failed = 5,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub enum XClawFfiLoginStatus {
    Unknown = 0,
    Wait = 1,
    Scaned = 2,
    Confirmed = 3,
    Expired = 4,
    ScanedButRedirect = 5,
    NeedVerifyCode = 6,
    VerifyCodeBlocked = 7,
    BindedRedirect = 8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub enum XClawFfiMessageCursorMode {
    Latest = 0,
    Before = 1,
    After = 2,
}

#[repr(C)]
pub struct XClawFfiRuntimeEvent {
    pub kind: XClawFfiRuntimeEventKind,
    pub state: XClawFfiRuntimeState,
    pub message: *const c_char,
}

#[repr(C)]
pub struct XClawFfiChannelEvent {
    pub kind: XClawFfiChannelEventKind,
    pub login_status: XClawFfiLoginStatus,
    pub enabled: bool,
    pub configured: bool,
    pub session_key: *const c_char,
    pub message: *const c_char,
    pub qrcode_url: *const c_char,
    pub account_id: *const c_char,
    pub base_url: *const c_char,
    pub cdn_base_url: *const c_char,
    pub name: *const c_char,
    pub error: *const c_char,
}

#[repr(C)]
pub struct XClawFfiMessageRecord {
    pub id: i64,
    pub kind: *const c_char,
    pub message_id: *const c_char,
    pub sender_id: i64,
    pub recipient_id: i64,
    pub text: *const c_char,
    pub has_media: bool,
    pub has_channel_timestamp: bool,
    pub channel_timestamp: i64,
}

#[repr(C)]
pub struct XClawFfiMessageEvent {
    pub kind: XClawFfiMessageEventKind,
    pub message: XClawFfiMessageRecord,
}

pub struct XClawHandle {
    tokio: Runtime,
    runtime: XClawRuntime,
    event_tasks: Vec<JoinHandle<()>>,
}

pub struct XClawChannelStatus {
    snapshot: ChannelStatusSnapshot,
    account_id: CString,
    last_error: CString,
    payload_account_id: CString,
    base_url: CString,
    cdn_base_url: CString,
    name: CString,
}

pub struct XClawMessageList {
    records: Vec<XClawMessageRecord>,
    has_more: bool,
}

pub struct XClawMessageRecord {
    record: MessageRecord,
    kind: CString,
    message_id: CString,
    text: CString,
}

pub struct XClawError {
    message: CString,
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_create(
    callbacks: *const XClawCallbacks,
    error_out: *mut *mut XClawError,
) -> *mut XClawHandle {
    match catch_unwind(AssertUnwindSafe(|| create_handle(callbacks))) {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(err)) => {
            set_error(error_out, err.to_string());
            ptr::null_mut()
        }
        Err(_) => {
            set_error(error_out, "panic while creating xclaw handle");
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_start(handle: *mut XClawHandle, error_out: *mut *mut XClawError) -> bool {
    with_handle(handle, error_out, |handle| {
        handle.tokio.block_on(handle.runtime.start())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_stop(handle: *mut XClawHandle, error_out: *mut *mut XClawError) -> bool {
    with_handle(handle, error_out, |handle| {
        handle.tokio.block_on(handle.runtime.stop())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status(
    handle: *mut XClawHandle,
    error_out: *mut *mut XClawError,
) -> *mut XClawChannelStatus {
    if handle.is_null() {
        set_error(error_out, "xclaw handle is null");
        return ptr::null_mut();
    }
    match catch_unwind(AssertUnwindSafe(|| {
        let handle = unsafe { &mut *handle };
        handle.tokio.block_on(handle.runtime.channel_status())
    })) {
        Ok(snapshot) => Box::into_raw(Box::new(XClawChannelStatus::new(snapshot))),
        Err(_) => {
            set_error(error_out, "panic in xclaw channel status call");
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_messages_query(
    handle: *mut XClawHandle,
    mode: XClawFfiMessageCursorMode,
    cursor_id: i64,
    limit: u32,
    error_out: *mut *mut XClawError,
) -> *mut XClawMessageList {
    if handle.is_null() {
        set_error(error_out, "xclaw handle is null");
        return ptr::null_mut();
    }
    match catch_unwind(AssertUnwindSafe(|| {
        let handle = unsafe { &mut *handle };
        let cursor = match mode {
            XClawFfiMessageCursorMode::Latest => MessageCursor::Latest,
            XClawFfiMessageCursorMode::Before => MessageCursor::Before(cursor_id),
            XClawFfiMessageCursorMode::After => MessageCursor::After(cursor_id),
        };
        handle
            .tokio
            .block_on(handle.runtime.query_messages(cursor, limit as usize))
    })) {
        Ok(Ok(page)) => Box::into_raw(Box::new(XClawMessageList {
            records: page.records.into_iter().map(XClawMessageRecord::new).collect(),
            has_more: page.has_more,
        })),
        Ok(Err(err)) => {
            set_error(error_out, err.to_string());
            ptr::null_mut()
        }
        Err(_) => {
            set_error(error_out, "panic in xclaw messages query");
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_messages_has_more(list: *const XClawMessageList) -> bool {
    if list.is_null() {
        return false;
    }
    unsafe { (*list).has_more }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_messages_len(list: *const XClawMessageList) -> usize {
    if list.is_null() {
        return 0;
    }
    unsafe { (*list).records.len() }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_messages_get(
    list: *const XClawMessageList,
    index: usize,
) -> *const XClawMessageRecord {
    if list.is_null() {
        return ptr::null();
    }
    unsafe {
        (&(*list).records)
            .get(index)
            .map(|record| record as *const XClawMessageRecord)
            .unwrap_or(ptr::null())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_messages_free(list: *mut XClawMessageList) {
    if list.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(list));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_id(record: *const XClawMessageRecord) -> i64 {
    message_value(record, |record| record.record.id, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_kind(record: *const XClawMessageRecord) -> *const c_char {
    message_string(record, |record| record.kind.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_external_id(record: *const XClawMessageRecord) -> *const c_char {
    message_string(record, |record| record.message_id.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_sender_id(record: *const XClawMessageRecord) -> i64 {
    message_value(record, |record| record.record.sender_id, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_recipient_id(record: *const XClawMessageRecord) -> i64 {
    message_value(record, |record| record.record.recipient_id, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_text(record: *const XClawMessageRecord) -> *const c_char {
    message_string(record, |record| record.text.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_has_media(record: *const XClawMessageRecord) -> bool {
    message_value(record, |record| record.record.has_media, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_has_channel_timestamp(record: *const XClawMessageRecord) -> bool {
    message_value(
        record,
        |record| record.record.channel_timestamp.is_some(),
        false,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_message_channel_timestamp(record: *const XClawMessageRecord) -> i64 {
    message_value(
        record,
        |record| record.record.channel_timestamp.unwrap_or_default(),
        0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_free(status: *mut XClawChannelStatus) {
    if status.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(status));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_connected(status: *const XClawChannelStatus) -> bool {
    if status.is_null() {
        return false;
    }
    unsafe { (*status).snapshot.connected }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_account_id(
    status: *const XClawChannelStatus,
) -> *const c_char {
    status_string(status, |status| status.account_id.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_last_error(
    status: *const XClawChannelStatus,
) -> *const c_char {
    status_string(status, |status| status.last_error.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_has_payload(status: *const XClawChannelStatus) -> bool {
    if status.is_null() {
        return false;
    }
    unsafe { (*status).snapshot.payload.is_some() }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_payload_account_id(
    status: *const XClawChannelStatus,
) -> *const c_char {
    status_string(status, |status| status.payload_account_id.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_base_url(
    status: *const XClawChannelStatus,
) -> *const c_char {
    status_string(status, |status| status.base_url.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_cdn_base_url(
    status: *const XClawChannelStatus,
) -> *const c_char {
    status_string(status, |status| status.cdn_base_url.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_enabled(status: *const XClawChannelStatus) -> bool {
    if status.is_null() {
        return false;
    }
    unsafe {
        (*status)
            .snapshot
            .payload
            .as_ref()
            .map(|payload| payload.enabled)
            .unwrap_or(false)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_configured(status: *const XClawChannelStatus) -> bool {
    if status.is_null() {
        return false;
    }
    unsafe {
        (*status)
            .snapshot
            .payload
            .as_ref()
            .map(|payload| payload.configured)
            .unwrap_or(false)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_channel_status_name(status: *const XClawChannelStatus) -> *const c_char {
    status_string(status, |status| status.name.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_free(handle: *mut XClawHandle) {
    if handle.is_null() {
        return;
    }
    let mut handle = unsafe { Box::from_raw(handle) };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = handle.tokio.block_on(handle.runtime.stop());
        for task in handle.event_tasks.drain(..) {
            task.abort();
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_error_message(error: *const XClawError) -> *const c_char {
    if error.is_null() {
        return ptr::null();
    }
    unsafe { (*error).message.as_ptr() }
}

#[unsafe(no_mangle)]
pub extern "C" fn xclaw_error_free(error: *mut XClawError) {
    if error.is_null() {
        return;
    }
    unsafe {
        drop(Box::from_raw(error));
    }
}

impl XClawChannelStatus {
    fn new(snapshot: ChannelStatusSnapshot) -> Self {
        let payload = snapshot.payload.as_ref();
        Self {
            account_id: cstring(snapshot.account_id.clone().unwrap_or_default()),
            last_error: cstring(snapshot.last_error.clone().unwrap_or_default()),
            payload_account_id: cstring(
                payload
                    .map(|payload| payload.account_id.clone())
                    .unwrap_or_default(),
            ),
            base_url: cstring(
                payload
                    .map(|payload| payload.base_url.clone())
                    .unwrap_or_default(),
            ),
            cdn_base_url: cstring(
                payload
                    .map(|payload| payload.cdn_base_url.clone())
                    .unwrap_or_default(),
            ),
            name: cstring(
                payload
                    .and_then(|payload| payload.name.clone())
                    .unwrap_or_default(),
            ),
            snapshot,
        }
    }
}

impl XClawMessageRecord {
    fn new(record: MessageRecord) -> Self {
        Self {
            kind: cstring(record.kind.clone()),
            message_id: cstring(record.message_id.clone().unwrap_or_default()),
            text: cstring(record.text.clone()),
            record,
        }
    }
}

fn create_handle(callbacks: *const XClawCallbacks) -> anyhow::Result<XClawHandle> {
    let tokio = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("xclaw-ffi")
        .build()?;
    let runtime = XClawRuntime::new();
    let callbacks = if callbacks.is_null() {
        XClawCallbacks {
            runtime: None,
            channel: None,
            message: None,
            user_data: ptr::null_mut(),
        }
    } else {
        unsafe { *callbacks }
    };
    let user_data = callbacks.user_data as usize;

    let mut runtime_events = runtime.subscribe_runtime();
    let runtime_callback = callbacks.runtime;
    let runtime_task = tokio.spawn(async move {
        while let Ok(event) = runtime_events.recv().await {
            dispatch_runtime_event(runtime_callback, user_data as *mut c_void, event);
        }
    });

    let mut channel_events = runtime.subscribe_channel();
    let channel_callback = callbacks.channel;
    let channel_task = tokio.spawn(async move {
        while let Ok(event) = channel_events.recv().await {
            dispatch_channel_event(channel_callback, user_data as *mut c_void, event);
        }
    });

    let mut message_events = runtime.subscribe_message();
    let message_callback = callbacks.message;
    let message_task = tokio.spawn(async move {
        while let Ok(event) = message_events.recv().await {
            dispatch_message_event(message_callback, user_data as *mut c_void, event);
        }
    });

    Ok(XClawHandle {
        tokio,
        runtime,
        event_tasks: vec![runtime_task, channel_task, message_task],
    })
}

fn with_handle(
    handle: *mut XClawHandle,
    error_out: *mut *mut XClawError,
    action: impl FnOnce(&mut XClawHandle) -> anyhow::Result<()>,
) -> bool {
    if handle.is_null() {
        set_error(error_out, "xclaw handle is null");
        return false;
    }
    match catch_unwind(AssertUnwindSafe(|| action(unsafe { &mut *handle }))) {
        Ok(Ok(())) => true,
        Ok(Err(err)) => {
            set_error(error_out, err.to_string());
            false
        }
        Err(_) => {
            set_error(error_out, "panic in xclaw FFI call");
            false
        }
    }
}

fn dispatch_runtime_event(
    callback: XClawRuntimeEventCallback,
    user_data: *mut c_void,
    event: RuntimeEvent,
) {
    let Some(callback) = callback else {
        return;
    };
    let message;
    let ffi_event = match event {
        RuntimeEvent::StatusChanged { state } => XClawFfiRuntimeEvent {
            kind: XClawFfiRuntimeEventKind::StatusChanged,
            state: runtime_state(state),
            message: ptr::null(),
        },
        RuntimeEvent::Ready => simple_runtime_event(XClawFfiRuntimeEventKind::Ready),
        RuntimeEvent::Stopping => simple_runtime_event(XClawFfiRuntimeEventKind::Stopping),
        RuntimeEvent::Stopped => simple_runtime_event(XClawFfiRuntimeEventKind::Stopped),
        RuntimeEvent::Failed { message: value } => {
            message = cstring(value);
            XClawFfiRuntimeEvent {
                kind: XClawFfiRuntimeEventKind::Failed,
                state: XClawFfiRuntimeState::Failed,
                message: message.as_ptr(),
            }
        }
    };
    callback(&ffi_event, user_data);
}

fn dispatch_channel_event(
    callback: XClawChannelEventCallback,
    user_data: *mut c_void,
    event: ChannelEvent,
) {
    let Some(callback) = callback else {
        return;
    };

    let session_key;
    let message;
    let qrcode_url;
    let account_id;
    let base_url;
    let cdn_base_url;
    let name;
    let error;

    let ffi_event = match event {
        ChannelEvent::Ready {
            account_id: account,
            channel,
        } => {
            account_id = cstring(account);
            let enabled = channel.enabled;
            let configured = channel.configured;
            base_url = cstring(channel.base_url);
            cdn_base_url = cstring(channel.cdn_base_url);
            name = cstring(channel.name.unwrap_or_default());
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::Ready,
                login_status: XClawFfiLoginStatus::Unknown,
                enabled,
                configured,
                session_key: ptr::null(),
                message: ptr::null(),
                qrcode_url: ptr::null(),
                account_id: account_id.as_ptr(),
                base_url: base_url.as_ptr(),
                cdn_base_url: cdn_base_url.as_ptr(),
                name: name.as_ptr(),
                error: ptr::null(),
            }
        }
        ChannelEvent::LoginStarted {
            session_key: key,
            message: text,
        } => {
            session_key = cstring(key);
            message = cstring(text);
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::LoginStarted,
                login_status: XClawFfiLoginStatus::Unknown,
                enabled: false,
                configured: false,
                session_key: session_key.as_ptr(),
                message: message.as_ptr(),
                qrcode_url: ptr::null(),
                account_id: ptr::null(),
                base_url: ptr::null(),
                cdn_base_url: ptr::null(),
                name: ptr::null(),
                error: ptr::null(),
            }
        }
        ChannelEvent::LoginQr {
            session_key: key,
            qrcode_url: url,
            message: text,
        } => {
            session_key = cstring(key);
            qrcode_url = cstring(url);
            message = cstring(text);
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::LoginQr,
                login_status: XClawFfiLoginStatus::Unknown,
                enabled: false,
                configured: false,
                session_key: session_key.as_ptr(),
                message: message.as_ptr(),
                qrcode_url: qrcode_url.as_ptr(),
                account_id: ptr::null(),
                base_url: ptr::null(),
                cdn_base_url: ptr::null(),
                name: ptr::null(),
                error: ptr::null(),
            }
        }
        ChannelEvent::LoginStatus {
            session_key: key,
            status,
            message: text,
        } => {
            session_key = cstring(key);
            message = cstring(text.unwrap_or_default());
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::LoginStatus,
                login_status: login_status(status),
                enabled: false,
                configured: false,
                session_key: session_key.as_ptr(),
                message: message.as_ptr(),
                qrcode_url: ptr::null(),
                account_id: ptr::null(),
                base_url: ptr::null(),
                cdn_base_url: ptr::null(),
                name: ptr::null(),
                error: ptr::null(),
            }
        }
        ChannelEvent::LoginSucceeded {
            session_key: key,
            account_id: account,
            channel,
        } => {
            session_key = cstring(key);
            account_id = cstring(account);
            let enabled = channel.enabled;
            let configured = channel.configured;
            base_url = cstring(channel.base_url);
            cdn_base_url = cstring(channel.cdn_base_url);
            name = cstring(channel.name.unwrap_or_default());
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::LoginSucceeded,
                login_status: XClawFfiLoginStatus::Unknown,
                enabled,
                configured,
                session_key: session_key.as_ptr(),
                message: ptr::null(),
                qrcode_url: ptr::null(),
                account_id: account_id.as_ptr(),
                base_url: base_url.as_ptr(),
                cdn_base_url: cdn_base_url.as_ptr(),
                name: name.as_ptr(),
                error: ptr::null(),
            }
        }
        ChannelEvent::LoginFailed {
            session_key: key,
            error: reason,
        } => {
            session_key = cstring(key);
            error = cstring(reason);
            XClawFfiChannelEvent {
                kind: XClawFfiChannelEventKind::LoginFailed,
                login_status: XClawFfiLoginStatus::Unknown,
                enabled: false,
                configured: false,
                session_key: session_key.as_ptr(),
                message: ptr::null(),
                qrcode_url: ptr::null(),
                account_id: ptr::null(),
                base_url: ptr::null(),
                cdn_base_url: ptr::null(),
                name: ptr::null(),
                error: error.as_ptr(),
            }
        }
    };
    callback(&ffi_event, user_data);
}

fn dispatch_message_event(
    callback: XClawMessageEventCallback,
    user_data: *mut c_void,
    event: MessageEvent,
) {
    let Some(callback) = callback else {
        return;
    };
    match event {
        MessageEvent::Recorded { message } => {
            let kind = cstring(message.kind);
            let message_id = cstring(message.message_id.unwrap_or_default());
            let text = cstring(message.text);
            let ffi_event = XClawFfiMessageEvent {
                kind: XClawFfiMessageEventKind::Recorded,
                message: XClawFfiMessageRecord {
                    id: message.id,
                    kind: kind.as_ptr(),
                    message_id: message_id.as_ptr(),
                    sender_id: message.sender_id,
                    recipient_id: message.recipient_id,
                    text: text.as_ptr(),
                    has_media: message.has_media,
                    has_channel_timestamp: message.channel_timestamp.is_some(),
                    channel_timestamp: message.channel_timestamp.unwrap_or_default(),
                },
            };
            callback(&ffi_event, user_data);
        }
    }
}

fn simple_runtime_event(kind: XClawFfiRuntimeEventKind) -> XClawFfiRuntimeEvent {
    XClawFfiRuntimeEvent {
        kind,
        state: XClawFfiRuntimeState::Ready,
        message: ptr::null(),
    }
}

fn runtime_state(state: RuntimeState) -> XClawFfiRuntimeState {
    match state {
        RuntimeState::Created => XClawFfiRuntimeState::Created,
        RuntimeState::Starting => XClawFfiRuntimeState::Starting,
        RuntimeState::Ready => XClawFfiRuntimeState::Ready,
        RuntimeState::Stopping => XClawFfiRuntimeState::Stopping,
        RuntimeState::Stopped => XClawFfiRuntimeState::Stopped,
        RuntimeState::Failed => XClawFfiRuntimeState::Failed,
    }
}

fn login_status(status: ChannelLoginStatus) -> XClawFfiLoginStatus {
    match status {
        ChannelLoginStatus::Wait => XClawFfiLoginStatus::Wait,
        ChannelLoginStatus::Scaned => XClawFfiLoginStatus::Scaned,
        ChannelLoginStatus::Confirmed => XClawFfiLoginStatus::Confirmed,
        ChannelLoginStatus::Expired => XClawFfiLoginStatus::Expired,
        ChannelLoginStatus::ScanedButRedirect => XClawFfiLoginStatus::ScanedButRedirect,
        ChannelLoginStatus::NeedVerifyCode => XClawFfiLoginStatus::NeedVerifyCode,
        ChannelLoginStatus::VerifyCodeBlocked => XClawFfiLoginStatus::VerifyCodeBlocked,
        ChannelLoginStatus::BindedRedirect => XClawFfiLoginStatus::BindedRedirect,
    }
}

fn status_string(
    status: *const XClawChannelStatus,
    get: impl FnOnce(&XClawChannelStatus) -> *const c_char,
) -> *const c_char {
    if status.is_null() {
        return ptr::null();
    }
    get(unsafe { &*status })
}

fn message_string(
    record: *const XClawMessageRecord,
    get: impl FnOnce(&XClawMessageRecord) -> *const c_char,
) -> *const c_char {
    if record.is_null() {
        return ptr::null();
    }
    get(unsafe { &*record })
}

fn message_value<T: Copy>(
    record: *const XClawMessageRecord,
    get: impl FnOnce(&XClawMessageRecord) -> T,
    fallback: T,
) -> T {
    if record.is_null() {
        return fallback;
    }
    get(unsafe { &*record })
}

fn cstring(value: String) -> CString {
    CString::new(value).unwrap_or_else(|err| {
        let cleaned = err
            .into_vec()
            .into_iter()
            .filter(|byte| *byte != 0)
            .collect::<Vec<_>>();
        CString::new(cleaned).expect("nul bytes were removed")
    })
}

fn set_error(error_out: *mut *mut XClawError, message: impl Into<String>) {
    if error_out.is_null() {
        return;
    }
    let error = XClawError {
        message: cstring(message.into()),
    };
    unsafe {
        *error_out = Box::into_raw(Box::new(error));
    }
}
