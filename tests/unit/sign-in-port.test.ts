import { expect, test } from "bun:test";
import { callbackPort } from "../../ui/src/lib/computers/sign-in-port";

test("a sign-in names the port to open on this computer", () => {
  const redirect = encodeURIComponent("http://127.0.0.1:47823/oauth/callback");
  expect(callbackPort(`https://id.example/authorize?redirect_uri=${redirect}`)).toBe(47823);
  expect(callbackPort("https://id.example/device")).toBeUndefined();
});
