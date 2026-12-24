import type { LinesThread } from "../../shared/lines";
import { localDate } from "../util/local-time";
import { iso } from "./files";
import type { Line } from "./line";
import { inScope } from "./tasks";

export async function handOff(line: Line, thread: LinesThread, to: string, note: string) {
  const { home, book } = line;
  const target = home.find(to);
  const next = target.book;
  const { id } = thread;
  if (target === line) throw new Error("Choose another line.");
  if (next.threads.some((t) => t.id === id))
    throw new Error("The receiving line already has this thread.");
  const tasks = book.tasks.filter(
    (t) =>
      t.threadId === id ||
      (thread.task?.project === t.project && thread.task.sessionId === t.sessionId),
  );
  for (const { project } of [...tasks, ...(thread.task ? [thread.task] : [])])
    if (!inScope(next, project)) throw new Error(`${next.line.name} does not work in ${project}.`);
  const history = book.journal
    .flatMap((entry) => {
      const says = entry.says.filter((s) => s.args.threads.includes(id));
      const person =
        entry.origin &&
        entry.text &&
        (says.length ||
          entry.threadId === id ||
          (thread.source.kind === "message" && thread.source.ref === entry.id));
      return [
        ...(person ? [`Person: ${entry.text}`] : []),
        ...says.map((s) => `${book.line.name}: ${s.args.text}`),
      ];
    })
    .slice(-10);
  const source = book.line.name;
  thread.notes = [thread.notes, `Handed over by ${source} on ${localDate()}: ${note}`]
    .filter(Boolean)
    .join("\n")
    .slice(-6000);
  thread.updatedAt = iso();
  thread.handedFrom = source;
  book.threads.splice(book.threads.indexOf(thread), 1);
  next.threads.push(thread);
  if (book.channels.requested.includes(id)) {
    book.channels.requested = book.channels.requested.filter((key) => key !== id);
    next.channels.requested.push(id);
  }
  book.tasks = book.tasks.filter((t) => !tasks.includes(t));
  for (const task of tasks) {
    task.threadId = id;
    next.tasks.push(task);
    home.inbox.transfer(task.sessionId, to);
  }
  const entry = book.entry({
    kind: "thread",
    act: "thread.handed",
    note: next.line.name,
    source: thread.title,
    threadId: id,
    reason: `Handed over to ${next.line.name}`,
    decision: "silent",
  });
  await Promise.all([
    book.save("threads", "tasks", "channels", "journal"),
    next.save("threads", "tasks", "channels"),
  ]);
  home.background(
    target.event({
      kind: "thread",
      threadId: id,
      source,
      trust: "peer",
      reason: "handed over",
      dedupeKey: entry.id,
      body: [note, ...history].join("\n\n"),
    }),
  );
}
