import { mkdir } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
/** The page actions live in one menu, so a spec opens it first. */
async function openPageAction(page: Page, name: string): Promise<void> {
  await page.getByRole('button', { name: 'More page actions' }).click();
  await page.getByRole('menuitem', { name, exact: true }).click();
}

async function openDetails(page: Page): Promise<void> {
  if (await page.locator('.space-details').count() > 0) return;
  await page.getByRole('button', { name: 'Details', exact: true }).click();
  await expect(page.locator('.space-details')).toBeVisible();
}

async function closeDetails(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Close', exact: true }).click();
}


const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = resolve(process.cwd(), '../plans/closure/space/001/screenshots');
const fixtures = resolve(process.cwd(), 'e2e/fixtures/attachments');

function fixture(name: string) {
  return readFileSync(resolve(fixtures, name));
}

test.beforeAll(async () => {
  await mkdir(evidence, { recursive: true });
});

for (const viewport of [
  { name: 'desktop-1440', width: 1440, height: 1000 },
  { name: 'narrow-390', width: 390, height: 844 }
]) {
  test('Space M001 browser gate at ' + viewport.width + ' pixels', async ({ page, request }) => {
    test.setTimeout(180_000);
    const run = Date.now().toString(36) + '-' + viewport.name;
    const parentTitle = 'M001 parent ' + run;
    const childTitle = 'M001 subpage ' + run;
    const targetTitle = 'M001 move anchor ' + run;
    const imageName = 'M001 image ' + run + '.png';
    const saveShortcut = process.platform === 'darwin' ? 'Meta+s' : 'Control+s';

    await page.setViewportSize({ width: viewport.width, height: viewport.height });
    await page.goto('/#/space/pages');
    // On a phone the tree lives in the full-screen page list, so the
    // list is opened and closed around the work that needs the tree.
    const phone = viewport.width === 390;
    const openTree = async () => {
      if (!phone) return;
      // On a phone the page list stays in the page itself until a page is
      // open, so there is no sheet to open while that list is already on the
      // page.
      if (await page.locator('.space-pages-sheet').count() === 0) {
        const trigger = page.locator('.space-pages-trigger');
        if ((await trigger.count()) === 0) return;
        if (!(await trigger.isVisible())) return;
        await trigger.click();
      }
      await expect(page.locator('.space-pages-sheet')).toBeVisible();
    };
    const closeTree = async () => {
      if (!phone) return;
      if (await page.locator('.space-pages-sheet').count() === 0) return;
      await page.keyboard.press('Escape');
      await expect(page.locator('.space-pages-sheet')).toHaveCount(0);
    };
    // With no page open, the phone shows the page list in the page
    // itself; the page control only appears once a page is open.
    if (phone) await expect(page.locator('.space-inline-pages')).toBeVisible();
    else await expect(page.getByRole('region', { name: 'Page tree' })).toBeVisible();

    // Create a root page through the toolbar, then edit and save via the OS shortcut.
    const parentUrl = page.url();
    await page.getByRole('button', { name: 'New page', exact: true }).click();
    // Creating a page is a tree operation: keyboard focus returns to the new
    // row. The assertion belongs here, before the owner moves focus into the
    // title and body fields, because those fields take the focus themselves.
    // Creating a page is a server round trip, so the URL is given the same
    // room as the round trip rather than the default five seconds.
    await expect(page).not.toHaveURL(parentUrl, { timeout: 30_000 });
    const parentCreatedId = decodeURIComponent(page.url().split('#/space/pages/')[1]?.split(/[?#]/, 1)[0] ?? '');
    expect(parentCreatedId).toBeTruthy();
    // The focus follows the new page: to its row in the tree, or to its
    // title on a phone, where the tree is not on the page.
    if (phone) await expect(page.getByRole('textbox', { name: 'Page title' })).toBeFocused();
    else await expect(page.locator('.space-tree-item[data-page-id="' + parentCreatedId + '"]')).toBeFocused();
    const titleField = page.getByRole('textbox', { name: 'Page title' });
    const editor = page.getByRole('textbox', { name: 'Markdown editor' });
    await titleField.fill(parentTitle);
    await editor.fill('# Parent first revision');
    await page.keyboard.press(saveShortcut);
    await expect(page.getByText('Saved', { exact: true })).toBeVisible();
    await openTree();
    const parentItem = page.getByRole('treeitem', { name: parentTitle, exact: true });
    await expect(parentItem).toBeVisible();
    await expect(parentItem).toHaveAttribute('data-page-id', parentCreatedId);
    const tree = page.getByRole('tree', { name: 'Pages' });
    await expect(tree).toBeVisible();
    const parentId = (await parentItem.getAttribute('data-page-id'))!;
    await closeTree();

    // Create and save a child through the UI; expand its parent to expose the row.
    await openPageAction(page, 'New subpage');
    await titleField.fill(childTitle);
    await editor.fill('# Initial subpage');
    await page.keyboard.press(saveShortcut);
    await expect(page.getByText('Saved', { exact: true })).toBeVisible();
    await openTree();
    await parentItem.focus();
    await page.keyboard.press('ArrowRight');
    const childItem = page.getByRole('treeitem', { name: childTitle, exact: true });
    await expect(childItem).toBeVisible();
    const childId = (await childItem.getAttribute('data-page-id'))!;
    await childItem.click();

    // A second page saves first; the original tab must reject its stale save and keep its draft.
    const secondTab = await page.context().newPage();
    await secondTab.setViewportSize({ width: viewport.width, height: viewport.height });
    await secondTab.goto('/#/space/pages/' + encodeURIComponent(childId));
    const secondEditor = secondTab.getByRole('textbox', { name: 'Markdown editor' });
    await expect(secondEditor).toBeVisible();
    const secondTabBody = 'Second tab wins ' + run;
    await secondEditor.fill(secondTabBody);
    await secondTab.keyboard.press(saveShortcut);
    await expect(secondTab.getByText('Saved', { exact: true })).toBeVisible();
    await secondTab.close();

    const staleDraft = 'First tab draft survives conflict ' + run;
    await editor.fill(staleDraft);
    await page.keyboard.press(saveShortcut);
    await expect(page.getByRole('alert')).toContainText('Save conflict');
    await expect(editor).toHaveValue(staleDraft);
    // The draft is still dirty, so the reload asks before it discards it.
    page.once('dialog', dialog => dialog.accept());
    await page.getByRole('button', { name: 'Reload current', exact: true }).click();
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(editor).toHaveValue(secondTabBody);

    // Keep another root in the tree so archive focus has a live tree target.
    const targetUrl = page.url();
    await page.getByRole('button', { name: 'New page', exact: true }).click();
    // The second create is a tree operation too, so focus returns to its row.
    await expect(page).not.toHaveURL(targetUrl, { timeout: 30_000 });
    const targetCreatedId = decodeURIComponent(page.url().split('#/space/pages/')[1]?.split(/[?#]/, 1)[0] ?? '');
    expect(targetCreatedId).toBeTruthy();
    if (phone) await expect(page.getByRole('textbox', { name: 'Page title' })).toBeFocused();
    else await expect(page.locator('.space-tree-item[data-page-id="' + targetCreatedId + '"]')).toBeFocused();
    await titleField.fill(targetTitle);
    await editor.fill('# Move target');
    await page.keyboard.press(saveShortcut);
    await expect(page.getByText('Saved', { exact: true })).toBeVisible();
    await openTree();
    const targetItem = page.getByRole('treeitem', { name: targetTitle, exact: true });
    await expect(targetItem).toBeVisible();
    await expect(targetItem).toHaveAttribute('data-page-id', targetCreatedId);

    // Move the child to the root and back through the Move form; focus should follow it.
    await openTree();
    await childItem.click();
    await openPageAction(page, 'Move');
    await page.getByLabel('Move to').selectOption('');
    await page.getByRole('button', { name: 'Move page', exact: true }).click();
    if (phone) await expect(page.getByRole('textbox', { name: 'Page title' })).toBeFocused();
    else await expect(childItem).toBeFocused();

    await openPageAction(page, 'Move');
    await page.getByLabel('Move to').selectOption(parentId);
    await page.getByRole('button', { name: 'Move page', exact: true }).click();
    if (phone) await expect(page.getByRole('textbox', { name: 'Page title' })).toBeFocused();
    else await expect(childItem).toBeFocused();

    // Exercise ArrowDown/ArrowUp/Home/End and assert the focused tree item changes.
    await openTree();
    const treeItems = page.getByRole('treeitem');
    const treeItemCount = await treeItems.count();
    expect(treeItemCount).toBeGreaterThan(2);
    const firstTreeItem = treeItems.nth(0);
    const secondTreeItem = treeItems.nth(1);
    await firstTreeItem.focus();
    await page.keyboard.press('ArrowDown');
    await expect(secondTreeItem).toBeFocused();
    await page.keyboard.press('Home');
    await expect(firstTreeItem).toBeFocused();
    await page.keyboard.press('End');
    await expect(treeItems.nth(treeItemCount - 1)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(treeItems.nth(treeItemCount - 2)).toBeFocused();
    await closeTree();

    // Upload a real image via the Library Upload button and its file chooser.
    await page.getByRole('tab', { name: 'Files' }).click();
    await expect(page.getByRole('region', { name: 'Library' })).toBeVisible();
    const [chooser] = await Promise.all([
      page.waitForEvent('filechooser'),
      page.getByRole('button', { name: 'Upload', exact: true }).click()
    ]);
    await chooser.setFiles({ name: imageName, mimeType: 'image/png', buffer: fixture('large-image.png') });
    const libraryList = page.getByRole('list', { name: 'Library files' });
    const imageRow = libraryList.getByRole('listitem').filter({ hasText: imageName });
    await expect(imageRow).toBeVisible({ timeout: 45_000 });
    const assetId = await imageRow.locator('[data-library-asset-id]').getAttribute('data-library-asset-id');
    expect(assetId).toBeTruthy();

    await page.goto('/#/space/pages/' + encodeURIComponent(childId));
    await expect(editor).toBeVisible();
    await openPageAction(page, 'Insert file');
    const insertPicker = page.getByRole('region', { name: 'Insert from Library' });
    await expect(insertPicker).toBeVisible();
    const insertRow = insertPicker.getByRole('listitem').filter({ hasText: imageName });
    await insertRow.getByRole('button', { name: 'Insert', exact: true }).click();
    await expect.poll(() => editor.inputValue()).toContain(imageName);
    expect(await editor.inputValue()).toContain('](/api/v1/attachments/');
    await page.keyboard.press(saveShortcut);
    await expect(page.getByText('Saved', { exact: true })).toBeVisible();
    await openDetails(page);
    const assetPanel = page.locator('aside.space-details');
    await expect(assetPanel).toContainText(imageName);
    await expect(assetPanel).toBeVisible();
    await closeDetails(page);

    // Export the parent with subpages and verify the actual Markdown download.
    await openTree();
    await parentItem.click();
    await expect(titleField).toHaveValue(parentTitle);
    const [exported] = await Promise.all([
      page.waitForEvent('download'),
      openPageAction(page, 'Export')
    ]);
    expect(exported.suggestedFilename()).toMatch(/\.md$/);
    const exportedPath = await exported.path();
    expect(exportedPath).not.toBeNull();
    const markdown = readFileSync(exportedPath!, 'utf8');
    expect(markdown).toContain(parentTitle);
    expect(markdown).toContain(childTitle);

    // Archive the parent subtree, assert both tree items leave, then restore it.
    // An archived row carries an "Archived" badge in its accessible name, so
    // the rows are found by their page id instead of by their name.
    // On a phone the row exists in the hidden inline tree as well, so
    // only the visible copy is asserted on.
    const parentRow = page.locator('.space-tree-item[data-page-id="' + parentId + '"]:visible');
    const childRow = page.locator('.space-tree-item[data-page-id="' + childId + '"]:visible');
    await openPageAction(page, 'Archive');
    const archiveDialog = page.locator('.dialog-content');
    await expect(archiveDialog).toBeVisible();
    await expect(archiveDialog.locator('.dialog-title')).toHaveText('Archive page?');
    await expect(archiveDialog.locator('.dialog-description')).toHaveText('Archive this page and all of its subpages?');
    await archiveDialog.getByRole('button', { name: 'Archive page', exact: true }).click();
    await expect(archiveDialog).toHaveCount(0);
    await expect(parentRow).toHaveCount(0);
    await expect(childRow).toHaveCount(0);
    // On a phone the page list stands in for the page, so the focus goes
    // back to the list that is on the page now.
    if (phone) await expect(page.locator('.space-inline-pages [role="tree"]')).toBeFocused();
    else await expect(tree).toBeFocused();

    const archivedToggle = page.getByRole('checkbox', { name: 'Archived' });
    await archivedToggle.check();
    await openTree();
    await expect(parentRow).toBeVisible();
    await expect(childRow).toBeVisible();
    // The archived row restores from its own row menu, so the row's
    // actions are opened before the Restore item is taken.
    await parentRow.getByRole('button', { name: 'Actions for ' + parentTitle, exact: true }).click();
    await page.getByRole('menuitem', { name: 'Restore', exact: true }).click();
    await expect(parentItem).toBeVisible();
    await expect(childItem).toBeVisible();
    await closeTree();
    await archivedToggle.uncheck();
    await openTree();
    await expect(parentItem).toBeVisible();
    await expect(childItem).toBeVisible();
    await childItem.click();
    await expect(titleField).toHaveValue(childTitle);
    await page.screenshot({ path: resolve(evidence, 'space-m001-' + viewport.name + '-pages.png'), fullPage: true });

    // The document must reject a raw script, an event handler and a
    // javascript: link. The preview pane became the document, so
    // the document is the surface that renders the body. A benign heading
    // renders first, so the negative assertions cannot pass vacuously.
    const documentPane = page.locator('.space-document');
    await expect(documentPane).toBeVisible();
    await editor.fill('# Preview heading ' + run);
    await expect(documentPane.locator('h1')).toHaveText('Preview heading ' + run);
    await editor.fill('<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[bad](javascript:alert(1))');
    await expect(documentPane.locator('script')).toHaveCount(0);
    await expect(documentPane.locator('img[onerror]')).toHaveCount(0);
    await expect(documentPane.locator('a[href^="javascript:"]')).toHaveCount(0);
    await expect(documentPane.locator('h1')).toHaveCount(0);
    await editor.fill('# Child body ' + run);
    await page.keyboard.press(saveShortcut);
    await expect(page.getByText('Saved', { exact: true })).toBeVisible();

    // Open the uploaded asset through a real CodingArtifactCard link, not a synthetic URL navigation.
    // The message is a browser fixture; the linked Library asset is the image just uploaded through the app.
    const assetResponse = await request.get('/api/v1/library/assets/' + encodeURIComponent(assetId!), { headers });
    expect(assetResponse.ok()).toBe(true);
    const asset = await assetResponse.json() as { id: string; attachment_id: string; bytes: number };
    const createdConversation = await request.post('/api/v1/conversations', { headers, data: {} });
    expect(createdConversation.status()).toBe(201);
    const conversation = await createdConversation.json() as { id: string };
    const branchId = 'm001-branch-' + run;
    const userMessageId = 'm001-user-' + run;
    const assistantMessageId = 'm001-assistant-' + run;
    const detail = {
      conversation: {
        id: conversation.id,
        title: 'M001 coding artifact link ' + run,
        created_at_ms: Date.now() - 1,
        updated_at_ms: Date.now(),
        selected_branch_id: branchId,
        archived: false,
        pinned: false,
        folder_id: null,
        folder_name: null,
        instructions: null,
        model_web_search: false,
        memory_enabled: false,
        model_ui: false,
        model_plugins: false,
        generating: false
      },
      messages: [
        {
          id: userMessageId,
          conversation_id: conversation.id,
          branch_id: branchId,
          parent_id: null,
          role: 'user',
          content_json: JSON.stringify([{ type: 'text', text: 'Image artifact link fixture.' }]),
          created_at_ms: Date.now() - 1
        },
        {
          id: assistantMessageId,
          conversation_id: conversation.id,
          branch_id: branchId,
          parent_id: userMessageId,
          role: 'assistant',
          content_json: JSON.stringify([
            { type: 'text', text: 'Open the uploaded image in Library.' },
            {
              type: 'coding_artifact',
              artifact_id: 'm001-artifact-' + run,
              attachment_id: asset.attachment_id,
              library_asset_id: asset.id,
              workspace_id: null,
              workspace_title: '',
              title: imageName,
              kind: 'image',
              bytes: asset.bytes,
              entrypoint: false,
              previewable: false
            }
          ]),
          created_at_ms: Date.now()
        }
      ],
      branches: [{
        id: branchId,
        conversation_id: conversation.id,
        name: 'Main',
        tip_message_id: assistantMessageId,
        created_at_ms: Date.now() - 1
      }]
    };
    await page.route(/\/api\/v1\/conversations\/[^/]+$/, route =>
      route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(detail) })
    );
    await page.goto('/#/chat/' + encodeURIComponent(conversation.id));
    const artifactCard = page.locator('section.coding-artifact[data-artifact-id="m001-artifact-' + run + '"]');
    await expect(artifactCard).toBeVisible({ timeout: 30_000 });
    const libraryLink = artifactCard.getByRole('link', { name: 'Open in Library' });
    await expect(libraryLink).toHaveAttribute('href', '#/library?asset=' + encodeURIComponent(asset.id));
    await libraryLink.click();
    await expect(page).toHaveURL(new RegExp('#/space/files\\?asset=' + encodeURIComponent(asset.id) + '$'));
    const focusedAsset = page.locator('[data-library-asset-id="' + asset.id + '"]');
    await expect(focusedAsset).toHaveAttribute('data-focused', 'true', { timeout: 20_000 });
    await page.screenshot({ path: resolve(evidence, 'space-m001-' + viewport.name + '-legacy-library-link.png'), fullPage: true });

    await page.goBack();
    await expect(page).toHaveURL(new RegExp('#/chat/' + conversation.id + '$'));
    await expect(page).not.toHaveURL(/#\/library/);
  });
}
