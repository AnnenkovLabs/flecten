import { describe, expect, test } from "bun:test";
import { ComputerErrorCodeSchema } from "../../shared/computers";
import { visibleFolders } from "../../ui/src/lib/computers/folders";
import { splitLink } from "../../ui/src/lib/computers/link";
import { computerErrorText } from "../../ui/src/lib/computers/texts";

describe("computers settings", () => {
  test("a pasted pairing link gives the address and the code", () => {
    expect(splitLink("  https://studio.example/pair#code=ABCD1234 ")).toEqual({
      url: "https://studio.example",
      code: "ABCD1234",
      web: true,
    });
    expect(splitLink("http://192.168.1.20:7420")).toEqual({
      url: "http://192.168.1.20:7420",
      code: "",
      web: true,
    });
    for (const text of ["", "studio.local:7420/pair#code=x", "192.168.1.20"])
      expect(splitLink(text)).toEqual({ url: text, code: "", web: false });
  });

  test("every error code has a text that says what happened", () => {
    for (const code of ComputerErrorCodeSchema.options) {
      expect(computerErrorText(code, "studio", "core detail").length).toBeGreaterThan(20);
    }
    expect(computerErrorText("ssh_install", "studio", "No space left")).toContain("No space left");
    expect(computerErrorText("ssh_missing", "studio", "")).toContain("studio");
    expect(computerErrorText(undefined, "studio", "core detail")).toBe("core detail");
  });

  test("folders put repositories first and filter by any part of the name", () => {
    const folder = (name: string, repository = false) => ({ name, path: `/${name}`, repository });
    const folders = [folder("zeta", true), folder("Notes"), folder("alpha", true), folder("art")];
    const names = (query: string) => visibleFolders(folders, query).map((item) => item.name);
    expect(names("")).toEqual(["alpha", "zeta", "art", "Notes"]);
    expect(names(" OT ")).toEqual(["Notes"]);
    expect(folders[0]?.name).toBe("zeta");
  });
});
