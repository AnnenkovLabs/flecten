import { z } from "zod";
import { fileTypeFromPath } from "../../../../shared/file-preview";
import { REMOTE_UPLOAD_MAX_BYTES } from "../../../../shared/remote";
import type { Delivery, DesktopBridge, PickedFile } from "../desktop";
import { workspaceMediaUrl } from "../ide/media-url";
import { RemoteError, request } from "./api";
import { remote } from "./state.svelte";

const uploads = new Map<string, PickedFile>();
// Uploads land in the protected `.flecten` folder, so their previews come from the bytes this page sent.
const blobs = new Map<string, Blob>();

async function upload(file: Blob, name: string, id: string) {
  const response = await request(
    `/api/workspaces/${encodeURIComponent(id)}/uploads`,
    {
      method: "POST",
      headers: {
        "Content-Type": file.type || "application/octet-stream",
        "X-File-Name": encodeURIComponent(name),
      },
      body: file,
    },
    // A slow link gets the time the size needs, at 32 KB a second.
    30000 + file.size / 32,
  );
  const { path } = z.object({ path: z.string() }).parse(await response.json());
  const picked = { path, name, size: file.size, kind: fileTypeFromPath(name)?.kind ?? "file" };
  uploads.set(path, picked);
  blobs.set(path, file);
  return picked;
}

/** One file that cannot be sent never costs the others. */
async function deliver(
  files: readonly { blob: Blob; name: string }[],
  id: string,
): Promise<Delivery> {
  const delivery: Delivery = { files: [], failed: [] };
  const results = await Promise.allSettled(
    files.map(({ blob, name }) =>
      blob.size > REMOTE_UPLOAD_MAX_BYTES ? Promise.resolve(null) : upload(blob, name, id),
    ),
  );
  for (const [index, result] of results.entries()) {
    const name = files[index]?.name ?? "";
    if (result.status === "fulfilled") {
      if (result.value) delivery.files.push(result.value);
      else delivery.failed.push({ name, reason: "too-large" });
    } else if (result.reason instanceof RemoteError)
      delivery.failed.push({ name, reason: "refused", detail: `HTTP ${result.reason.status}` });
    else delivery.failed.push({ name, reason: "unreachable" });
  }
  return delivery;
}

export function uploadFiles(files: readonly File[], id = remote.workspace) {
  return deliver(
    files.map((file) => ({ blob: file, name: file.name })),
    id,
  );
}

export const attachments: DesktopBridge = {
  async pickAttachments() {
    const id = remote.workspace;
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    input.hidden = true;
    document.body.append(input);
    const files = await new Promise<File[]>((resolve) => {
      input.onchange = () => resolve(Array.from(input.files ?? []));
      input.oncancel = () => resolve([]);
      input.click();
    });
    input.remove();
    return uploadFiles(files, id);
  },
  async pasteImage() {
    const id = remote.workspace;
    for (const item of await navigator.clipboard.read()) {
      const type = item.types.find((value) => value.split("/")[0] === "image");
      if (type)
        return deliver(
          [{ blob: await item.getType(type), name: `clipboard.${type.split("/")[1]}` }],
          id,
        );
    }
    return { files: [], failed: [] };
  },
  async saveEditedImage(dataUrl, baseName = "image") {
    const id = remote.workspace;
    const image = new Image();
    image.src = dataUrl;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    canvas.getContext("2d")?.drawImage(image, 0, 0);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    return deliver(blob ? [{ blob, name: `${baseName}.png` }] : [], id);
  },
  async readImage(path) {
    const blob = blobs.get(path) ?? (await (await request(workspaceMediaUrl(path))).blob());
    const dataUrl = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result));
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(blob);
    });
    return { dataUrl, mime: blob.type, size: blob.size };
  },
  async describePaths(paths) {
    return { files: paths.flatMap((path) => uploads.get(path) ?? []), failed: [] };
  },
};
