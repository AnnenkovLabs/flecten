"""Harbor BaseInstalledAgent adapter for Flecten headless benchmark runs."""

from __future__ import annotations

import json
import os
import shlex
from pathlib import Path
from typing import Any

try:
    from harbor.agents.installed.base import BaseInstalledAgent, ExecInput
    from harbor.environments.base import BaseEnvironment
    from harbor.models.agent.context import AgentContext
    from harbor.models.trial.paths import EnvironmentPaths
except ImportError:  # Allow standalone import/testing outside Harbor runtime.
    class BaseInstalledAgent:  # type: ignore[no-redef]
        def __init__(self, logs_dir: Path, model_name: str | None = None, **kwargs: Any) -> None:
            self.logs_dir = logs_dir
            self.model_name = model_name

    class ExecInput:  # type: ignore[no-redef]
        def __init__(
            self,
            command: str,
            cwd: str | None = None,
            env: dict[str, str] | None = None,
            timeout_sec: int | None = None,
        ) -> None:
            self.command = command
            self.cwd = cwd
            self.env = env or {}
            self.timeout_sec = timeout_sec

    class BaseEnvironment:  # type: ignore[no-redef]
        pass

    class AgentContext:  # type: ignore[no-redef]
        n_input_tokens: int | None = None
        n_output_tokens: int | None = None
        n_cache_tokens: int | None = None
        cost_usd: float | None = None

    class EnvironmentPaths:  # type: ignore[no-redef]
        agent_dir = Path("/logs/agent")


FORWARDED_ENV_VARS = (
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "OPENROUTER_API_KEY",
    "DEEPSEEK_API_KEY",
    "MOONSHOT_API_KEY",
    "ZHIPU_API_KEY",
    "DASHSCOPE_API_KEY",
    "GROQ_API_KEY",
    "CEREBRAS_API_KEY",
    "FLECTEN_BASE_URL",
    "FLECTEN_API_KEY",
    "FLECTEN_MODEL",
    "FLECTEN_PROVIDER",
    "FLECTEN_REASONING",
    "FLECTEN_ARCHETYPE",
    "FLECTEN_NO_CRITIC",
)


VERSION = json.loads((Path(__file__).parents[2] / "package.json").read_text(encoding="utf-8"))["version"]

# The program of a mounted checkout, else the server archive of this version, checked against its sums.
INSTALL = r"""set -euo pipefail
command -v flecten >/dev/null 2>&1 && exit 0
if [ -n "${FLECTEN_REPO_DIR:-}" ]; then
  program="$FLECTEN_REPO_DIR/dist/flecten-agent"
  [ -x "$program" ] || { echo "$program is missing: run bun run build:agent first" >&2; exit 1; }
else
  case "$(uname -m)" in
    x86_64) arch=x64 ;;
    aarch64) arch=arm64 ;;
    *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
  esac
  archive="flecten-server-@VERSION@-linux-$arch.tar.gz"
  release="https://github.com/AnnenkovLabs/flecten/releases/download/v@VERSION@"
  mkdir -p /opt/flecten && cd /opt/flecten
  curl -fsSLO --proto '=https' "$release/$archive" -O "$release/SHA256SUMS.txt"
  awk -v name="$archive" '$2 == name || $2 == "*" name' SHA256SUMS.txt >archive.sum
  sha256sum --check --strict archive.sum
  tar -xzf "$archive" --no-same-owner
  program=/opt/flecten/flecten-agent
fi
ln -s "$program" /usr/local/bin/flecten
""".replace("@VERSION@", VERSION)


class FlectenAgent(BaseInstalledAgent):
    """Harbor adapter invoking `flecten` in kinetic `--benchmark` mode with ATIF output."""

    SUPPORTS_ATIF = True
    STATE_DIR = "/tmp/flecten-state"
    TRAJECTORY_FILENAME = "trajectory.json"
    PATCH_FILENAME = "patch.diff"
    STDERR_FILENAME = "flecten.stderr.log"

    def __init__(
        self,
        logs_dir: Path,
        model_name: str | None = None,
        max_turns: int | None = None,
        max_cost_usd: float | None = None,
        timeout_ms: int | None = None,
        reasoning: str | None = None,
        archetype: str | None = None,
        no_critic: bool = False,
        base_url: str | None = None,
        **kwargs: Any,
    ) -> None:
        super().__init__(logs_dir=logs_dir, model_name=model_name, **kwargs)
        self._max_turns = max_turns
        self._max_cost_usd = max_cost_usd
        self._timeout_ms = timeout_ms
        self._reasoning = reasoning or os.environ.get("FLECTEN_REASONING")
        self._archetype = archetype or os.environ.get("FLECTEN_ARCHETYPE")
        self._no_critic = no_critic or os.environ.get("FLECTEN_NO_CRITIC") == "1"
        self._base_url = base_url or os.environ.get("FLECTEN_BASE_URL")

    @staticmethod
    def name() -> str:
        return "flecten"

    async def install(self, environment: BaseEnvironment) -> None:
        await environment.exec(command=f"bash -c {shlex.quote(INSTALL)}")

    def _build_env(self) -> dict[str, str]:
        env: dict[str, str] = {"FLECTEN_BENCHMARK": "1"}
        for key in FORWARDED_ENV_VARS:
            value = os.environ.get(key)
            if value:
                env[key] = value
        return env

    def create_run_agent_commands(self, instruction: str) -> list[ExecInput]:
        agent_dir = Path(getattr(EnvironmentPaths, "agent_dir", "/logs/agent"))
        trajectory_path = agent_dir / self.TRAJECTORY_FILENAME
        patch_path = agent_dir / self.PATCH_FILENAME
        stderr_path = agent_dir / self.STDERR_FILENAME

        cmd_parts: list[str] = [
            "flecten",
            "-p",
            instruction,
            "--benchmark",
            "--state-dir",
            self.STATE_DIR,
            "--output-format",
            "atif",
        ]
        model = self.model_name or os.environ.get("FLECTEN_MODEL")
        if model:
            cmd_parts.extend(["--model", model])
        if self._base_url:
            cmd_parts.extend(["--base-url", self._base_url])
        if self._reasoning:
            cmd_parts.extend(["--reasoning", self._reasoning])
        if self._archetype:
            cmd_parts.extend(["--archetype", self._archetype])
        if self._no_critic:
            cmd_parts.append("--no-critic")
        if self._max_turns is not None:
            cmd_parts.extend(["--max-turns", str(self._max_turns)])
        if self._max_cost_usd is not None:
            cmd_parts.extend(["--max-cost", str(self._max_cost_usd)])
        if self._timeout_ms is not None:
            cmd_parts.extend(["--timeout", str(self._timeout_ms)])

        quoted = " ".join(shlex.quote(part) for part in cmd_parts)
        shell_cmd = (
            f"mkdir -p {shlex.quote(str(agent_dir))} {shlex.quote(self.STATE_DIR)} && "
            f"set +e; {quoted} > {shlex.quote(str(trajectory_path))} 2> {shlex.quote(str(stderr_path))}; "
            "rc=$?; "
            f"if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then git diff > {shlex.quote(str(patch_path))} || true; fi; "
            "exit $rc"
        )
        return [ExecInput(command=f"bash -lc {shlex.quote(shell_cmd)}", env=self._build_env())]

    def populate_context_post_run(self, context: AgentContext) -> None:
        trajectory_path = Path(self.logs_dir) / self.TRAJECTORY_FILENAME
        if not trajectory_path.exists():
            return
        try:
            data = json.loads(trajectory_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return

        metrics = data.get("final_metrics")
        if not isinstance(metrics, dict):
            return

        prompt_tokens = metrics.get("total_prompt_tokens")
        completion_tokens = metrics.get("total_completion_tokens")
        cached_tokens = metrics.get("total_cached_tokens")
        cost_usd = metrics.get("total_cost_usd")

        if isinstance(prompt_tokens, int):
            context.n_input_tokens = prompt_tokens
        if isinstance(completion_tokens, int):
            context.n_output_tokens = completion_tokens
        if isinstance(cached_tokens, int):
            context.n_cache_tokens = cached_tokens
        if isinstance(cost_usd, (int, float)):
            context.cost_usd = float(cost_usd)
