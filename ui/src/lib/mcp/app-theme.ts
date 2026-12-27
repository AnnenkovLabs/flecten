import type { AppBridge } from "@modelcontextprotocol/ext-apps/app-bridge";
import { i18n } from "../i18n.svelte";
import { phone } from "../phone.svelte";
import type { DisplayMode } from "./app-host";

type HostContext = NonNullable<
  NonNullable<ConstructorParameters<typeof AppBridge>[3]>["hostContext"]
>;
type Styles = NonNullable<NonNullable<HostContext["styles"]>["variables"]>;

/** Every style variable of the MCP Apps specification, from our tokens. */
export function hostStyles(): Styles {
  const root = getComputedStyle(document.documentElement);
  const token = (name: string) => root.getPropertyValue(`--${name}`).trim();
  const mix = (name: string, amount: number, base = "transparent") =>
    `color-mix(in srgb, ${token(name)} ${amount}%, ${base})`;
  const round = Number(token("round") || 1);
  const radius = (px: number) => `${px * round}px`;
  const size = (px: number) => `${px}px`;
  const tinted = (kind: "info" | "danger" | "success" | "warning", color: string) => ({
    [`--color-background-${kind}`]: mix(color, 14),
    [`--color-text-${kind}`]: token(color),
    [`--color-border-${kind}`]: mix(color, 40),
    [`--color-ring-${kind}`]: token(color),
  });
  return {
    "--color-background-primary": token("bg"),
    "--color-background-secondary": token("surface"),
    "--color-background-tertiary": token("raised"),
    "--color-background-inverse": token("text"),
    "--color-background-ghost": "transparent",
    "--color-background-disabled": mix("raised", 50),
    "--color-text-primary": token("text"),
    "--color-text-secondary": token("text-2"),
    "--color-text-tertiary": token("muted"),
    "--color-text-inverse": token("bg"),
    "--color-text-ghost": token("muted"),
    "--color-text-disabled": mix("muted", 60),
    "--color-border-primary": token("line-strong"),
    "--color-border-secondary": token("line"),
    "--color-border-tertiary": token("line"),
    "--color-border-inverse": token("text"),
    "--color-border-ghost": "transparent",
    "--color-border-disabled": token("line"),
    "--color-ring-primary": token("primary"),
    "--color-ring-secondary": token("line-strong"),
    "--color-ring-inverse": token("bg"),
    ...tinted("info", "primary"),
    ...tinted("danger", "error"),
    ...tinted("success", "success"),
    ...tinted("warning", "warning"),
    "--font-sans": token("font"),
    "--font-mono": token("mono"),
    "--font-weight-normal": "400",
    "--font-weight-medium": "500",
    "--font-weight-semibold": "600",
    "--font-weight-bold": "700",
    "--font-text-xs-size": size(11.5),
    "--font-text-sm-size": size(12.5),
    "--font-text-md-size": size(14),
    "--font-text-lg-size": size(16),
    "--font-heading-xs-size": size(12.5),
    "--font-heading-sm-size": size(14),
    "--font-heading-md-size": size(16),
    "--font-heading-lg-size": size(18),
    "--font-heading-xl-size": size(21),
    "--font-heading-2xl-size": size(24),
    "--font-heading-3xl-size": size(30),
    "--font-text-xs-line-height": "1.45",
    "--font-text-sm-line-height": "1.5",
    "--font-text-md-line-height": "1.55",
    "--font-text-lg-line-height": "1.55",
    "--font-heading-xs-line-height": "1.35",
    "--font-heading-sm-line-height": "1.35",
    "--font-heading-md-line-height": "1.3",
    "--font-heading-lg-line-height": "1.3",
    "--font-heading-xl-line-height": "1.25",
    "--font-heading-2xl-line-height": "1.2",
    "--font-heading-3xl-line-height": "1.15",
    "--border-radius-xs": radius(4),
    "--border-radius-sm": radius(6),
    "--border-radius-md": radius(8),
    "--border-radius-lg": radius(10),
    "--border-radius-xl": radius(12),
    "--border-radius-full": "999px",
    "--border-width-regular": "1px",
    "--shadow-hairline": `0 0 0 1px ${token("line")}`,
    "--shadow-sm": "0 1px 2px rgba(0, 0, 0, 0.3)",
    "--shadow-md": "0 4px 12px rgba(0, 0, 0, 0.3)",
    "--shadow-lg": "0 10px 28px rgba(0, 0, 0, 0.36)",
  } as Styles;
}

/** Calls `changed` when the theme or a color of it changes: all of them live on the root element. */
export function watchTheme(changed: () => void): () => void {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true });
  return () => observer.disconnect();
}

/** What a widget knows about where it stands. */
export function hostContext(at: {
  styles: Styles;
  fonts: string;
  mode: DisplayMode;
  size: { width: number; height?: number; maxHeight?: number };
  tool: { name: string; title: string };
  viewState: Record<string, unknown> | null;
}): HostContext {
  return {
    // Custom palettes may be light; widgets that pick their look by name must hear it.
    theme: getComputedStyle(document.documentElement).colorScheme === "light" ? "light" : "dark",
    styles: { variables: at.styles, css: { fonts: at.fonts } },
    locale: i18n.locale,
    timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    platform: phone.current ? "mobile" : "desktop",
    userAgent: "flecten",
    displayMode: at.mode,
    availableDisplayModes: ["inline", "fullscreen"],
    containerDimensions: at.size as NonNullable<HostContext["containerDimensions"]>,
    toolInfo: { tool: { ...at.tool, inputSchema: { type: "object" } } },
    viewState: at.viewState,
  };
}
