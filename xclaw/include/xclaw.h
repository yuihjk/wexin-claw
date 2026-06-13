#ifndef XCLAW_H
#define XCLAW_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct XClawHandle XClawHandle;
typedef struct XClawError XClawError;
typedef struct XClawChannelStatus XClawChannelStatus;
typedef struct XClawMessageList XClawMessageList;
typedef struct XClawMessageRecord XClawMessageRecord;

typedef enum {
  XCLAW_RUNTIME_EVENT_STATUS_CHANGED = 1,
  XCLAW_RUNTIME_EVENT_READY = 2,
  XCLAW_RUNTIME_EVENT_STOPPING = 3,
  XCLAW_RUNTIME_EVENT_STOPPED = 4,
  XCLAW_RUNTIME_EVENT_FAILED = 5,
} XClawRuntimeEventKind;

typedef enum {
  XCLAW_CHANNEL_EVENT_LOGIN_STARTED = 20,
  XCLAW_CHANNEL_EVENT_LOGIN_QR = 21,
  XCLAW_CHANNEL_EVENT_LOGIN_STATUS = 22,
  XCLAW_CHANNEL_EVENT_LOGIN_SUCCEEDED = 23,
  XCLAW_CHANNEL_EVENT_LOGIN_FAILED = 24,
  XCLAW_CHANNEL_EVENT_READY = 25,
} XClawChannelEventKind;

typedef enum {
  XCLAW_MESSAGE_EVENT_RECORDED = 1,
} XClawMessageEventKind;

typedef enum {
  XCLAW_RUNTIME_CREATED = 0,
  XCLAW_RUNTIME_STARTING = 1,
  XCLAW_RUNTIME_READY = 2,
  XCLAW_RUNTIME_STOPPING = 3,
  XCLAW_RUNTIME_STOPPED = 4,
  XCLAW_RUNTIME_FAILED = 5,
} XClawRuntimeState;

typedef enum {
  XCLAW_LOGIN_STATUS_UNKNOWN = 0,
  XCLAW_LOGIN_STATUS_WAIT = 1,
  XCLAW_LOGIN_STATUS_SCANED = 2,
  XCLAW_LOGIN_STATUS_CONFIRMED = 3,
  XCLAW_LOGIN_STATUS_EXPIRED = 4,
  XCLAW_LOGIN_STATUS_SCANED_BUT_REDIRECT = 5,
  XCLAW_LOGIN_STATUS_NEED_VERIFY_CODE = 6,
  XCLAW_LOGIN_STATUS_VERIFY_CODE_BLOCKED = 7,
  XCLAW_LOGIN_STATUS_BINDED_REDIRECT = 8,
} XClawLoginStatus;

typedef enum {
  XCLAW_MESSAGE_CURSOR_LATEST = 0,
  XCLAW_MESSAGE_CURSOR_BEFORE = 1,
  XCLAW_MESSAGE_CURSOR_AFTER = 2,
} XClawMessageCursorMode;

typedef struct {
  XClawRuntimeEventKind kind;
  XClawRuntimeState state;
  const char *message;
} XClawRuntimeEvent;

typedef struct {
  XClawChannelEventKind kind;
  XClawLoginStatus login_status;
  bool enabled;
  bool configured;
  const char *session_key;
  const char *message;
  const char *qrcode_url;
  const char *account_id;
  const char *base_url;
  const char *cdn_base_url;
  const char *name;
  const char *error;
} XClawChannelEvent;

typedef struct {
  int64_t id;
  const char *kind;
  const char *message_id;
  int64_t sender_id;
  int64_t recipient_id;
  const char *text;
  bool has_media;
  bool has_channel_timestamp;
  int64_t channel_timestamp;
} XClawMessageEventRecord;

typedef struct {
  XClawMessageEventKind kind;
  XClawMessageEventRecord message;
} XClawMessageEvent;

typedef void (*XClawRuntimeEventCallback)(const XClawRuntimeEvent *event, void *user_data);
typedef void (*XClawChannelEventCallback)(const XClawChannelEvent *event, void *user_data);
typedef void (*XClawMessageEventCallback)(const XClawMessageEvent *event, void *user_data);

typedef struct {
  XClawRuntimeEventCallback runtime;
  XClawChannelEventCallback channel;
  XClawMessageEventCallback message;
  void *user_data;
} XClawCallbacks;

XClawHandle *xclaw_create(
  const XClawCallbacks *callbacks,
  XClawError **error_out
);

bool xclaw_start(XClawHandle *handle, XClawError **error_out);
bool xclaw_stop(XClawHandle *handle, XClawError **error_out);
void xclaw_free(XClawHandle *handle);

XClawChannelStatus *xclaw_channel_status(
  XClawHandle *handle,
  XClawError **error_out
);
void xclaw_channel_status_free(XClawChannelStatus *status);
bool xclaw_channel_status_connected(const XClawChannelStatus *status);
const char *xclaw_channel_status_account_id(const XClawChannelStatus *status);
const char *xclaw_channel_status_last_error(const XClawChannelStatus *status);
bool xclaw_channel_status_has_payload(const XClawChannelStatus *status);
const char *xclaw_channel_status_payload_account_id(const XClawChannelStatus *status);
const char *xclaw_channel_status_base_url(const XClawChannelStatus *status);
const char *xclaw_channel_status_cdn_base_url(const XClawChannelStatus *status);
bool xclaw_channel_status_enabled(const XClawChannelStatus *status);
bool xclaw_channel_status_configured(const XClawChannelStatus *status);
const char *xclaw_channel_status_name(const XClawChannelStatus *status);

XClawMessageList *xclaw_messages_query(
  XClawHandle *handle,
  XClawMessageCursorMode mode,
  int64_t cursor_id,
  uint32_t limit,
  XClawError **error_out
);
bool xclaw_messages_has_more(const XClawMessageList *list);
size_t xclaw_messages_len(const XClawMessageList *list);
const XClawMessageRecord *xclaw_messages_get(const XClawMessageList *list, size_t index);
void xclaw_messages_free(XClawMessageList *list);
int64_t xclaw_message_id(const XClawMessageRecord *record);
const char *xclaw_message_kind(const XClawMessageRecord *record);
const char *xclaw_message_external_id(const XClawMessageRecord *record);
int64_t xclaw_message_sender_id(const XClawMessageRecord *record);
int64_t xclaw_message_recipient_id(const XClawMessageRecord *record);
const char *xclaw_message_text(const XClawMessageRecord *record);
bool xclaw_message_has_media(const XClawMessageRecord *record);
bool xclaw_message_has_channel_timestamp(const XClawMessageRecord *record);
int64_t xclaw_message_channel_timestamp(const XClawMessageRecord *record);

const char *xclaw_error_message(const XClawError *error);
void xclaw_error_free(XClawError *error);

#ifdef __cplusplus
}
#endif

#endif
