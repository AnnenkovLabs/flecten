import { describe, expect, test } from "bun:test";
import { toolAction } from "../../ui/src/lib/agent";
import { lineNumbers, parseFileReference, splitPath } from "../../ui/src/lib/file-text";

describe("file viewer", () => {
  test("numbers every line once, with or without a final break", () => {
    expect(lineNumbers("a\nb\n")).toBe("1\n2");
    expect(lineNumbers("a\nb")).toBe("1\n2");
    expect(lineNumbers("")).toBe("1");
  });

  test("keeps the file name whole when the folder is cut", () => {
    expect(splitPath(".flecten/sessions/s1/logs/bash-1.log")).toEqual({
      dir: ".flecten/sessions/s1/logs/",
      name: "bash-1.log",
    });
    expect(splitPath("README.md")).toEqual({ dir: "", name: "README.md" });
  });

  test("file tools offer their file and a read lands on its offset", () => {
    const read = toolAction(
      { id: "c1", name: "read", args: { path: "src/a.ts", offset: 120 } },
      { ok: true, output: "x" },
    );
    expect(read.detail?.file).toBe("src/a.ts");
    expect(read.detail?.line).toBe(120);

    const bash = toolAction(
      { id: "c2", name: "bash", args: { command: "ls" } },
      { ok: true, output: "x", fullOutputPath: "/p/.flecten/sessions/s/logs/bash.log" },
    );
    expect(bash.detail?.file).toBeUndefined();
    expect(bash.detail?.fullOutputPath).toBe("/p/.flecten/sessions/s/logs/bash.log");
  });

  test("parses file citations with line numbers, ranges, and anchors without breaking Windows paths", () => {
    expect(parseFileReference("yandex/README.md:50-55")).toEqual({
      path: "yandex/README.md",
      line: 50,
    });
    expect(parseFileReference("impl/requests/port.md:9,17")).toEqual({
      path: "impl/requests/port.md",
      line: 9,
    });
    expect(parseFileReference("src/app.ts:42:8")).toEqual({
      path: "src/app.ts",
      line: 42,
    });
    expect(parseFileReference("src/app.ts#L120-L140")).toEqual({
      path: "src/app.ts",
      line: 120,
    });
    expect(parseFileReference("docs/my%20file.md:7")).toEqual({
      path: "docs/my file.md",
      line: 7,
    });
    expect(parseFileReference("C:/work/file.ts:15")).toEqual({
      path: "C:/work/file.ts",
      line: 15,
    });
    expect(parseFileReference("C:/work/file.ts")).toEqual({
      path: "C:/work/file.ts",
    });
  });
});
