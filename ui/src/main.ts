import { mount } from "svelte";
import App from "./App.svelte";
import BrowserRoot from "./components/remote/BrowserRoot.svelte";
import "./app.css";
import "./controls.css";
import "./custom-controls.css";
import "./tags.css";
import "./themes/minimalism.css";
import "./themes/minimalism-shell.css";
import "./themes/minimalism-thread.css";
import "./themes/minimalism-activity.css";
import "./themes/minimalism-surfaces.css";
import "./themes/obsidian-prism.css";
import "./themes/flexure.css";
import "./themes/flexure-shell.css";
import "./themes/flexure-sidebar.css";
import "./themes/flexure-thread.css";
import "./themes/flexure-composer.css";
import "./themes/flexure-models.css";
import "./themes/flexure-docks.css";
import "./themes/flexure-controls.css";
import "./themes/flexure-places.css";
import "./themes/simple.css";
import "./themes/transition.css";
import "./phone.css";
import { initializeAppearance } from "./lib/appearance.svelte";
import { initializeDesktop } from "./lib/desktop";
import { installFocusNavigation } from "./lib/focus-navigation";
import { ensureLocale, i18n, initializeLocale, t } from "./lib/i18n.svelte";
import { initializeInterfaceScale } from "./lib/interface-scale.svelte";
import { installLinkMarks } from "./lib/link-tags/marks";
import { browserBridge, installBrowser } from "./lib/remote/bridge";
import { uploadFiles } from "./lib/remote/files";
import { browser } from "./lib/remote/state.svelte";
import { installErrorTelemetry } from "./lib/telemetry";
import { initializeTheme } from "./lib/theme.svelte";
import { toast } from "./lib/toast.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("app root missing");

if (browser) installBrowser();
initializeDesktop(t, browser ? { ...browserBridge, uploadFiles } : undefined, (text) =>
  toast.error(text),
);
const Root = browser ? BrowserRoot : App;
const releaseLocale = initializeLocale();
const releaseTheme = initializeTheme();
installLinkMarks();
const releaseInterfaceScale = initializeInterfaceScale();
const releaseAppearance = initializeAppearance();
const releaseFocusNavigation = installFocusNavigation(document);
const releaseTelemetryErrors = installErrorTelemetry();
if (import.meta.hot)
  import.meta.hot.dispose(() => {
    releaseLocale();
    releaseTheme();
    releaseInterfaceScale();
    releaseAppearance();
    releaseFocusNavigation();
    releaseTelemetryErrors();
  });
if (i18n.locale === "en") mount(Root, { target });
else void ensureLocale(i18n.locale).finally(() => mount(Root, { target }));
