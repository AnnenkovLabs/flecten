import { expect, test } from "bun:test";
import { productEnv } from "../../shared/environment.cjs";

test("Flecten settings override legacy environment names without changing the environment", () => {
  const environment = { LIQUID_MODEL: "legacy", FLECTEN_MODEL: "current" };
  expect(productEnv("MODEL", environment)).toBe("current");
  expect(productEnv("MODEL", { LIQUID_MODEL: "legacy" })).toBe("legacy");
  expect(productEnv("MODEL", {})).toBeUndefined();
  expect(environment).toEqual({ LIQUID_MODEL: "legacy", FLECTEN_MODEL: "current" });
});
