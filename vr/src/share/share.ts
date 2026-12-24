import "@fontsource/nunito/600.css";
import "@fontsource/nunito/800.css";
import { daemonTransport } from "../client/daemon";
import { language, t } from "../text";
import { createSharer, type Hint } from "./sharer";

const at = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const title = at("title");
const note = at("note");
const form = at<HTMLFormElement>("pair");
const code = at<HTMLInputElement>("code");
const connect = at<HTMLButtonElement>("connect");
const share = at<HTMLButtonElement>("share");
const hints = at<HTMLFieldSetElement>("hints");
const preview = at<HTMLVideoElement>("preview");
const transport = daemonTransport();

document.documentElement.lang = language();
title.textContent = t("Share a window with your headset");
document.title = title.textContent;
code.placeholder = t("Type the pairing code from Flecten settings");
code.setAttribute("aria-label", code.placeholder);
connect.textContent = t("Connect");
at("sharp").textContent = t("Sharp text");
at("smooth").textContent = t("Smooth video");

function ready(): void {
  let live = false;
  let capture: MediaStream | undefined;
  const sharer = createSharer((state) => {
    if (!live) return;
    note.textContent = t(
      state === "live"
        ? "Sharing. Look at the framed screen in VR."
        : state === "unreachable"
          ? "This headset and your computer are not on the same network."
          : "Waiting for the headset.",
    );
  });
  const hint = (): Hint =>
    hints.querySelector<HTMLInputElement>("input:checked")?.value === "motion"
      ? "motion"
      : "detail";
  const stop = (): void => {
    if (!live) return;
    live = false;
    sharer.stop();
    preview.srcObject = null;
    preview.hidden = true;
    share.textContent = t("Share");
    note.textContent = t("Sharing stopped.");
  };
  share.hidden = hints.hidden = false;
  share.textContent = t("Share");
  note.textContent = "";
  hints.addEventListener("change", () => sharer.setHint(hint()));
  share.addEventListener("click", async () => {
    if (live) return stop();
    try {
      capture = await navigator.mediaDevices.getDisplayMedia({
        video: { width: { ideal: 1920 }, height: { ideal: 1080 }, frameRate: { ideal: 60 } },
        audio: true,
      });
    } catch {
      // The person closed the picker.
      return;
    }
    live = true;
    preview.srcObject = capture;
    preview.hidden = false;
    share.textContent = t("Stop sharing");
    capture.getVideoTracks()[0]?.addEventListener("ended", stop);
    sharer.share(capture, hint());
  });
}

async function start(): Promise<void> {
  const address = new URL(location.href);
  const fragment = new URLSearchParams(address.hash.slice(1)).get("code");
  if (fragment) {
    address.hash = "";
    history.replaceState(history.state, "", address);
    // A browser that is already paired would only add itself to the device list again.
    if (!(await transport.paired())) await transport.pair(fragment).catch(() => {});
  }
  if (await transport.paired()) return ready();
  form.hidden = false;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      await transport.pair(code.value);
      form.hidden = true;
      ready();
    } catch {
      note.textContent = t("That code did not work.");
    }
  });
}

start().catch(() => (note.textContent = t("Could not connect to your computer.")));
