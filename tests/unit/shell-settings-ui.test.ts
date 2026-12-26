import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import type { TerminalProfile } from "../../shared/terminal";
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
