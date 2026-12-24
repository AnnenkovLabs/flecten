import { expect, test } from "bun:test";
import { resumable, type SocketLike } from "./socket";

test("a reconnect resumes from the cursor and delivers nothing twice", async () => {
  const sockets: Array<SocketLike & { after: string | null; sent: string[] }> = [];
  const got: unknown[] = [];
  let gaps = 0;
  const link = resumable(
    {
      create(after) {
        const socket = {
          after,
          sent: [] as string[],
          onclose: null,
          onmessage: null,
          send: (data: string) => socket.sent.push(data),
          close() {},
        } as SocketLike & {
          after: string | null;
          sent: string[];
        };
        sockets.push(socket);
        return socket;
      },
      delay: () => 0,
    },
    { message: (message) => got.push(message.type), state: () => {}, gap: () => gaps++ },
  );
  const feed = (index: number, message: object, cursor?: number) =>
    sockets[index]!.onmessage!({ data: JSON.stringify({ cursor, message }) });

  link.send({ type: "status" });
  feed(0, { type: "stream.hello", epoch: "e", cursor: 4, resumed: false });
  expect(sockets[0]!.sent).toHaveLength(1);
  feed(0, { type: "a" }, 5);
  feed(0, { type: "b" }, 6);
  sockets[0]!.onclose!(undefined as never);
  await Bun.sleep(5);
  expect(sockets[1]!.after).toBe("e-6");
  feed(1, { type: "stream.hello", epoch: "e", cursor: 8, resumed: true });
  feed(1, { type: "b" }, 6);
  feed(1, { type: "c" }, 7);
  expect(got).toEqual(["a", "b", "c"]);
  expect(gaps).toBe(0);

  sockets[1]!.onclose!(undefined as never);
  await Bun.sleep(5);
  feed(2, { type: "stream.hello", epoch: "f", cursor: 2, resumed: false });
  feed(2, { type: "d" }, 3);
  expect(gaps).toBe(1);
  expect(got).toEqual(["a", "b", "c", "d"]);
  link.close();
});
