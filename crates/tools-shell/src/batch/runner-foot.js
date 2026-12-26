  })();
  if (__value !== undefined) {
    process.stdout.write(RPC_PREFIX + safeFrame({ type: 'return', value: __value }) + '\n');
  }
} catch (err) {
  const message = err instanceof Error ? err.message : String(err);
  const loc = extractSnippetLocation(err, FIRST_LINE);
  process.stdout.write(
    RPC_PREFIX + JSON.stringify({ type: 'error', error: message, ...(loc ?? {}) }) + '\n',
  );
  process.exitCode = 1;
} finally {
  await reader.cancel().catch(() => {});
  await stdinLoop.catch(() => {});
}
