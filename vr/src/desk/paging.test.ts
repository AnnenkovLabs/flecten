import { expect, test } from "bun:test";
import { paginate } from "./paging";

test("27 chats, twenty at a time, five a page", () => {
  expect(paginate(20, 5, 0, true)).toMatchObject({ start: 0, fetch: false, label: "1 / 4+" });
  // The fifth page is not loaded yet: it asks for the next twenty.
  expect(paginate(20, 5, 4, true)).toMatchObject({ page: 4, start: 20, fetch: true, next: true });
  expect(paginate(27, 5, 5)).toMatchObject({ page: 5, next: false, fetch: false, label: "6 / 6" });
  // A list that became shorter keeps a page that exists.
  expect(paginate(3, 6, 4)).toMatchObject({ page: 0, previous: false, next: false, single: true });
});
