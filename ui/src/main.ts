import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import "./controls.css";
import "./custom-controls.css";
import "@fontsource-variable/inter/wght.css";
import "./themes/minimalism.css";
import "./themes/minimalism-shell.css";
import "./themes/minimalism-thread.css";
import "./themes/minimalism-activity.css";
import "./themes/minimalism-surfaces.css";
import "./themes/obsidian-prism.css";
import { initializeAppearance } from "./lib/appearance.svelte";
import { installFocusNavigation } from "./lib/focus-navigation";
import { ensureLocale, i18n, initializeLocale } from "./lib/i18n.svelte";
import { initializeInterfaceScale } from "./lib/interface-scale.svelte";
import { installErrorTelemetry } from "./lib/telemetry";
import { initializeTheme } from "./lib/theme.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("app root missing");

const releaseLocale = initializeLocale();
const releaseTheme = initializeTheme();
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
if (i18n.locale === "en") mount(App, { target });
else void ensureLocale(i18n.locale).finally(() => mount(App, { target }));
