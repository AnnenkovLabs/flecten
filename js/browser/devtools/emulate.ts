import type { CDPSession, Page } from "playwright-core";

const IPHONE =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const PIXEL =
  "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";
const IPAD =
  "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";

const screen = (width: number, height: number, scale = 1, touch = false, userAgent = "") => ({
  width,
  height,
  scale,
  touch,
  userAgent,
});

export const DEVICES = {
  "iphone-se": screen(375, 667, 2, true, IPHONE),
  "iphone-15-pro": screen(393, 852, 3, true, IPHONE),
  "pixel-8": screen(412, 915, 2.625, true, PIXEL),
  ipad: screen(820, 1180, 2, true, IPAD),
  laptop: screen(1366, 768),
  "desktop-1440": screen(1440, 900),
  "desktop-1920": screen(1920, 1080),
} as const;

/** Latency in ms and bytes per second, the values of the Chrome DevTools presets. */
export const NETWORKS = {
  offline: [0, 0, 0],
  "slow-3g": [2_000, 50_000, 50_000],
  "fast-3g": [562.5, 180_000, 84_375],
  "slow-4g": [562.5, 180_000, 84_375],
  none: [0, -1, -1],
} as const;

export interface Emulation {
  device?: keyof typeof DEVICES | undefined;
  width?: number | undefined;
  height?: number | undefined;
  scale?: number | undefined;
  touch?: boolean | undefined;
  cpuSlowdown?: number | undefined;
  network?: keyof typeof NETWORKS | undefined;
  colorScheme?: "light" | "dark" | undefined;
  reducedMotion?: boolean | undefined;
  forcedColors?: boolean | undefined;
  locale?: string | undefined;
  timezone?: string | undefined;
  latitude?: number | undefined;
  longitude?: number | undefined;
  userAgent?: string | undefined;
  reset?: boolean | undefined;
}

interface State {
  settings: Emulation;
  /** What the tab had before the first change. */
  viewport: { width: number; height: number };
  userAgent: string;
}

const byPage = new WeakMap<Page, State>();

export function emulationOf(page: Page): Emulation {
  return byPage.get(page)?.settings ?? {};
}

const SCREEN = ["device", "width", "height", "scale", "touch"] as const;

/** Whether the page shows a screen of its own, which the pane's shape must not undo. */
export function emulatesScreen(page: Page): boolean {
  const settings = emulationOf(page);
  return SCREEN.some((key) => settings[key] !== undefined);
}

async function applyScreen(page: Page, cdp: CDPSession, state: State): Promise<void> {
  const s = state.settings;
  const device = s.device ? DEVICES[s.device] : undefined;
  const width = s.width ?? device?.width ?? state.viewport.width;
  const height = s.height ?? device?.height ?? state.viewport.height;
  const touch = s.touch ?? device?.touch ?? false;
  await page.setViewportSize({ width, height });
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor: s.scale ?? device?.scale ?? 1,
    mobile: touch && width < 1_000,
  });
  await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: touch });
}

async function apply(page: Page, cdp: CDPSession, state: State, changed: Emulation): Promise<void> {
  const s = state.settings;
  if (SCREEN.some((key) => changed[key] !== undefined)) await applyScreen(page, cdp, state);
  if (changed.cpuSlowdown !== undefined)
    await cdp.send("Emulation.setCPUThrottlingRate", { rate: changed.cpuSlowdown });
  if (changed.network) {
    const [latency, down, up] = NETWORKS[changed.network];
    await cdp.send("Network.enable");
    await cdp.send("Network.emulateNetworkConditions", {
      offline: changed.network === "offline",
      latency,
      downloadThroughput: down,
      uploadThroughput: up,
    });
  }
  if (
    changed.colorScheme !== undefined ||
    changed.reducedMotion !== undefined ||
    changed.forcedColors !== undefined
  )
    await page.emulateMedia({
      colorScheme: s.colorScheme ?? null,
      reducedMotion: s.reducedMotion ? "reduce" : null,
      forcedColors: s.forcedColors ? "active" : null,
    });
  if (changed.device || changed.userAgent || changed.locale) {
    const device = s.device ? DEVICES[s.device] : undefined;
    await cdp.send("Emulation.setUserAgentOverride", {
      userAgent: s.userAgent || device?.userAgent || state.userAgent,
      ...(s.locale ? { acceptLanguage: s.locale } : {}),
    });
  }
  if (changed.locale) await cdp.send("Emulation.setLocaleOverride", { locale: changed.locale });
  if (changed.timezone)
    await cdp.send("Emulation.setTimezoneOverride", { timezoneId: changed.timezone });
  if (s.latitude !== undefined && s.longitude !== undefined && changed.latitude !== undefined) {
    await page.context().grantPermissions(["geolocation"]);
    await cdp.send("Emulation.setGeolocationOverride", {
      latitude: s.latitude,
      longitude: s.longitude,
      accuracy: 1,
    });
  }
}

async function reset(page: Page, cdp: CDPSession, state: State): Promise<void> {
  // Ours is cleared first, so that the size Playwright sets is the one that stays.
  await cdp.send("Emulation.clearDeviceMetricsOverride");
  await page.setViewportSize(state.viewport);
  await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: false });
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: 1 });
  await cdp.send("Network.enable");
  await cdp.send("Network.emulateNetworkConditions", {
    offline: false,
    latency: 0,
    downloadThroughput: -1,
    uploadThroughput: -1,
  });
  await page.emulateMedia({ colorScheme: null, reducedMotion: null, forcedColors: null });
  await cdp.send("Emulation.setUserAgentOverride", { userAgent: state.userAgent });
  await cdp.send("Emulation.setLocaleOverride", {});
  await cdp.send("Emulation.setTimezoneOverride", { timezoneId: "" });
  await cdp.send("Emulation.clearGeolocationOverride");
}

function summary(s: Emulation, size: { width: number; height: number }): string {
  const device = s.device ? DEVICES[s.device] : undefined;
  return [
    `viewport ${size.width}x${size.height} @${s.scale ?? device?.scale ?? 1}x`,
    s.device ? `device ${s.device}` : "",
    (s.touch ?? device?.touch) ? "touch" : "",
    s.cpuSlowdown && s.cpuSlowdown > 1 ? `cpu ${s.cpuSlowdown}x slower` : "",
    s.network && s.network !== "none" ? `network ${s.network}` : "",
    s.colorScheme ? `${s.colorScheme} scheme` : "",
    s.reducedMotion ? "reduced motion" : "",
    s.forcedColors ? "forced colors" : "",
    s.locale ? `locale ${s.locale}` : "",
    s.timezone ? `time zone ${s.timezone}` : "",
    s.latitude !== undefined ? `location ${s.latitude}, ${s.longitude}` : "",
    s.userAgent ? "custom user agent" : "",
  ]
    .filter(Boolean)
    .join(", ");
}

/** Elements wider than the screen, the usual fault a narrow viewport shows. */
const OVERFLOW = `(() => {
  const limit = document.documentElement.clientWidth;
  const wide = document.documentElement.scrollWidth;
  if (wide <= limit + 1) return "";
  const names = [];
  for (const element of document.querySelectorAll("body *")) {
    const box = element.getBoundingClientRect();
    const parent = element.parentElement.getBoundingClientRect();
    if (box.right > limit + 1 && parent.right <= limit + 1 && names.length < 3) {
      const id = element.id ? "#" + element.id : "";
      const kind = [...element.classList].slice(0, 2).map((name) => "." + name).join("");
      names.push(element.tagName.toLowerCase() + id + kind + " (" + Math.round(box.width) + "px)");
    }
  }
  return "Horizontal overflow: the page is " + wide + "px wide in " + limit + "px" +
    (names.length ? ", caused by " + names.join(", ") : "") + ".";
})()`;

export async function emulate(page: Page, cdp: CDPSession, change: Emulation): Promise<string> {
  let state = byPage.get(page);
  if (!state) {
    state = {
      settings: {},
      viewport: page.viewportSize() ?? { width: 1280, height: 800 },
      userAgent: (await page.evaluate("navigator.userAgent")) as string,
    };
    byPage.set(page, state);
  }
  const { reset: clear, ...changed } = change;
  if (clear) {
    await reset(page, cdp, state);
    state.settings = {};
  }
  // A new device preset replaces the screen that was set by hand before it.
  if (changed.device) {
    for (const key of ["width", "height", "scale", "touch", "userAgent"] as const)
      delete state.settings[key];
  }
  Object.assign(
    state.settings,
    Object.fromEntries(Object.entries(changed).filter(([, value]) => value !== undefined)),
  );
  await apply(page, cdp, state, changed);
  const overflow = (await page.evaluate(OVERFLOW)) as string;
  return [
    ...(overflow ? [overflow] : []),
    `In effect: ${summary(state.settings, page.viewportSize() ?? state.viewport)}.`,
    "Reload the page if it chooses its layout or content while loading.",
  ].join("\n");
}
