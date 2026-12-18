import type { FitLayout, Rect } from "./geometry";
import type { ImageViewerState } from "./state.svelte";

export interface ViewerShortcutHost {
  viewer: ImageViewerState;
  stageRect: Rect;
  layout: FitLayout;
  loading: boolean;
  hasError: boolean;
  imageCount: number;
  isModifier: (event: KeyboardEvent) => boolean;
  onStepImage: (delta: -1 | 1) => void;
  onCopy: () => void;
  onDownload: () => void;
  onClose: () => void;
}

/** Handles all lightbox keyboard shortcuts using physical event.code where layout-independent. */
export function handleViewerKeydown(event: KeyboardEvent, host: ViewerShortcutHost): void {
  if (event.isComposing || event.keyCode === 229) return;
  const { viewer, stageRect, layout } = host;
  const ready = !host.loading && !host.hasError;

  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    if (viewer.loupeLocked) viewer.toggleLoupeLock();
    else host.onClose();
    return;
  }
  if (host.isModifier(event)) {
    if (!ready) return;
    if (event.code === "KeyC") {
      event.preventDefault();
      host.onCopy();
    } else if (event.code === "KeyS") {
      event.preventDefault();
      host.onDownload();
    }
    return;
  }
  if (event.key === "ArrowLeft" && host.imageCount > 1) {
    event.preventDefault();
    host.onStepImage(-1);
  } else if (event.key === "ArrowRight" && host.imageCount > 1) {
    event.preventDefault();
    host.onStepImage(1);
  } else if (event.key === "+" || event.key === "=") {
    event.preventDefault();
    if (viewer.loupeActive) viewer.stepLoupeZoom(1.2);
    else viewer.setZoomCentered(viewer.zoom * 1.25, stageRect, layout, true);
  } else if (event.key === "-") {
    event.preventDefault();
    if (viewer.loupeActive) viewer.stepLoupeZoom(1 / 1.2);
    else viewer.setZoomCentered(viewer.zoom / 1.25, stageRect, layout, true);
  } else if (event.code === "Digit0") {
    event.preventDefault();
    viewer.resetView(true);
  } else if (!ready) {
    return;
  } else if (event.code === "Digit1") {
    event.preventDefault();
    viewer.setActualSize(stageRect, layout);
  } else if (event.code === "KeyL") {
    event.preventDefault();
    viewer.toggleLoupeLock();
  } else if (event.code === "KeyS") {
    event.preventDefault();
    viewer.toggleLoupeShape();
  } else if (event.code === "KeyP") {
    event.preventDefault();
    viewer.interacted = true;
    viewer.crispPixels = !viewer.crispPixels;
  } else if (event.code === "KeyR") {
    event.preventDefault();
    viewer.rotate(event.shiftKey ? -90 : 90);
  } else if (event.code === "KeyH") {
    event.preventDefault();
    viewer.toggleFlipX();
  } else if (event.code === "KeyV") {
    event.preventDefault();
    viewer.toggleFlipY();
  } else if (event.code === "KeyB") {
    event.preventDefault();
    viewer.interacted = true;
    viewer.checkerboard = !viewer.checkerboard;
  } else if (event.code === "BracketRight") {
    event.preventDefault();
    viewer.stepLoupeSize(24);
  } else if (event.code === "BracketLeft") {
    event.preventDefault();
    viewer.stepLoupeSize(-24);
  }
}
