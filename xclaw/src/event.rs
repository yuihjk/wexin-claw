use crate::channel::{ChannelInfo, ChannelLoginEvent, ChannelLoginStatus};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeState {
    Created,
    Starting,
    Ready,
    Stopping,
    Stopped,
    Failed,
}

#[derive(Clone, Debug)]
pub enum RuntimeEvent {
    StatusChanged { state: RuntimeState },
    Ready,
    Stopping,
    Stopped,
    Failed { message: String },
}

#[derive(Clone, Debug)]
pub enum ChannelEvent {
    Ready {
        account_id: String,
        channel: ChannelInfo,
    },
    LoginStarted {
        session_key: String,
        message: String,
    },
    LoginQr {
        session_key: String,
        qrcode_url: String,
        message: String,
    },
    LoginStatus {
        session_key: String,
        status: ChannelLoginStatus,
        message: Option<String>,
    },
    LoginSucceeded {
        session_key: String,
        account_id: String,
        channel: ChannelInfo,
    },
    LoginFailed {
        session_key: String,
        error: String,
    },
}

#[derive(Clone, Debug)]
pub enum MessageEvent {
    Recorded { message: MessageRecord },
}

#[derive(Clone, Debug)]
pub struct MessageRecord {
    pub id: i64,
    pub kind: String,
    pub message_id: Option<String>,
    pub sender_id: i64,
    pub recipient_id: i64,
    pub text: String,
    pub has_media: bool,
    pub channel_timestamp: Option<i64>,
}

impl From<ChannelLoginEvent> for ChannelEvent {
    fn from(event: ChannelLoginEvent) -> Self {
        match event {
            ChannelLoginEvent::Started {
                session_key,
                message,
            } => Self::LoginStarted {
                session_key,
                message,
            },
            ChannelLoginEvent::Qr {
                session_key,
                qrcode_url,
                message,
            } => Self::LoginQr {
                session_key,
                qrcode_url,
                message,
            },
            ChannelLoginEvent::Status {
                session_key,
                status,
                message,
            } => Self::LoginStatus {
                session_key,
                status,
                message,
            },
            ChannelLoginEvent::Succeeded {
                session_key,
                account_id,
                base_url,
                cdn_base_url,
                enabled,
                configured,
                name,
            } => Self::LoginSucceeded {
                session_key,
                account_id: account_id.clone(),
                channel: ChannelInfo {
                    account_id,
                    base_url,
                    cdn_base_url,
                    enabled,
                    configured,
                    name,
                },
            },
            ChannelLoginEvent::Failed { session_key, error } => {
                Self::LoginFailed { session_key, error }
            }
        }
    }
}
