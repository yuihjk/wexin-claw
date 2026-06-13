import type { WeixinMessage } from "openclaw-weixin/src/api/types.js";

export type WeixinCredentials = {
  accountId: string;
  token?: string;
  baseUrl?: string;
  cdnBaseUrl?: string;
};

export type WeixinChannelInfo = {
  accountId: string;
  baseUrl: string;
  cdnBaseUrl: string;
  enabled: boolean;
  configured: boolean;
  name?: string;
};

export type WeixinLoginStatus =
  | "wait"
  | "scaned"
  | "confirmed"
  | "expired"
  | "scaned_but_redirect"
  | "need_verifycode"
  | "verify_code_blocked"
  | "binded_redirect";

export type WeixinLoginEvent =
  | { type: "loginStarted"; sessionKey: string; message: string }
  | { type: "loginQr"; sessionKey: string; qrcodeUrl: string; message: string }
  | { type: "loginStatus"; sessionKey: string; status: WeixinLoginStatus; message?: string }
  | ({ type: "loginSucceeded"; sessionKey: string } & WeixinChannelInfo)
  | { type: "loginFailed"; sessionKey: string; error: string };

export type WeixinLoginEventHandler = (event: WeixinLoginEvent) => void | Promise<void>;

export type WeixinChannelOptions = {
  credentials: WeixinCredentials;
  longPollTimeoutMs?: number;
  persistCursor?: boolean;
  notifyOnStartStop?: boolean;
  allowFrom?: string[];
};

export type InboundMessage = {
  messageId: string;
  accountId: string;
  from: string;
  to?: string;
  text: string;
  contextToken?: string;
  hasMedia: boolean;
  timestamp?: number;
  raw: WeixinMessage;
};

export type MessageHandler = (message: InboundMessage) => void | Promise<void>;
