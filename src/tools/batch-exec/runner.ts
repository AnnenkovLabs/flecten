export const RPC_PREFIX = "__FLECTEN_RPC__:";

export interface BuiltRunner {
  source: string;
  userCodeStartLine: number;
}

/**
 * Generates the isolated Bun runner script with ergonomic Code Mode helpers,
 * bounded concurrency (`mapLimit`), and 1-based user snippet error line mapping.
 */
export function buildRunnerSource(userCode: string, runnerBasename: string): BuiltRunner {
  const headerLines = [
    `const RPC_PREFIX = ${JSON.stringify(RPC_PREFIX)};`,
    `const RUNNER_BASENAME = ${JSON.stringify(runnerBasename)};`,
    "let nextId = 1;",
    "const pending = new Map();",
    "let stdinBuffer = '';",
    "const decoder = new TextDecoder();",
    "const reader = Bun.stdin.stream().getReader();",
    "let readerClosed = false;",
    "",
    "async function pumpStdin() {",
    "  try {",
    "    while (true) {",
    "      const { value, done } = await reader.read();",
    "      if (done) break;",
    "      stdinBuffer += decoder.decode(value, { stream: true });",
    "      let nl = stdinBuffer.indexOf('\\n');",
    "      while (nl !== -1) {",
    "        const line = stdinBuffer.slice(0, nl);",
    "        stdinBuffer = stdinBuffer.slice(nl + 1);",
    "        if (line.startsWith(RPC_PREFIX)) {",
    "          const msg = JSON.parse(line.slice(RPC_PREFIX.length));",
    "          const entry = pending.get(msg.id);",
    "          if (entry) {",
    "            pending.delete(msg.id);",
    "            if (msg.ok) entry.resolve(msg.result);",
    "            else entry.reject(new Error(msg.error || 'RPC call failed'));",
    "          }",
    "        }",
    "        nl = stdinBuffer.indexOf('\\n');",
    "      }",
    "    }",
    "  } catch {",
    "  } finally {",
    "    readerClosed = true;",
    "    for (const entry of pending.values()) entry.reject(new Error('RPC channel closed'));",
    "    pending.clear();",
    "  }",
    "}",
    "const stdinLoop = pumpStdin();",
    "",
    "function safeFrame(payload) {",
    "  try {",
    "    return JSON.stringify(payload);",
    "  } catch {",
    "    return JSON.stringify({ type: payload.type, value: String(payload.value) });",
    "  }",
    "}",
    "",
    "function rpc(method, params) {",
    "  return new Promise((resolve, reject) => {",
    "    if (readerClosed) return reject(new Error('RPC channel closed'));",
    "    const id = nextId++;",
    "    pending.set(id, { resolve, reject });",
    "    process.stdout.write(RPC_PREFIX + JSON.stringify({ id, method, params }) + '\\n');",
    "  });",
    "}",
    "",
    "function read(pathOrArgs, offset, limit) {",
    "  if (typeof pathOrArgs === 'string') {",
    "    const args = { path: pathOrArgs };",
    "    if (typeof offset === 'number') args.offset = offset;",
    "    if (typeof limit === 'number') args.limit = limit;",
    "    return rpc('read', args);",
    "  }",
    "  return rpc('read', pathOrArgs);",
    "}",
    "function grep(patternOrArgs, path) {",
    "  if (typeof patternOrArgs === 'string') {",
    "    const args = { pattern: patternOrArgs };",
    "    if (typeof path === 'string') args.path = path;",
    "    return rpc('grep', args);",
    "  }",
    "  return rpc('grep', patternOrArgs);",
    "}",
    "function glob(patternOrArgs, path) {",
    "  if (typeof patternOrArgs === 'string') {",
    "    const args = { pattern: patternOrArgs };",
    "    if (typeof path === 'string') args.path = path;",
    "    return rpc('glob', args);",
    "  }",
    "  return rpc('glob', patternOrArgs);",
    "}",
    "function edit(pathOrArgs, oldString, newString, replaceAll) {",
    "  if (typeof pathOrArgs === 'string') {",
    "    const args = { path: pathOrArgs, oldString, newString };",
    "    if (typeof replaceAll === 'boolean') args.replaceAll = replaceAll;",
    "    return rpc('edit', args);",
    "  }",
    "  return rpc('edit', pathOrArgs);",
    "}",
    "function write(pathOrArgs, content) {",
    "  if (typeof pathOrArgs === 'string') {",
    "    return rpc('write', { path: pathOrArgs, content });",
    "  }",
    "  return rpc('write', pathOrArgs);",
    "}",
    "function apply_patch(patchOrArgs) {",
    "  if (typeof patchOrArgs === 'string') return rpc('apply_patch', { patch: patchOrArgs });",
    "  return rpc('apply_patch', patchOrArgs);",
    "}",
    "const applyPatch = apply_patch;",
    "function lsp(opOrArgs, path, line, character) {",
    "  if (typeof opOrArgs === 'string') {",
    "    const args = { op: opOrArgs };",
    "    if (typeof path === 'string') args.path = path;",
    "    if (typeof line === 'number') args.line = line;",
    "    if (typeof character === 'number') args.character = character;",
    "    return rpc('lsp', args);",
    "  }",
    "  return rpc('lsp', opOrArgs);",
    "}",
    "function bash(commandOrArgs, timeoutMs) {",
    "  if (typeof commandOrArgs === 'string') {",
    "    const args = { command: commandOrArgs };",
    "    if (typeof timeoutMs === 'number') args.timeoutMs = timeoutMs;",
    "    return rpc('bash', args);",
    "  }",
    "  return rpc('bash', commandOrArgs);",
    "}",
    "const callTool = (name, args) => rpc('callTool', { name, args: args ?? {} });",
    "const listTools = () => rpc('listTools', {});",
    "const saveScratchTool = (name, code) => rpc('saveScratchTool', { name, code });",
    "const listScratchTools = () => rpc('listScratchTools', {});",
    "const runScratchTool = (name, args) => rpc('runScratchTool', { name, args });",
    "",
    "async function mapLimit(items, concurrency, fn) {",
    "  const list = Array.from(items);",
    "  const cap = Math.max(1, Math.min(32, Math.floor(Number(concurrency) || 4)));",
    "  const out = new Array(list.length);",
    "  let next = 0;",
    "  const workers = Array.from({ length: Math.min(cap, list.length) }, async () => {",
    "    while (next < list.length) {",
    "      const idx = next++;",
    "      out[idx] = await fn(list[idx], idx);",
    "    }",
    "  });",
    "  await Promise.all(workers);",
    "  return out;",
    "}",
    "",
    "function extractSnippetLocation(err, startLine) {",
    "  if (!(err instanceof Error) || typeof err.stack !== 'string') return undefined;",
    "  const marker = RUNNER_BASENAME + ':';",
    "  let cursor = 0;",
    "  while (cursor < err.stack.length) {",
    "    const at = err.stack.indexOf(marker, cursor);",
    "    if (at === -1) break;",
    "    let pos = at + marker.length;",
    "    let lineText = '';",
    "    while (pos < err.stack.length && err.stack.charCodeAt(pos) >= 48 && err.stack.charCodeAt(pos) <= 57) {",
    "      lineText += err.stack[pos++];",
    "    }",
    "    let colText = '';",
    "    if (err.stack[pos] === ':') {",
    "      pos += 1;",
    "      while (pos < err.stack.length && err.stack.charCodeAt(pos) >= 48 && err.stack.charCodeAt(pos) <= 57) {",
    "        colText += err.stack[pos++];",
    "      }",
    "    }",
    "    const rawLine = Number(lineText);",
    "    if (Number.isFinite(rawLine) && rawLine >= startLine) {",
    "      return { line: rawLine - startLine + 1, col: colText ? Number(colText) : undefined };",
    "    }",
    "    cursor = pos + 1;",
    "  }",
    "  return undefined;",
    "}",
    "",
    "try {",
    "  const __value = await (async () => {",
  ];

  // User code starts on the exact line immediately following headerLines.
  const userCodeStartLine = headerLines.length + 1;
  const footerLines = [
    "  })();",
    "  if (__value !== undefined) {",
    "    process.stdout.write(RPC_PREFIX + safeFrame({ type: 'return', value: __value }) + '\\n');",
    "  }",
    "} catch (err) {",
    "  const message = err instanceof Error ? err.message : String(err);",
    `  const loc = extractSnippetLocation(err, ${userCodeStartLine});`,
    "  process.stdout.write(",
    "    RPC_PREFIX + JSON.stringify({ type: 'error', error: message, ...(loc ?? {}) }) + '\\n',",
    "  );",
    "  process.exitCode = 1;",
    "} finally {",
    "  await reader.cancel().catch(() => {});",
    "  await stdinLoop.catch(() => {});",
    "}",
    "",
  ];

  return {
    source: [...headerLines, userCode, ...footerLines].join("\n"),
    userCodeStartLine,
  };
}

/** Rewrites raw runner file line numbers in Bun parse/syntax stderr into 1-based snippet lines. */
export function remapRunnerStderr(
  stderrText: string,
  runnerBasename: string,
  userCodeStartLine: number,
): string {
  const marker = `${runnerBasename}:`;
  if (!stderrText.includes(marker)) return stderrText;
  let out = "";
  let cursor = 0;
  while (cursor < stderrText.length) {
    const at = stderrText.indexOf(marker, cursor);
    if (at === -1) {
      out += stderrText.slice(cursor);
      break;
    }
    out += stderrText.slice(cursor, at);
    let pos = at + marker.length;
    let lineText = "";
    while (
      pos < stderrText.length &&
      stderrText.charCodeAt(pos) >= 48 &&
      stderrText.charCodeAt(pos) <= 57
    ) {
      lineText += stderrText[pos];
      pos += 1;
    }
    const rawLine = Number(lineText);
    if (lineText.length > 0 && Number.isFinite(rawLine) && rawLine >= userCodeStartLine) {
      out += `snippet:${rawLine - userCodeStartLine + 1}`;
      cursor = pos;
    } else {
      out += marker;
      cursor = at + marker.length;
    }
  }
  return out;
}
