const MASK = "[redacted]";
const MASKED = /^\[redacted(?::[^\]]*)?\]$/;

const KEY_NAME =
  "[A-Za-z0-9_.-]{0,64}(?:authorization|api[_-]?key|token|secret|password|passwd|cookie)[A-Za-z0-9_.-]{0,64}";
const KEY = `(?<![A-Za-z0-9_.-])${KEY_NAME}(?![A-Za-z0-9_.-])`;
const KEY_END =
  "(?<![A-Za-z0-9_.-])(?:[A-Za-z0-9_.-]{0,64}(?:authorization|api[_-]?key|token|secret|password|passwd|cookie)|[A-Za-z0-9_.-]{0,64}secret[A-Za-z0-9_.-]{0,64}key)(?![A-Za-z0-9_.-])";

const PEM =
  /-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----[\s\S]*?-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/g;
const JWT = /\beyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*/g;
const GITHUB = /\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b/g;
const GOOGLE = /\bAIza[0-9A-Za-z_-]{35}\b/g;
const AWS = /\b(?:AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA)[A-Z0-9]{16}\b/g;
const OPENAI = /\bsk-[A-Za-z0-9_-]{8,}\b/g;
const BEARER = /\b(Bearer\s+)([A-Za-z0-9\-._~+/]{8,}={0,2})/gi;
const QUOTED = new RegExp(
  String.raw`((?:(["'])${KEY_END}\2|${KEY_END})\s*[:=]\s*)(["'])((?:\\[\s\S]|[^\\])*?)\3`,
  "gi",
);
const ASSIGN = new RegExp(String.raw`(${KEY}\s*[:=]\s*)([^\r\n"']+)`, "gi");
// Every pattern above needs one of these fragments: text without them skips the slow full pass.
const NAMED = /authorization|api[_-]?key|token|secret|password|passwd|cookie/i;
const CANDIDATE = new RegExp(
  `${NAMED.source}|-----BEGIN|eyJ|gh[pousr]_|github_pat_|AIza|AKIA|ASIA|AIDA|AROA|AIPA|ANPA|ANVA|ASCA|sk-|Bearer`,
  "i",
);

function maskToken(value: string): string {
  const text = value.trim();
  if (text.length === 0) return value;
  if (MASKED.test(text)) return text;
  if (text.length <= 16) return MASK;
  return `[redacted:${text.slice(0, 4)}…${text.slice(-4)}]`;
}

function maskValue(value: string): string {
  if (MASKED.test(value)) return value;
  const scheme = /^(Bearer|Basic|Token)\s+(\S.*)$/i.exec(value);
  if (scheme?.[1] !== undefined && scheme[2] !== undefined) {
    return `${scheme[1]} ${maskToken(scheme[2])}`;
  }
  return maskToken(value);
}

/** Masks what looks like a credential, for errors that end up in output and logs. */
export function redact(text: string): string {
  if (!CANDIDATE.test(text)) return text;
  let output = text.replace(PEM, "[redacted:pem]");
  for (const pattern of [JWT, GITHUB, GOOGLE, AWS, OPENAI]) {
    output = output.replace(pattern, (token: string) => maskToken(token));
  }
  if (NAMED.test(output)) {
    output = output.replace(
      QUOTED,
      (_match: string, prefix: string, _keyQuote: string, quote: string, value: string) =>
        `${prefix}${quote}${maskValue(value)}${quote}`,
    );
    output = output.replace(
      ASSIGN,
      (_match: string, prefix: string, value: string) => `${prefix}${maskValue(value)}`,
    );
  }
  output = output.replace(
    BEARER,
    (_match: string, prefix: string, token: string) => `${prefix}${maskToken(token)}`,
  );
  return output;
}
