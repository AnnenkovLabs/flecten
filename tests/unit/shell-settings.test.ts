import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import type { TerminalProfile } from "../../shared/terminal";
import { listShellProfiles } from "../../src/terminal/profiles";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import {
  CUSTOM_SHELL,
  isCustomShellValue,
  SYSTEM_DEFAULT_SHELL,
  shellPlaceholder,
  shellRowDescription,
  shellSelectOptions,
  shellSelectValue,
} from "../../ui/src/lib/settings/shell";

beforeEach(() => {
  setLocale("en");
});

afterEach(() => {
  setLocale("en");
});

describe("shell discovery and dropdown state", () => {
  test("discovers POSIX shells from PATH and /etc/shells while filtering restricted entries", () => {
    const existing = new Set([
      "/usr/bin/zsh",
      "/usr/bin/bash",
      "/opt/homebrew/bin/fish",
      "/usr/bin/elvish",
      "/usr/bin/git-shell",
      "/usr/bin/systemd-home-fallback-shell",
      "/sbin/nologin",
    ]);
    const whichMap: Record<string, string> = {
      zsh: "/usr/bin/zsh",
      bash: "/usr/bin/bash",
    };

    const profiles = listShellProfiles(
      undefined,
      "linux",
      { SHELL: "/usr/bin/zsh" },
      (path) => existing.has(path),
      (name) => whichMap[name] ?? null,
      [
        "/usr/bin/zsh",
        "/opt/homebrew/bin/fish",
        "/usr/bin/elvish",
        "/usr/bin/git-shell",
        "/usr/bin/systemd-home-fallback-shell",
        "/sbin/nologin",
      ],
    );

    expect(profiles.map((entry) => entry.shell)).toEqual([
      "/usr/bin/zsh",
      "/usr/bin/bash",
      "/opt/homebrew/bin/fish",
      "/usr/bin/elvish",
    ]);
    expect(profiles[0]?.isDefault).toBe(true);
    expect(profiles[2]?.label).toBe("fish");
    expect(profiles[3]?.label).toBe("elvish");
  });

  test("discovers Windows shells and labels Git Bash cleanly", () => {
    const existing = new Set([
      "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
      "C:\\Windows\\System32\\cmd.exe",
      "C:\\Program Files\\Git\\bin\\bash.exe",
    ]);
    const whichMap: Record<string, string> = {
      pwsh: "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
    };

    const profiles = listShellProfiles(
      undefined,
      "win32",
      {
        ProgramFiles: "C:\\Program Files",
        SystemRoot: "C:\\Windows",
        ComSpec: "C:\\Windows\\System32\\cmd.exe",
      },
      (path) => existing.has(path),
      (name) => whichMap[name] ?? null,
      [],
    );

    expect(profiles.map((entry) => [entry.label, entry.shell])).toEqual([
      ["PowerShell", "C:\\Program Files\\PowerShell\\7\\pwsh.exe"],
      ["Command Prompt", "C:\\Windows\\System32\\cmd.exe"],
      ["Git Bash", "C:\\Program Files\\Git\\bin\\bash.exe"],
    ]);
    expect(profiles[0]?.isDefault).toBe(true);
  });

  test("maps system default, detected shells, Windows paths, and custom values cleanly", () => {
    const profiles: TerminalProfile[] = [
      { id: "zsh", label: "zsh", shell: "/usr/bin/zsh", isDefault: true },
      { id: "fish", label: "fish", shell: "/usr/bin/fish", isDefault: false },
    ];

    const options = shellSelectOptions(profiles);
    expect(options.map((option) => [option.value, option.label, option.detail])).toEqual([
      [SYSTEM_DEFAULT_SHELL, "System default", "/usr/bin/zsh"],
      ["/usr/bin/zsh", "zsh", "/usr/bin/zsh"],
      ["/usr/bin/fish", "fish", "/usr/bin/fish"],
      [CUSTOM_SHELL, "Custom path", undefined],
    ]);

    expect(shellSelectValue(undefined, profiles, false)).toBe(SYSTEM_DEFAULT_SHELL);
    expect(shellSelectValue("/usr/bin/fish", profiles, false)).toBe("/usr/bin/fish");
    expect(shellSelectValue("/opt/custom/nu", profiles, false)).toBe(CUSTOM_SHELL);
    expect(shellSelectValue(undefined, profiles, true)).toBe(CUSTOM_SHELL);
    expect(isCustomShellValue("/opt/custom/nu", profiles)).toBe(true);
    expect(isCustomShellValue("/usr/bin/fish", profiles)).toBe(false);

    expect(shellRowDescription(undefined, profiles, false)).toBe("Uses zsh (/usr/bin/zsh)");
    expect(shellRowDescription("/usr/bin/fish", profiles, false)).toBe("/usr/bin/fish");
    expect(shellRowDescription("/opt/custom/nu", profiles, false)).toBe(
      "Enter a shell name on PATH or a full executable path.",
    );
    expect(shellPlaceholder(profiles)).toBe("/usr/bin/zsh");

    // Windows path matching ignores letter casing without mutating saved config.
    const winProfiles: TerminalProfile[] = [
      {
        id: "pwsh",
        label: "PowerShell",
        shell: "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
        isDefault: true,
      },
    ];
    expect(shellSelectValue("c:\\program files\\powershell\\7\\pwsh.exe", winProfiles, false)).toBe(
      "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
    );

    // Localized copy updates immediately when switching UI locale.
    setLocale("ru");
    expect(shellSelectOptions(profiles)[0]?.label).toBe("Системная");
    expect(shellSelectOptions(profiles).at(-1)?.label).toBe("Свой путь");
    expect(shellRowDescription(undefined, profiles, false)).toBe("Используется zsh (/usr/bin/zsh)");

    // Fallback with empty profiles still offers System default and Custom path.
    expect(shellSelectOptions([]).map((option) => option.value)).toEqual([
      SYSTEM_DEFAULT_SHELL,
      CUSTOM_SHELL,
    ]);
    expect(shellPlaceholder([])).toBe("/bin/zsh");
  });
});
