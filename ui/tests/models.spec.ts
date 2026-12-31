import { expect, test, type Page } from "@playwright/test";
import { open } from "./app";

// The model (F-300, F-313): the model menu beside Send switches the model
// and where it runs: Claude on the user's plan through Claude Code, Claude
// with an API key, or a local model. Settings, AI providers sets up each
// way in a card of its own. The conversation goes on with the new model
// (UC-08). The window sends each pick to the core, which keeps it.

const settings = (page: Page) => page.getByRole("dialog", { name: "Settings" });
const assistant = (page: Page) =>
  page.getByRole("complementary", { name: "Assistant", exact: true });
const messages = (page: Page) =>
  assistant(page)
    .getByRole("list", { name: "Conversation" })
    .locator(":scope > li.message");
const trigger = (page: Page) => assistant(page).getByTestId("model-menu");
const menu = (page: Page) =>
  page.getByRole("menu", { name: "Choose the model and where it runs" });
/** The models of the source in use, at the top of the menu. */
const models = (page: Page, source: string) =>
  menu(page).getByRole("group", { name: source, exact: true });
/** A menu item that is no model: another source's row, or an action. */
const item = (page: Page, name: string) =>
  menu(page).getByRole("menuitem", { name });
/** The submenu with another source's models. */
const submenu = (page: Page, name: string) =>
  menu(page).getByRole("menu", { name, exact: true });

async function card(page: Page, name: string) {
  if (!(await settings(page).isVisible())) {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await settings(page).getByRole("button", { name: "AI providers" }).click();
  }
  return settings(page).getByRole("group", { name, exact: true });
}

function calls(page: Page, command: string) {
  return page.evaluate(
    (name) =>
      window.__acwMockCore?.calls
        .filter((c) => c.command === name)
        .map((c) => c.args),
    command,
  );
}

async function openGearbox(page: Page) {
  await page.evaluate(() =>
    window.__acwMockCore?.pickFolder("/projects/gearbox"),
  );
  await page
    .getByRole("complementary", { name: "Project", exact: true })
    .getByRole("button", { name: "Open project…" })
    .click();
  await expect(page.getByRole("banner")).toContainText("gearbox");
}

test("the model menu switches to Claude on the plan, then to a local model, and the conversation goes on", async ({
  page,
}) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  const box = assistant(page).getByRole("textbox", {
    name: "Message to the assistant",
  });
  await box.fill("What colour is the plate?");
  await box.press("Enter");
  await expect(messages(page).nth(1)).toHaveAttribute("data-state", "done");

  await expect(trigger(page)).toHaveText("Mock model");
  await trigger(page).click();
  // A small menu right above the button. Claude Code is on this computer:
  // the menu starts with the plan's models and asks Claude Code once
  // whether it is signed in. The digits pick them.
  const menuBox = await menu(page).boundingBox();
  const buttonBox = await trigger(page).boundingBox();
  expect(menuBox!.y + menuBox!.height).toBeLessThanOrEqual(buttonBox!.y);
  expect(menuBox!.height).toBeLessThan(380);
  const plan = models(page, "Claude plan");
  // Sonnet 5.5 comes first: it is the default. Then the newest of each
  // line, then the one before.
  await expect(plan.getByRole("menuitemradio")).toHaveText([
    /Sonnet 5\.5\s*1/,
    /Sonnet 5\.6\s*2/,
    /Opus 5\.6\s*3/,
    /Haiku 5\.5\s*4/,
    /Fable 5\.2\s*5/,
    /Opus 5\.5\s*6/,
  ]);
  await expect.poll(() => calls(page, "claude_code_check")).toHaveLength(1);
  await expect(item(page, "Claude API")).toHaveText(
    /Claude API\s*Sonnet 5\.5/,
  );
  await expect(item(page, "Local")).toBeVisible();
  await plan.getByRole("menuitemradio", { name: "Opus 5.5" }).click();
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toHaveText(/Opus 5\.5\s*Claude plan/);
  await expect(trigger(page)).toBeFocused();

  // Another source's models are in its submenu, asked for when it opens.
  await trigger(page).click();
  await expect(
    plan.getByRole("menuitemradio", { name: "Opus 5.5" }),
  ).toHaveAttribute("aria-checked", "true");
  // The mouse opens it on its way, and the click that follows leaves it open.
  await item(page, "Local").click();
  const local = submenu(page, "Local");
  await expect(local).toContainText("Models on http://localhost:11434/v1");
  await expect(local.getByRole("menuitemradio")).toHaveText([
    "llama3.2:3b",
    "qwen3-vl:8b",
  ]);
  // It opens beside the menu, inside the window.
  const localBox = await local.boundingBox();
  const outer = await menu(page).boundingBox();
  expect(localBox!.x + localBox!.width).toBeLessThanOrEqual(outer!.x);
  expect(localBox!.x).toBeGreaterThanOrEqual(0);
  await local.getByRole("menuitemradio", { name: "qwen3-vl:8b" }).click();
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toHaveText(/qwen3-vl:8b\s*Local/);
  expect(await calls(page, "model_set")).toEqual([
    { provider: "claude_code", model: "claude-opus-5-5", base_url: null },
    {
      provider: "openai_compatible",
      model: "qwen3-vl:8b",
      base_url: "http://localhost:11434/v1",
    },
  ]);
  expect(await calls(page, "models_discover")).toEqual([
    { base_url: "http://localhost:11434/v1" },
  ]);

  // The menu now starts with the local models; the plan has a row of its own.
  await trigger(page).click();
  await expect(
    models(page, "Local").getByRole("menuitemradio", { name: "qwen3-vl:8b" }),
  ).toHaveAttribute("aria-checked", "true");
  await expect(item(page, "Claude plan")).toHaveText(
    /Claude plan\s*Opus 5\.5/,
  );
  await page.keyboard.press("Escape");

  // The conversation is still there.
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(0)).toContainText(
    "What colour is the plate?",
  );
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test("the menu works from the keyboard and the palette", async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.keyboard.press("Control+K");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox").fill("Talk to Haiku 5.5 (Claude plan)");
  await page.keyboard.press("Enter");
  await expect(trigger(page)).toHaveText(/Haiku 5\.5\s*Claude plan/);

  await page.keyboard.press("Control+K");
  await palette
    .getByRole("combobox")
    .fill("Choose the model and where it runs");
  await page.keyboard.press("Enter");
  await expect(menu(page)).toBeVisible();
  // The focus starts on the model in use; the arrows move through the menu.
  const plan = models(page, "Claude plan");
  await expect(
    plan.getByRole("menuitemradio", { name: "Haiku 5.5" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(
    plan.getByRole("menuitemradio", { name: "Fable 5.2" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(
    plan.getByRole("menuitemradio", { name: "Opus 5.5" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(item(page, "Claude API")).toBeFocused();
  // Right opens the submenu, Left closes it again.
  await page.keyboard.press("ArrowRight");
  const api = submenu(page, "Claude API");
  await expect(
    api.getByRole("menuitemradio", { name: "Sonnet 5.5" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(api).toBeHidden();
  await expect(item(page, "Claude API")).toBeFocused();
  // A digit picks one of the plan's models.
  await page.keyboard.press("1");
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toHaveText(/Sonnet 5\.5\s*Claude plan/);

  // Up wraps around to the end of the menu.
  await trigger(page).click();
  await expect(
    plan.getByRole("menuitemradio", { name: "Sonnet 5.5" }),
  ).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(item(page, "Model settings…")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(item(page, "Local")).toBeFocused();
  await page.keyboard.press("ArrowRight");
  // The focus moves to the first model once the server has named them.
  const local = submenu(page, "Local");
  await expect(
    local.getByRole("menuitemradio", { name: "llama3.2:3b" }),
  ).toBeFocused();
  // Escape in a submenu closes only the submenu.
  await page.keyboard.press("Escape");
  await expect(local).toBeHidden();
  await expect(menu(page)).toBeVisible();
  await expect(item(page, "Local")).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowDown");
  await expect(
    local.getByRole("menuitemradio", { name: "qwen3-vl:8b" }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(trigger(page)).toHaveText(/qwen3-vl:8b\s*Local/);
  await expect(trigger(page)).toBeFocused();

  // Escape on the button closes the menu too, and a click outside does.
  await trigger(page).click();
  await trigger(page).focus();
  await page.keyboard.press("Escape");
  await expect(menu(page)).toBeHidden();
  await trigger(page).click();
  await page
    .getByRole("complementary", { name: "Project", exact: true })
    .click({ position: { x: 100, y: 600 } });
  await expect(menu(page)).toBeHidden();
});

test("local-only mode turns off the models in the cloud, and the local ones stay", async ({
  page,
}) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.invoke("privacy_set_local_only", { on: true }),
  );
  await trigger(page).click();
  await expect(menu(page)).toContainText(
    "Local-only mode is on, so models in the cloud are off.",
  );
  for (const name of ["Opus 5.5", "Sonnet 5.5"]) {
    await expect(
      models(page, "Claude plan").getByRole("menuitemradio", { name }),
    ).toBeDisabled();
  }
  // Nothing asks Claude Code then, and the digits pick nothing.
  await page.keyboard.press("2");
  await expect(menu(page)).toBeVisible();
  expect(await calls(page, "claude_code_check")).toEqual([]);
  expect(await calls(page, "model_set")).toEqual([]);
  await item(page, "Claude API").hover();
  await expect(submenu(page, "Claude API")).toContainText(
    "Local-only mode is on",
  );
  await expect(
    submenu(page, "Claude API").getByRole("menuitemradio", {
      name: "Opus 5.5",
    }),
  ).toBeDisabled();
  await item(page, "Local").hover();
  await expect(
    submenu(page, "Local").getByRole("menuitemradio", { name: "llama3.2:3b" }),
  ).toBeEnabled();
});

test("the menu says how to get Claude Code, and whether it is signed in", async ({
  page,
}) => {
  await open(page);
  await openGearbox(page);
  // Claude Code is gone by the time the plan is picked: the pick asks it.
  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(false, null));
  await page.keyboard.press("Control+K");
  await page
    .getByRole("dialog", { name: "Command palette" })
    .getByRole("combobox")
    .fill("Talk to Opus 5.5 (Claude plan)");
  await page.keyboard.press("Enter");
  await expect(trigger(page)).toHaveText(/Opus 5\.5\s*Claude plan/);
  await expect.poll(() => calls(page, "claude_code_check")).toHaveLength(1);
  await trigger(page).click();
  await expect(menu(page)).toContainText(
    "Claude Code is not on this computer. Install it from claude.com/code",
  );
  await expect(
    models(page, "Claude plan").getByRole("menuitemradio", {
      name: "Opus 5.5",
    }),
  ).toBeDisabled();

  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(true, false));
  await item(page, "Check again").click();
  await expect(menu(page)).toContainText(
    "Claude Code 2.1.353 is not signed in. Run claude in a terminal",
  );
  await expect(
    models(page, "Claude plan").getByRole("menuitemradio", {
      name: "Opus 5.5",
    }),
  ).toBeEnabled();

  // Signed in, the menu says nothing more about it.
  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(true, true));
  await item(page, "Check again").click();
  await expect(menu(page)).not.toContainText("Claude Code");
  await expect(item(page, "Check again")).toHaveCount(0);

  await item(page, "Model settings…").click();
  await expect(menu(page)).toBeHidden();
  await expect(
    settings(page).getByRole("heading", { name: "AI providers" }),
  ).toBeVisible();
  const plan = await card(page, "Claude with your plan");
  await expect(plan).toContainText("Claude Code 2.1.353 is signed in.");
});

test("a server with many models shows the first of them and says how many there are", async ({
  page,
}) => {
  await open(page);
  await openGearbox(page);
  const names = Array.from(
    { length: 150 },
    (_, i) => `model-${String(i).padStart(3, "0")}`,
  );
  await page.evaluate(
    (offered) => window.__acwMockCore?.serveModels(offered),
    names,
  );
  await trigger(page).click();
  await item(page, "Local").hover();
  const local = submenu(page, "Local");
  await expect(local).toContainText(
    "The first 100 of 150 models on http://localhost:11434/v1, by name. Type another model in Settings.",
  );
  await expect(local.getByRole("menuitemradio")).toHaveCount(100);
  // The long list scrolls inside the window.
  const box = await local.boundingBox();
  expect(box!.y).toBeGreaterThanOrEqual(0);
  await local.getByRole("menuitemradio", { name: "model-099" }).click();
  await expect(trigger(page)).toHaveText(/model-099\s*Local/);

  // In use, the menu still says the list is cut.
  await trigger(page).click();
  await expect(menu(page)).toContainText("The first 100 of 150 models");
  await expect(
    models(page, "Local").getByRole("menuitemradio", { name: "model-099" }),
  ).toHaveAttribute("aria-checked", "true");
});

test("each way to a model is set up in its own card", async ({ page }) => {
  const { errors, outside } = await open(page);
  const local = await card(page, "Local model or other server");
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: Mock model",
  );
  const address = local.getByRole("textbox", { name: "Server address" });
  await expect(address).toHaveValue("http://localhost:11434/v1");
  await expect(local).toContainText(
    "A saved key goes only to the saved address, over https or on this computer.",
  );
  await local.getByRole("button", { name: "Find models" }).click();
  await expect(local).toContainText("Models on http://localhost:11434/v1");
  const name = local.getByRole("combobox", { name: "Model" });
  await expect(name).toHaveValue("");
  await expect(name).toHaveAttribute("placeholder", "qwen3:8b");
  const use = local.getByRole("button", { name: "Use" });
  await expect(use).toBeDisabled();
  await name.fill("qwen3:8b");
  await name.press("Enter");
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: qwen3:8b (Local)",
  );
  await expect(local).toContainText("In use");

  const api = await card(page, "Claude with an API key");
  // Which models Anthropic serves only while it may keep the requests.
  const retained = "Anthropic keeps what you send to Opus 5.6 and Fable 5.2";
  await expect(api).toContainText(retained);
  await expect(local).not.toContainText("Anthropic keeps");
  await expect(api.getByRole("combobox", { name: "Model" })).toHaveValue(
    "claude-sonnet-5-5",
  );
  await api.getByRole("combobox", { name: "Model" }).fill("claude-opus-5-5");
  await api.getByRole("button", { name: "Use" }).click();
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: Opus 5.5 (Claude API)",
  );

  const plan = await card(page, "Claude with your plan");
  await expect(plan).toContainText("Claude Code 2.1.353 is signed in.");
  await expect(plan).toContainText(retained);
  await plan.getByRole("button", { name: "Use" }).click();
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: Sonnet 5.5 (Claude plan)",
  );
  expect(await calls(page, "model_set")).toEqual([
    {
      provider: "openai_compatible",
      model: "qwen3:8b",
      base_url: "http://localhost:11434/v1",
    },
    { provider: "anthropic", model: "claude-opus-5-5", base_url: null },
    { provider: "claude_code", model: "claude-sonnet-5-5", base_url: null },
  ]);
  await page.keyboard.press("Escape");
  await expect(trigger(page)).toHaveText(/Sonnet 5\.5\s*Claude plan/);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test("a model that reads no images gets none, and the settings show what each model can do (F-302)", async ({
  page,
}) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  const composer = assistant(page);
  const attach = composer.getByRole("button", { name: "Attach" });
  // An image goes to the model the conversation starts with.
  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({
      name: "sketch.png",
      media_type: "image/png",
      bytes: 2048,
    }),
  );
  await attach.click();
  await composer.getByRole("button", { name: "Send" }).click();
  await expect(messages(page).nth(1)).toHaveAttribute("data-state", "done");
  await expect(composer.getByTestId("no-images")).toHaveCount(0);

  // UC-08: the user switches to a local model that reads no images.
  await page.evaluate(() =>
    window.__acwMockCore?.detectAs("openai_compatible", "qwen2.5:7b", {
      found: { images: false, tools: true, context_tokens: 32768 },
      source: "ollama",
    }),
  );
  const local = await card(page, "Local model or other server");
  const name = local.getByRole("combobox", { name: "Model" });
  await name.fill("qwen2.5:7b");
  await name.press("Enter");
  const table = local.getByRole("group", { name: "What qwen2.5:7b can do" });
  await expect(table).toContainText("Detected from Ollama.");
  const images = table.getByRole("combobox", { name: "Image input" });
  await expect(images).toHaveValue("auto");
  await expect(images.locator("option:checked")).toHaveText("Auto (No)");
  await expect(table.locator('tr[data-capability="images"]')).toContainText(
    "detected",
  );
  await expect(
    table.getByRole("spinbutton", { name: "Context size" }),
  ).toHaveAttribute("placeholder", "Auto (32,768 tokens)");
  // What the adapter decides is not a choice: Claude on the plan calls the
  // app's tools, but keeps to no schema.
  const plan = (await card(page, "Claude with your plan")).getByRole("group", {
    name: "What claude-sonnet-5-5 can do",
  });
  await expect(
    plan.getByRole("combobox", { name: "Tool calling" }),
  ).toHaveValue("auto");
  await expect(
    plan.locator('tr[data-capability="structured_output"]'),
  ).toHaveText(/Structured output\s*No\s*set by the app/);
  await expect(
    plan.getByRole("combobox", { name: "Structured output" }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");

  // The paperclip is off, and a note says the images stay behind.
  await expect(attach).toBeDisabled();
  await expect(attach).toHaveAttribute(
    "title",
    /The model in use reads no images/,
  );
  await expect(composer.getByTestId("no-images")).toHaveText(
    "The model in use reads no images, so the images in this conversation are not sent to it.",
  );
  // The conversation goes on.
  const box = composer.getByRole("textbox", { name: "Message to the assistant" });
  await box.fill("Thicker, please.");
  await box.press("Enter");
  await expect(messages(page).nth(3)).toHaveAttribute("data-state", "done");

  // The user knows better: set by hand, the value wins.
  await card(page, "Local model or other server");
  await images.selectOption("yes");
  await expect(table.locator('tr[data-capability="images"]')).toContainText(
    "set by you",
  );
  await table.getByRole("button", { name: "Detect again" }).click();
  expect(await calls(page, "model_set_capability")).toEqual([
    { provider: "openai_compatible", name: "images", value: true },
  ]);
  expect(await calls(page, "models_detect")).toContainEqual({
    provider: "openai_compatible",
    again: true,
  });
  // A number of tokens the core cannot keep is refused with the reason;
  // a whole one is kept.
  const context = table.getByRole("spinbutton", { name: "Context size" });
  await context.fill("1.5");
  await context.press("Tab");
  await expect(table.getByRole("alert")).toHaveText(
    'That value cannot be kept. "context_tokens" is a number of tokens, 1 or more',
  );
  await context.fill("8192");
  await context.press("Tab");
  await expect(table.getByRole("alert")).toHaveCount(0);
  await expect(table.locator('tr[data-capability="context_tokens"]')).toContainText(
    "set by you",
  );
  await page.keyboard.press("Escape");
  await expect(attach).toBeEnabled();
  await expect(composer.getByTestId("no-images")).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test("a pick the core refuses says why and keeps what was typed", async ({
  page,
}) => {
  await open(page);
  const local = await card(page, "Local model or other server");
  const address = local.getByRole("textbox", { name: "Server address" });
  await address.fill("localhost:11434");
  await local.getByRole("combobox", { name: "Model" }).fill("qwen3:8b");
  await local.getByRole("button", { name: "Use" }).click();
  await expect(local.getByRole("alert")).toContainText(
    "That model cannot be used.",
  );
  await expect(local.getByRole("alert")).toContainText(
    "localhost:11434 is not an http or https address with a host",
  );
  await expect(address).toHaveValue("localhost:11434");
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: Mock model",
  );

  await address.fill("http://127.0.0.1:8000/v1");
  await local.getByRole("combobox", { name: "Model" }).press("Enter");
  await expect(local.getByRole("alert")).toHaveCount(0);
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: qwen3:8b (Local)",
  );
  await expect(address).toHaveValue("http://127.0.0.1:8000/v1");
});

test("without a model, the assistant panel leads to the AI providers settings", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.connectModel(null));
  await assistant(page).getByRole("button", { name: "AI providers" }).click();
  await expect(
    settings(page).getByRole("heading", { name: "AI providers" }),
  ).toBeVisible();
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "No model is picked yet.",
  );
});

test("a pick the settings file cannot keep is used, and the settings say it will not last", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.failSettings({
      code: "io",
      detail: "Permission denied (os error 13)",
    }),
  );
  const api = await card(page, "Claude with an API key");
  await api.getByRole("combobox", { name: "Model" }).fill("claude-haiku-5-5");
  await api.getByRole("button", { name: "Use" }).click();
  await expect(settings(page).getByTestId("model-in-use")).toHaveText(
    "In use: Haiku 5.5 (Claude API)",
  );
  const alert = settings(page).getByRole("alert");
  await expect(alert).toContainText(
    "The model is in use, but the settings file could not be saved",
  );
  await expect(alert).toContainText("Permission denied (os error 13)");
  await expect(api.getByRole("combobox", { name: "Model" })).toHaveValue(
    "claude-haiku-5-5",
  );

  // Once the file can be written again, the next pick is kept.
  await page.evaluate(() => window.__acwMockCore?.failSettings(null));
  await api.getByRole("button", { name: "Use" }).click();
  await expect(alert).toHaveCount(0);
});
