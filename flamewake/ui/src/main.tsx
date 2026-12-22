import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./app.css";
import "./phone.css";
import { App } from "./App";
import { burnImages } from "./burn";
import { patch } from "./core";

async function start() {
  // The scripted evening is for developing the page in a browser tab of its own; inside Flecten, and in the real build, there is no demo.
  if (__DEMO__ && window.parent === window) await import("./demo");
  if (__DEMO__) (window as unknown as Record<string, unknown>).__fw = { patch };
  const b = burnImages();
  document.documentElement.style.setProperty("--burn-mask", b.mask);
  document.documentElement.style.setProperty("--burn-edge", b.edge);
  createRoot(document.getElementById("root")!).render(<StrictMode><App /></StrictMode>);
}
void start();
