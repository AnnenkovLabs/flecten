import { z } from "zod";
import { frameSize } from "../frame";
import { cancellable, each, imageOf, poll, postJson, readJson, send } from "../http";
import { type ImageAdapter, type ImageContext, ImageError } from "../types";
import { comfyGraph } from "./comfyui-graph";

const uploadSchema = z.looseObject({ name: z.string(), subfolder: z.string().optional() });
const jobSchema = z.looseObject({ prompt_id: z.string() });
const pictureSchema = z.looseObject({
  filename: z.string(),
  subfolder: z.string(),
  type: z.string(),
});
const historySchema = z.record(
  z.string(),
  z.looseObject({
    status: z.looseObject({ status_str: z.string() }).optional(),
    outputs: z
      .record(z.string(), z.looseObject({ images: z.array(pictureSchema).optional() }))
      .optional(),
  }),
);
const socketSchema = z.discriminatedUnion("type", [
  z.looseObject({ type: z.literal("execution_start") }),
  z.looseObject({
    type: z.literal("progress"),
    data: z.looseObject({ value: z.number(), max: z.number().positive() }),
  }),
]);

function watchSocket(url: URL, context: ImageContext, index: number): WebSocket | undefined {
  let socket: WebSocket;
  try {
    socket = new WebSocket(url);
  } catch {
    return;
  }
  socket.binaryType = "arraybuffer";
  socket.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
    if (data instanceof ArrayBuffer) {
      if (data.byteLength > 8 && new DataView(data).getUint32(0) === 1)
        context.report({ index, stage: "drawing", preview: Buffer.from(data, 8) });
      return;
    }
    if (typeof data !== "string") return;
    let value: unknown;
    try {
      value = JSON.parse(data);
    } catch {
      return;
    }
    const event = socketSchema.safeParse(value);
    if (!event.success) return;
    if (event.data.type === "execution_start") context.report({ index, stage: "drawing" });
    else {
      const { value, max } = event.data.data;
      context.report({ index, stage: "drawing", progress: Math.max(0, Math.min(1, value / max)) });
    }
  });
  return socket;
}

function waitForSocket(socket: WebSocket, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const finish = () => {
      clearTimeout(timer);
      socket.removeEventListener("open", finish);
      socket.removeEventListener("error", finish);
      socket.removeEventListener("close", finish);
      signal.removeEventListener("abort", finish);
      resolve();
    };
    const timer = setTimeout(finish, 1_500);
    socket.addEventListener("open", finish);
    socket.addEventListener("error", finish);
    socket.addEventListener("close", finish);
    signal.addEventListener("abort", finish, { once: true });
  });
}

export const comfyui: ImageAdapter = async (request, service, context) => {
  if (request.mask) throw new ImageError("invalid", `${service.name} does not accept a mask`);
  if (service.workflow === undefined && request.images.length)
    throw new ImageError("invalid", `${service.name} needs a workflow for input images`);

  const headers = service.headers;
  const images: string[] = [];
  for (const input of request.images) {
    const form = new FormData();
    form.append(
      "image",
      new Blob([new Uint8Array(input.bytes)], { type: input.mediaType }),
      input.name,
    );
    form.append("overwrite", "true");
    const response = await send(context, service, `${service.baseUrl}/upload/image`, {
      method: "POST",
      headers,
      body: form,
    });
    const upload = uploadSchema.safeParse(await readJson(service, response));
    if (!upload.success)
      throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
    const { name, subfolder } = upload.data;
    images.push(subfolder ? `${subfolder}/${name}` : name);
  }

  const size = frameSize(request.aspectRatio, request.resolution);
  const stopHeaders = { "content-type": "application/json", ...headers };

  async function run(index: number) {
    context.signal.throwIfAborted();
    const prompt = comfyGraph({
      ...(service.workflow === undefined ? {} : { workflow: service.workflow }),
      model: request.model,
      prompt: request.prompt,
      ...size,
      seed: crypto.getRandomValues(new Uint32Array(1))[0] ?? 0,
      images,
    });
    const clientId = crypto.randomUUID();
    const socketUrl = new URL("/ws", service.baseUrl);
    socketUrl.protocol = socketUrl.protocol === "https:" ? "wss:" : "ws:";
    socketUrl.searchParams.set("clientId", clientId);
    const socket = watchSocket(socketUrl, context, index);
    try {
      if (socket) await waitForSocket(socket, context.signal);
      context.signal.throwIfAborted();
      const job = jobSchema.safeParse(
        await postJson(context, service, `${service.baseUrl}/prompt`, headers, {
          prompt,
          client_id: clientId,
          ...request.extraBody,
        }),
      );
      if (!job.success)
        throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
      const promptId = job.data.prompt_id;

      return await cancellable(
        context,
        async () => {
          await context.cancel(`${service.baseUrl}/interrupt`, {
            method: "POST",
            headers: stopHeaders,
            body: JSON.stringify({ prompt_id: promptId }),
          });
          await context.cancel(`${service.baseUrl}/queue`, {
            method: "POST",
            headers: stopHeaders,
            body: JSON.stringify({ delete: [promptId] }),
          });
        },
        async () => {
          context.report({ index, stage: "queued" });
          const picture = await poll(
            context,
            service,
            `${service.baseUrl}/history/${encodeURIComponent(promptId)}`,
            headers,
            (value) => {
              const history = historySchema.safeParse(value);
              if (!history.success)
                throw new ImageError("invalid", `${service.name} answered in an unexpected format`);
              const entry = history.data[promptId];
              if (entry?.status?.status_str === "error")
                throw new ImageError("invalid", "ComfyUI could not finish the workflow");
              if (!entry?.outputs) return;
              const pictures = Object.values(entry.outputs).flatMap(
                (output) => output.images ?? [],
              );
              const first = pictures.find(({ type }) => type === "output") ?? pictures[0];
              if (!first) throw new ImageError("empty", `${service.name} returned no picture`);
              return first;
            },
          );
          const { filename, subfolder, type } = picture;
          const query = new URLSearchParams({ filename, subfolder, type });
          const response = await send(context, service, `${service.baseUrl}/view?${query}`, {
            headers,
          });
          return imageOf(Buffer.from(await response.arrayBuffer()));
        },
      );
    } finally {
      socket?.close();
    }
  }

  let queue = Promise.resolve();
  const outcome = await each(context, request.count, (index) => {
    const job = queue.then(() => run(index));
    queue = job.then(
      () => undefined,
      () => undefined,
    );
    return job;
  });
  if (request.quality) outcome.notes.push(`${service.name} ignored quality.`);
  if (request.background) outcome.notes.push(`${service.name} ignored background.`);
  return outcome;
};
