import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("Kanban keeps focus through filtering, editing, dragging and safe removal", async () => {
  const h = await launchApp({ locale: "en" });
  const { page } = h;
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1180, height: 640 });
    await page.getByRole("button", { name: "Kanban", exact: true }).click();
    const pages = page.locator(".atlas aside");
    const boardTitle = page.getByRole("textbox", { name: "Title", exact: true });
    await page.locator(".atlas").getByRole("button", { name: "New board" }).click();
    await expect(boardTitle).toHaveValue("Board");
    await expect(boardTitle).toBeFocused();
    await boardTitle.fill("Main");
    await boardTitle.press("Enter");
    await expect(pages.getByRole("button", { name: "Main", exact: true })).toBeVisible();
    const board = page.getByRole("group", { name: "Main", exact: true });
    const backlog = board.getByRole("region", { name: "Backlog" });
    const review = board.getByRole("region", { name: "Review" });
    const quickAdd = backlog.getByRole("button", { name: "Add task", exact: true });
    const input = backlog.getByRole("textbox", { name: "Task title" });
    await expect(quickAdd).toBeVisible();
    expect(await board.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
    await quickAdd.press("Enter");
    await expect(input).toBeFocused();
    await input.press("Escape");
    await expect(quickAdd).toBeFocused();
    await quickAdd.click();
    await input.fill("Review compact navigation");
    await input.press("Enter");
    // The field stays for the next task.
    await expect(input).toBeFocused();
    await expect(input).toHaveValue("");
    await input.press("Escape");
    await expect(quickAdd).toBeFocused();
    const title = backlog.getByRole("button", { name: "Review compact navigation" });
    await expect(title).toBeVisible();
    const filterButton = page.getByRole("button", { name: "Filter tasks", exact: true });
    const filter = page.getByRole("textbox", { name: "Filter tasks" });
    await filterButton.click();
    await filter.fill("unmatched query");
    await expect(board.getByRole("status")).toHaveText("No results");
    await board.getByRole("button", { name: "Clear search" }).click();
    await expect(filter).toBeFocused();
    await filter.fill("unmatched query");
    await filter.press("Escape");
    await expect(filter).toHaveCount(0);
    await expect(filterButton).toBeFocused();
    await expect(title).toBeVisible();

    await title.click();
    const edit = page.getByRole("dialog", { name: "Edit task" });
    const radio = (group: string, value: string) =>
      edit
        .getByRole("radiogroup", { name: group, exact: true })
        .getByRole("radio", { name: value, exact: true });
    const choose = async (name: string, value: string) => {
      await radio(name, value).click();
      await expect(radio(name, value)).toBeChecked();
    };
    await choose("Column", "Done");
    await choose("Column", "Backlog");
    await choose("Priority", "High");
    await edit.getByRole("button", { name: "Delete", exact: true }).click();
    const confirm = page.getByRole("dialog", { name: "Delete task?" });
    await expect(confirm.getByRole("button", { name: "Cancel" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(edit.getByRole("button", { name: "Delete", exact: true })).toBeFocused();
    await expect(radio("Priority", "High")).toBeChecked();
    await edit.getByRole("button", { name: "Cancel" }).click();

    await title.dragTo(review, { steps: 12 });
    const moved = review.getByRole("article", { name: "Review compact navigation" });
    await expect(moved).toBeVisible();
    await moved.getByRole("button", { name: "Review compact navigation" }).press("Enter");
    await edit.getByRole("button", { name: "Delete", exact: true }).press("Enter");
    await expect(confirm.getByRole("button", { name: "Cancel" })).toBeFocused();
    await confirm.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(moved).toHaveCount(0);
    await expect(review.getByRole("button", { name: "Add task", exact: true })).toBeFocused();

    await pages.getByRole("button", { name: "New page", exact: true }).click();
    await boardTitle.fill("Release");
    await page
      .getByRole("region", { name: "Start with" })
      .getByRole("button", { name: /^Board/ })
      .click();
    const release = page.getByRole("group", { name: "Release", exact: true });
    await expect(release).toBeVisible();
    await pages.getByRole("button", { name: "Main", exact: true }).click();
    await expect(board).toBeVisible();
    await pages.getByRole("button", { name: "Release", exact: true }).click();
    await expect(release).toBeVisible();
    await page.getByRole("button", { name: "Board settings", exact: true }).click();
    await page.getByRole("button", { name: "Delete board" }).click();
    await expect(pages.getByRole("button", { name: "Release", exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Undo", exact: true })).toBeVisible();
    await expect(pages.getByRole("button", { name: "Main", exact: true })).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
