import { describe, expect, test } from "bun:test";
import { RESTART_DELAYS_MS, RestartPolicy } from "../../src/daemon/restart-policy";

describe("runtime restart policy", () => {
  test("waits longer after each failure in a row, up to the documented 15 seconds", () => {
    expect(RESTART_DELAYS_MS).toEqual([1_000, 2_000, 4_000, 8_000, 15_000]);
  });

  test("runs each planned restart once and refuses when the attempts are used up", async () => {
    const policy = new RestartPolicy([5, 5]);
    let restarts = 0;
    const restart = () => {
      restarts += 1;
    };
    expect(policy.schedule(restart)).toBe(true);
    await Bun.sleep(30);
    expect(policy.schedule(restart)).toBe(true);
    await Bun.sleep(30);
    expect(restarts).toBe(2);
    expect(policy.schedule(restart)).toBe(false);
    await Bun.sleep(30);
    expect(restarts).toBe(2);
  });

  test("a single status cannot reset the budget until the process stays up", async () => {
    let now = 0;
    const policy = new RestartPolicy([5], () => now);
    let restarts = 0;
    expect(policy.schedule(() => undefined)).toBe(true);
    expect(policy.schedule(() => undefined)).toBe(false);
    policy.recovered();
    now = 29_999;
    expect(policy.schedule(() => undefined)).toBe(false);
    policy.recovered();
    now += 30_000;
    expect(
      policy.schedule(() => {
        restarts += 1;
      }),
    ).toBe(true);
    await Bun.sleep(30);
    expect(restarts).toBe(1);
  });

  test("a cancelled restart never runs", async () => {
    const policy = new RestartPolicy([5]);
    let restarts = 0;
    policy.schedule(() => {
      restarts += 1;
    });
    policy.cancel();
    await Bun.sleep(30);
    expect(restarts).toBe(0);
  });
});
