import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { fakeLibrary, sentCommands } from "./browser-library-fake";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

/** Settings, section "Browser", against a faked runtime. */

const SHOTS = join(repoRoot, ".flecten/lab/shots");
const SIZES = [
  { width: 1480, height: 940 },
  { width: 1180, height: 640 },
];

for (const theme of ["dark", "daylight"]) {
  test(`the person manages what the browser keeps, ${theme}`, async () => {
    const problem = environmentProblem();
    test.skip(problem !== undefined, problem ?? "");
    // Some thirty captures, each taken twice.
    test.setTimeout(240_000);
    mkdirSync(SHOTS, { recursive: true });
    const h = await launchApp({ locale: "en" });
    try {
      const { app, page } = h;
      await fakeLibrary(app);
      await page.setViewportSize(SIZES[0] as (typeof SIZES)[number]);
      await page.getByRole("button", { name: "Settings", exact: true }).click();
      const dialog = page.locator("dialog.settings-dialog");
      if (theme === "daylight") {
        await dialog.getByRole("button", { name: "Themes", exact: true }).click();
        const palette = dialog.getByRole("button", { name: "Daylight", exact: true });
        await palette.click();
        await expect(palette).toHaveAttribute("aria-pressed", "true");
      }
      await dialog.getByRole("button", { name: "Browser", exact: true }).click();
      const section = dialog.locator(".browser-library");
      const shot = async (name: string) => {
        for (const size of SIZES) {
          await page.setViewportSize(size);
          // Let resize and color transitions finish before the picture.
          await page.waitForTimeout(250);
          const path = join(SHOTS, `library-${name}-${theme}-${size.width}.png`);
          // The first capture of a hidden window can still be the frame before the last click.
          await hiddenScreenshot(h, path);
          await hiddenScreenshot(h, path);
        }
        await page.setViewportSize(SIZES[0] as (typeof SIZES)[number]);
      };
      const tab = (name: string) => section.getByRole("tab", { name, exact: true }).click();

      await section.getByRole("button", { name: /^GitHub/ }).click();
      await expect(section.getByRole("img", { name: /seconds left/ })).toBeVisible();
      await section.getByRole("button", { name: "Show password" }).click();
      await expect(section.getByText("tq8-Vb!mR2-xKf9")).toBeVisible();
      await shot("passwords");

      await section.getByRole("button", { name: "Copy password" }).click();
      await expect
        .poll(() => app.evaluate(({ clipboard }) => clipboard.readText()))
        .toBe("tq8-Vb!mR2-xKf9");

      // A shown secret is gone once the tab was left.
      await tab("Contacts");
      await expect(section.getByText("Anna Kovalenko")).toBeVisible();
      await shot("contacts");
      await section.getByRole("button", { name: "Add contact" }).click();
      await shot("contact-form");
      await page.keyboard.press("Escape");
      await expect(dialog).toBeVisible();
      await tab("Passwords");
      await section.getByRole("button", { name: /^GitHub/ }).click();
      await expect(section.getByRole("button", { name: "Show password" })).toBeVisible();
      await expect(section.getByText("tq8-Vb!mR2-xKf9")).toBeHidden();

      // Editing, with the generator.
      await section.getByRole("button", { name: "Edit", exact: true }).click();
      await section.getByRole("button", { name: "Generate" }).click();
      await expect(section.getByRole("group", { name: "Password generator" })).toBeVisible();
      await shot("login-form");
      await page.keyboard.press("Escape");
      await expect(section.getByRole("button", { name: "Delete login" })).toBeVisible();

      // A login gets a profile choice once there is a second one.
      await expect(section.getByRole("combobox", { name: "Profile" })).toHaveCount(0);
      await section.getByRole("button", { name: "Add profile" }).click();
      await section.getByLabel("Profile name").fill("main");
      await section.getByRole("button", { name: "Save" }).click();
      await expect(section.getByLabel("Profile name")).toHaveAttribute("aria-invalid", "true");
      await section.getByLabel("Profile name").fill("Work");
      await section.getByRole("button", { name: "Save" }).click();
      await expect(section.getByRole("combobox", { name: "Profile" })).toBeVisible();
      await section.getByRole("button", { name: "Delete Work" }).scrollIntoViewIfNeeded();
      await shot("profiles");

      // At a large interface scale the detail takes the place of the list.
      await page.setViewportSize({ width: 760, height: 700 });
      await section.getByRole("button", { name: "All logins" }).click();
      await expect(section.getByRole("button", { name: /^Google/ })).toBeVisible();
      await section.getByRole("button", { name: /^Google/ }).click();
      await expect(section.getByRole("button", { name: /^GitHub/ })).toBeHidden();
      await hiddenScreenshot(h, join(SHOTS, `library-narrow-${theme}-760.png`));
      await page.setViewportSize(SIZES[0] as (typeof SIZES)[number]);

      await tab("Extensions");
      await expect(section.getByText("uBlock Origin")).toBeVisible();
      await shot("extensions");
      await section.getByRole("button", { name: "Add to Firefox" }).click();
      await expect(section.getByText(/^Not installed in Firefox:/)).toBeVisible();
      await section.getByRole("button", { name: "Try again" }).scrollIntoViewIfNeeded();
      await shot("extension-failed");
      await section.getByLabel("Add an extension").fill("https://store.example/darkreader");
      await section.getByRole("button", { name: "Check" }).click();
      const install = section.getByRole("button", { name: "Install", exact: true });
      await expect(install).toBeDisabled();
      await shot("extension-offer");
      await section.getByRole("radio", { name: /Try the same package/ }).check();
      await install.click();
      await expect
        .poll(async () =>
          (await sentCommands(app)).find(({ action }) => action === "extensions.install"),
        )
        .toMatchObject({ modes: ["browse", "devtools"], other: "adapt" });

      await tab("History");
      await expect(section.getByText("Hacker News")).toBeVisible();
      await section.getByRole("checkbox", { name: "Select Hacker News" }).check({ force: true });
      await shot("history");

      await tab("Privacy");
      await expect(section.getByRole("switch")).toHaveCount(3);
      await shot("privacy");

      // The lock: set it, lock, and open again.
      await tab("Passwords");
      await section.getByRole("button", { name: "Set a password" }).click();
      await section.getByLabel("New password", { exact: true }).fill("open sesame");
      await section.getByLabel("Repeat the new password").fill("open sesame");
      await section.getByRole("button", { name: "Save" }).scrollIntoViewIfNeeded();
      await shot("lock-form");
      await section.getByRole("button", { name: "Save" }).click();
      await section.getByRole("button", { name: "Lock now" }).click();
      const field = section.getByLabel("Locked. Enter your password to open it.");
      await expect(field).toBeVisible();
      await field.fill("wrong");
      await field.press("Enter");
      await expect(section.getByText("That password does not open it.")).toBeVisible();
      await shot("locked");
      await field.fill("open sesame");
      await field.press("Enter");
      await expect(section.getByRole("button", { name: /^GitHub/ })).toBeVisible();
      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  });
}
