import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("Kanban keeps focus through filtering, editing, dragging and safe removal", async () => {
  const h = await launchApp({ locale: "en" });
  const { page } = h;
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1180, height: 640 });
    await page.getByRole("button", { name: "Kanban", exact: true }).click();
    const createBoard = async (name: string) => {
      const creation = page.getByRole("dialog", { name: "Board", exact: true });
      const boardTitle = creation.getByRole("textbox", { name: "Title" });
      await expect(boardTitle).toBeFocused();
      await boardTitle.fill(name);
      await boardTitle.press("Enter");
      await expect(creation).toHaveCount(0);
      await expect(page.getByRole("tab", { name })).toHaveAttribute("aria-selected", "true");
    };
    await page.locator(".atlas .empty").getByRole("button", { name: "New board" }).click();
    await createBoard("Main");
    const board = page.getByRole("tabpanel");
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
    await expect(quickAdd).toBeFocused();
    const title = backlog.getByRole("button", { name: "Review compact navigation" });
    await expect(title).toBeVisible();
    const filter = page.getByRole("textbox", { name: "Filter tasks" });
    await filter.fill("unmatched query");
    await expect(board.getByRole("status")).toHaveText("No results");
    await board.getByRole("button", { name: "Clear search" }).click();
    await expect(filter).toBeFocused();
    await filter.fill("unmatched query");
    await filter.press("Escape");
    await expect(filter).toHaveValue("");
    await expect(title).toBeVisible();

    await title.click();
    const edit = page.getByRole("dialog", { name: "Edit task" });
    const column = edit.getByRole("radiogroup", { name: "Column" });
    const priority = edit.getByRole("radiogroup", { name: "Priority" });
    await column.getByRole("radio", { name: "Backlog" }).press("ArrowLeft");
    await expect(column.getByRole("radio", { name: "Done", checked: true })).toBeFocused();
    await priority.getByRole("radio", { name: "Normal" }).press("ArrowDown");
    await expect(priority.getByRole("radio", { name: "High", checked: true })).toBeFocused();
    const projects = edit.getByRole("radiogroup", { name: "Target project" });
    await projects.getByRole("radio", { checked: true }).press("Home");
    await expect(
      projects.getByRole("radio", { name: "Standalone chat", checked: true }),
    ).toBeFocused();
    await edit.getByRole("button", { name: "Delete", exact: true }).click();
    const confirm = page.getByRole("dialog", { name: "Delete task?" });
    await expect(confirm.getByRole("button", { name: "Cancel" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(edit.getByRole("button", { name: "Delete", exact: true })).toBeFocused();
    await expect(priority.getByRole("radio", { name: "High", checked: true })).toBeVisible();
    await edit.getByRole("button", { name: "Cancel" }).click();

    await title.dragTo(review, { steps: 12 });
    const moved = review.getByRole("article", { name: "Review compact navigation" });
    await expect(moved).toBeVisible();
    await moved.getByRole("button", { name: "Delete" }).press("Enter");
    await expect(confirm.getByRole("button", { name: "Cancel" })).toBeFocused();
    await confirm.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(moved).toHaveCount(0);
    await expect(review.getByRole("button", { name: "Add task", exact: true })).toBeFocused();

    await page.getByRole("button", { name: "New Kanban board" }).click();
    await createBoard("Release");
    const pages = page.locator(".atlas aside");
    await pages.getByRole("button", { name: "Main", exact: true }).click();
    await expect(page.getByRole("tab", { name: "Main" })).toHaveAttribute("aria-selected", "true");
    await pages.getByRole("button", { name: "Release", exact: true }).click();
    await expect(page.getByRole("tab", { name: "Release" })).toBeVisible();
    await page.getByRole("button", { name: "Board settings", exact: true }).click();
    await page.getByRole("button", { name: "Delete board" }).click();
    const remove = page.getByRole("dialog", { name: "Delete “Release”?" });
    await expect(remove.getByRole("button", { name: "Cancel" })).toBeFocused();
    await remove.getByRole("button", { name: "Delete board" }).click();
    await expect(pages.getByRole("button", { name: "Release", exact: true })).toHaveCount(0);
    await expect(pages.getByRole("button", { name: "Main", exact: true })).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
