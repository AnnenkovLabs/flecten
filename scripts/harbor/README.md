# Flecten Harbor Adapter

Harbor `BaseInstalledAgent` adapter for running Flecten in UX-free `--benchmark` mode on Terminal-Bench 2.1/4.1, SWE-bench, and FrontierHarness evaluations.

## What `--benchmark` Enables

`FlectenAgent` invokes:

```bash
flecten -p "<instruction>" \
  --benchmark \
  --state-dir /tmp/flecten-state \
  --output-format atif
```

The `--benchmark` preset configures:

- `--single-session`: runs one autonomous coding session without Talker/Worker split.
- `--access-mode full` and `--no-sandbox`: allows unrestricted workspace/shell execution and preserves full container `process.env` (`VIRTUAL_ENV`, `CONDA_PREFIX`, `PYTHONPATH`, `GOPATH`, `CARGO_HOME`, `RUSTUP_HOME`, `JAVA_HOME`, `NODE_PATH`, proxies, `CC`/`CXX`/`PKG_CONFIG_PATH`).
- `--no-checkpoints`: disables shadow-git shell snapshots.
- `--no-telemetry`: disables telemetry and diagnostics upload.
- `--no-memory`: disables memory injection, memory capture, and strips `memoryCandidates` from `done`.
- `--headless`: uses `prompts/headless-base.md`, omits desktop HTML summary instructions, and hides `ask`, `module`, and `skill` when unused.
- `--state-dir /tmp/flecten-state`: keeps all `.flecten` logs, locks, secrets, and scratch directories outside the repository so `git status` remains clean.

## Usage with Harbor

```bash
harbor run \
  -d terminal-bench@2.0 \
  --agent-import-path scripts.harbor.flecten_agent:FlectenAgent \
  -m anthropic/claude-sonnet-4-6
```

## What Runs in the Container

The adapter installs the built program as `/usr/local/bin/flecten`. With `FLECTEN_REPO_DIR` set in the container it links `dist/flecten-agent` of that mounted checkout (run `bun run build:agent` on Linux first). Otherwise it downloads the server archive of the version in `package.json` from the GitHub release and checks it against `SHA256SUMS.txt`; the image then needs `curl`.

## Environment Variables

Forwarded automatically from host environment into the container run:

- Provider API keys: `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY`, `MOONSHOT_API_KEY`, `ZHIPU_API_KEY`, `DASHSCOPE_API_KEY`, `GROQ_API_KEY`, `CEREBRAS_API_KEY`, `FLECTEN_API_KEY`
- Endpoint and model overrides: `FLECTEN_BASE_URL`, `FLECTEN_PROVIDER`, `FLECTEN_MODEL`, `FLECTEN_REASONING`
- Optional agent kwargs: `max_turns`, `timeout_ms`, `reasoning`, `base_url`

## Trajectory and Metrics

Stdout is written to `/logs/agent/trajectory.json` in `ATIF-v1.2` format, and `populate_context_post_run` populates `n_input_tokens`, `n_output_tokens`, `n_cache_tokens`, and `cost_usd` from `final_metrics`.
