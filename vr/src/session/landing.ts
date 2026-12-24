import { t } from "../text";

/** The flat page before the headset takes over: one line, one button. */
export function createLanding(enter: (stream: MediaStream | undefined) => Promise<void>): {
  ready(): Promise<void>;
  failed(error: Error): void;
  show(on: boolean): void;
} {
  const landing = document.querySelector<HTMLElement>("#landing")!;
  const line = document.querySelector<HTMLElement>("#line")!;
  const button = document.querySelector<HTMLButtonElement>("#enter")!;
  let stream: MediaStream | undefined;
  line.textContent = t("Loading the room.");
  button.textContent = t("Enter VR");

  button.addEventListener("click", async () => {
    button.disabled = true;
    // Without a microphone the keyboard still works.
    stream ??= await navigator.mediaDevices
      ?.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
      })
      .catch(() => undefined);
    try {
      await enter(stream);
    } catch (error) {
      // The microphone question can use up the tap that a session needs, so the next tap goes straight in.
      line.textContent =
        (error as Error).name === "SecurityError"
          ? t("The microphone is ready. Press the button again.")
          : t("VR did not start: {error}", { error: (error as Error).message });
    }
    button.disabled = false;
  });

  return {
    async ready() {
      const supported = (await navigator.xr?.isSessionSupported("immersive-vr")) ?? false;
      button.disabled = !supported;
      button.hidden = !supported;
      line.textContent = t(
        supported ? "Your table is ready." : "Open this page in the browser of your Quest headset.",
      );
    },
    failed: (error) =>
      (line.textContent = t("The room did not load: {error}", { error: error.message })),
    show: (on) => (landing.hidden = !on),
  };
}
