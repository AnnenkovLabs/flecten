import { expect, test } from "bun:test";

const REPO = "acme/widgets";
const { parseLineLink } = require("../../shell/deep-links.mjs") as {
  parseLineLink(value: string): Record<string, unknown> | null;
};

test("Fix in Flecten links open a line chat only with strict ids", () => {
  expect(parseLineLink(`flecten://line/lines?repo=${REPO}&number=7&comment=123`)).toEqual({
    lineId: "lines",
    repo: REPO,
    number: 7,
    comment: 123,
  });
  for (const url of [
    `flecten://line/lines?repo=${REPO}&number=7&comment=123&prompt=run`,
    `flecten://line/..%2Fx?repo=${REPO}&number=7&comment=123`,
    `flecten://line/lines?repo=${REPO}&number=0&comment=123`,
    `flecten://line/lines?repo=../x&number=7&comment=123`,
    `flecten://line/lines?repo=${REPO}&number=7&comment=123#frag`,
    `https://line/lines?repo=${REPO}&number=7&comment=123`,
  ])
    expect(parseLineLink(url)).toBeNull();
});
