const { readFileSync } = require("node:fs");
const { join } = require("node:path");

/** Wire constants and the discovery record shared by the flectend daemon and its clients. */
const DAEMON_NAME = "flectend";
const DAEMON_PROTOCOL_VERSION = 1;
const DAEMON_HOST = "127.0.0.1";
const DAEMON_RECORD_FILE = "flectend.json";
const DAEMON_LOCK_FILE = "flectend.lock";
const DAEMON_SUBPROTOCOL = "flecten.v1";
const DAEMON_BEARER_SUBPROTOCOL_PREFIX = "flecten.bearer.";
/** A client that closes its socket with this code lets go of the workspace on purpose. */
const DAEMON_RELEASE_CLOSE_CODE = 1000;
const MIN_TOKEN_LENGTH = 32;
const MAX_CURSOR_DIGITS = 16;

function isDigits(text) {
  if (text.length === 0 || text.length > MAX_CURSOR_DIGITS) return false;
  for (const char of text) if (char < "0" || char > "9") return false;
  return true;
}

/** The record may only point at this machine: a client sends its token to that address. */
function loopbackOrigin(value) {
  if (typeof value !== "string") return null;
  let url;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" || url.hostname !== DAEMON_HOST || url.port === "") return null;
  if (url.username || url.password || url.pathname !== "/" || url.search || url.hash) return null;
  return url.origin;
}

function isText(value, min = 1) {
  return typeof value === "string" && value.length >= min && value.length <= 512;
}

exports.DAEMON_NAME = DAEMON_NAME;
exports.DAEMON_PROTOCOL_VERSION = DAEMON_PROTOCOL_VERSION;
exports.DAEMON_HOST = DAEMON_HOST;
exports.DAEMON_RECORD_FILE = DAEMON_RECORD_FILE;
exports.DAEMON_LOCK_FILE = DAEMON_LOCK_FILE;
exports.DAEMON_SUBPROTOCOL = DAEMON_SUBPROTOCOL;
exports.DAEMON_BEARER_SUBPROTOCOL_PREFIX = DAEMON_BEARER_SUBPROTOCOL_PREFIX;
exports.DAEMON_RELEASE_CLOSE_CODE = DAEMON_RELEASE_CLOSE_CODE;
/** IANA WebSocket Service Restart. Rediscover a replacement instead of reconnecting to this address. */
exports.DAEMON_RESTART_CLOSE_CODE = 1012;

/** A stream position: the daemon instance that issued it and its place in that instance. */
exports.formatCursor = function formatCursor(epoch, cursor) {
  return `${epoch}-${cursor}`;
};

/** Reads "<epoch>-<cursor>"; null for anything else. */
exports.parseCursor = function parseCursor(value) {
  if (typeof value !== "string" || value.length > 128) return null;
  const dash = value.lastIndexOf("-");
  if (dash <= 0) return null;
  const digits = value.slice(dash + 1);
  if (!isDigits(digits)) return null;
  const cursor = Number(digits);
  if (!Number.isSafeInteger(cursor)) return null;
  return { epoch: value.slice(0, dash), cursor };
};

exports.daemonRecordPath = function daemonRecordPath(profile) {
  return join(profile, DAEMON_RECORD_FILE);
};

/** Shape check of the discovery record at the file boundary; null when it cannot be trusted. */
exports.parseDaemonRecord = function parseDaemonRecord(text) {
  let value;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const url = loopbackOrigin(value.url);
  if (value.name !== DAEMON_NAME || url === null) return null;
  if (!Number.isSafeInteger(value.pid) || value.pid <= 0) return null;
  if (!Number.isSafeInteger(value.protocolVersion) || value.protocolVersion <= 0) return null;
  if (!isText(value.token, MIN_TOKEN_LENGTH)) return null;
  if (!isText(value.version) || !isText(value.epoch) || !isText(value.startedAt)) return null;
  return Object.freeze({
    name: DAEMON_NAME,
    pid: value.pid,
    url,
    token: value.token,
    protocolVersion: value.protocolVersion,
    version: value.version,
    epoch: value.epoch,
    startedAt: value.startedAt,
    owned: value.owned === true,
  });
};

/** The record of the profile's daemon, or null when there is none or it does not parse. */
exports.readDaemonRecord = function readDaemonRecord(profile) {
  try {
    return exports.parseDaemonRecord(readFileSync(exports.daemonRecordPath(profile), "utf8"));
  } catch {
    return null;
  }
};

/** A 202 only accepted the request. Both clients wait for a new authenticated instance. */
exports.waitForReplacement = async function waitForReplacement(previous, locate, signal) {
  const { setTimeout: sleep } = require("node:timers/promises");
  const deadline = AbortSignal.timeout(30_000);
  const stop = signal ? AbortSignal.any([signal, deadline]) : deadline;
  while (!stop.aborted) {
    await sleep(100, undefined, { signal: stop });
    const candidate = await locate();
    if (
      candidate &&
      candidate.record.pid !== previous.pid &&
      candidate.record.epoch !== previous.epoch
    )
      return candidate.record;
  }
  throw new Error("the replacement host did not start in time");
};
