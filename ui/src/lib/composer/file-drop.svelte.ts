import { chatAt } from "../run/chat-scope";

export interface DropPoint {
  x: number;
  y: number;
}

/** A composer that takes dropped files. `chat` is undefined for the main one. */
export interface FileTaker {
  chat: string | undefined;
  box(): HTMLElement | undefined;
  take(files: File[], at: DropPoint): void;
}

const takers = new Set<FileTaker>();

/** Files held over the window: who gets them and how many there are. */
class FileDrop {
  target = $state.raw<FileTaker>();
  count = $state(0);
}
export const fileDrop = new FileDrop();

/** What lies under the pointer, seen through the veil. */
function under({ x, y }: DropPoint): Element | undefined {
  return document.elementsFromPoint(x, y).find((element) => !element.closest(".drop-veil"));
}

/** The composer on screen that a drop at this point belongs to: its own chat's, else the main one. */
function takerAt(element: Element | undefined): FileTaker | undefined {
  const dialog = [...document.querySelectorAll("dialog:modal")].at(-1);
  const shown = [...takers].filter((taker) => {
    const box = taker.box();
    return box?.checkVisibility() && !box.closest("[inert]") && (!dialog || dialog.contains(box));
  });
  const chat = chatAt(element);
  return (
    shown.find((taker) => taker.chat === chat) ?? shown.find((taker) => !taker.chat) ?? shown[0]
  );
}

const carriesFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;

function clear(): void {
  fileDrop.target = undefined;
  fileDrop.count = 0;
}

function over(event: DragEvent): void {
  if (!event.dataTransfer || !carriesFiles(event)) return;
  const element = under({ x: event.clientX, y: event.clientY });
  // A place with files of its own, such as the list of extensions, answers itself.
  if (element?.closest("[data-file-drop]")) {
    clear();
    return;
  }
  event.preventDefault();
  fileDrop.target = takerAt(element);
  fileDrop.count = [...event.dataTransfer.items].filter((item) => item.kind === "file").length;
  event.dataTransfer.dropEffect = fileDrop.target ? "copy" : "none";
}

function drop(event: DragEvent): void {
  if (!carriesFiles(event)) return;
  const at = { x: event.clientX, y: event.clientY };
  const element = under(at);
  clear();
  if (element?.closest("[data-file-drop]")) return;
  // Also where nothing takes them: the browser would open the file in place of the app.
  event.preventDefault();
  const files = [...(event.dataTransfer?.files ?? [])];
  if (files.length) takerAt(element)?.take(files, at);
}

function leave(event: DragEvent): void {
  if (event.relatedTarget === null) clear();
}

/** Lets a composer take files dropped anywhere in the window, until the returned call. */
export function takeDrops(taker: FileTaker): () => void {
  if (takers.size === 0) {
    window.addEventListener("dragenter", over, true);
    window.addEventListener("dragover", over, true);
    window.addEventListener("dragleave", leave, true);
    window.addEventListener("drop", drop, true);
  }
  takers.add(taker);
  return () => {
    takers.delete(taker);
    if (fileDrop.target === taker) clear();
    if (takers.size > 0) return;
    window.removeEventListener("dragenter", over, true);
    window.removeEventListener("dragover", over, true);
    window.removeEventListener("dragleave", leave, true);
    window.removeEventListener("drop", drop, true);
  };
}
