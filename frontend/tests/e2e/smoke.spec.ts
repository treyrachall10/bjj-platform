import { expect, test } from "@playwright/test";

test("home page shows the platform heading and the active environment", async ({ page }) => {
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "BJJ Platform" })).toBeVisible();
  await expect(page.getByText("dev-local")).toBeVisible();
});
