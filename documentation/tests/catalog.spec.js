import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const catalog = JSON.parse(readFileSync(new URL('../site/datasets/catalog.json', import.meta.url), 'utf8'));
const defaults = catalog.datasets.filter(entry => entry.default);
const table = page => page.locator('.catalog-table');
const results = page => table(page).getByRole('link');
const openCatalog = async (page, path = '/datasets/') => {
  await page.goto(path);
  await expect(page.getByRole('search', { name: 'Dataset filters' })).toBeVisible();
};

test('uses the full layout without sidebar shading in either theme', async ({ page }) => {
  for (const colorScheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme });
    for (const path of ['/datasets/', '/datasets/uci/iris/1']) {
      await page.goto(path);
      await expect(page.locator('body')).toHaveAttribute('data-layout', 'full');
      await expect(page.locator('body')).toHaveCSS('background-image', 'none');
      await expect(page.getByRole('navigation', { name: 'Documentation', exact: true })).toBeHidden();
      await expect(page.getByRole('navigation', { name: 'On this page', exact: true })).toHaveCount(0);
    }
  }
});

test('searches descriptions, exact identifiers, and misspelled names', async ({ page }) => {
  await openCatalog(page);
  await expect(results(page)).toHaveCount(defaults.length);
  for (const query of ['Fisher', 'uci:iris@1', 'iriz']) {
    await page.getByLabel('Search datasets', { exact: true }).fill(query);
    await expect(results(page)).toHaveCount(1);
    await expect(results(page)).toHaveText(['Iris']);
  }
  await page.getByLabel('Search datasets', { exact: true }).fill('no-such-dataset-927341');
  await expect(table(page)).toContainText('No datasets match these filters.');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(results(page)).toHaveCount(defaults.length);
  expect(new URL(page.url()).search).toBe('');
});

test('combines categorical filters and preserves unknown task metadata', async ({ page }) => {
  await openCatalog(page);
  await page.getByLabel('Source', { exact: true }).selectOption('uci');
  await expect(results(page)).toHaveCount(defaults.filter(entry => entry.source === 'uci').length);
  await page.getByLabel('Task', { exact: true }).selectOption('classification');
  await expect(results(page)).toHaveCount(defaults.filter(entry => entry.source === 'uci' && entry.tasks.includes('classification')).length);
  await page.getByLabel('Task', { exact: true }).selectOption('unspecified');
  await expect(results(page)).toHaveText(['Wholesale Customers']);
  await expect(table(page)).toContainText('Unknown');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await page.getByLabel('Representation', { exact: true }).selectOption('sparse');
  await page.getByLabel('License', { exact: true }).selectOption('Unknown');
  await expect(results(page)).toHaveCount(defaults.filter(entry => entry.storage === 'sparse' && entry.license === 'Unknown').length);
});

test('filters dimensions, handles split ranges, and sorts numerically', async ({ page }) => {
  const names = ['dna_scale', 'colon-cancer', 'scheetz2006', 'brca1'];
  const datasets = defaults.filter(entry => names.includes(entry.name));
  expect(datasets).toHaveLength(4);
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets } }));
  await openCatalog(page, '/datasets/?min_samples=1000&max_samples=2000');
  await expect(page.getByLabel('Data type', { exact: true })).toHaveCount(0);
  await expect(table(page).getByRole('columnheader', { name: 'Rows', exact: true })).toBeVisible();
  await expect(table(page).getByRole('columnheader', { name: 'Columns', exact: true })).toBeVisible();
  await expect(table(page).getByRole('columnheader', { name: 'Feature columns', exact: true })).toBeVisible();
  await expect(results(page)).toHaveText(['DNA Scale']);
  await expect(table(page)).toContainText('1,186–2,000');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await page.getByText('Filter by dimensions', { exact: true }).click();
  await page.getByLabel('Shape', { exact: true }).selectOption({ label: 'More feature columns than rows (p > n)' });
  await page.getByLabel('Sort by', { exact: true }).selectOption({ label: 'Rows: low to high' });
  await expect(results(page)).toHaveText([
    'Colon Cancer', 'Trim32 expression in rat eye tissue', 'BRCA1 expression in TCGA breast cancer samples',
  ]);
  expect(new URL(page.url()).searchParams.get('shape')).toBe('wide');
  expect(new URL(page.url()).searchParams.get('sort')).toBe('samples-asc');
});

test('filters and sorts structure within each data type', async ({ page }) => {
  const iris = defaults.find(entry => entry.name === 'iris');
  const dimension = { task: null, type: null, split: null };
  const datasets = [
    iris,
    { ...iris, id: 'test:large@1', title: 'Large graph', modality: 'graph',
      dimensions: [{ ...dimension, nodes: 100, edges: 500 }] },
    { ...iris, id: 'test:small@1', title: 'Small graph', modality: 'graph',
      dimensions: [{ ...dimension, nodes: 10, edges: 20 }] },
    { ...iris, id: 'test:hif@1', title: 'Hypergraph', modality: 'hypergraph',
      dimensions: [{ ...dimension, nodes: 1000, hyperedges: 2000 }] },
  ];
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets } }));
  await openCatalog(page);
  const type = page.getByLabel('Data type', { exact: true });
  const sort = page.getByLabel('Sort by', { exact: true });
  await expect(table(page).getByRole('columnheader', { name: 'Structure' })).toBeVisible();
  await expect(table(page)).toContainText('150 rows · 5 columns');
  await expect(table(page)).toContainText('100 nodes · 500 edges');
  await expect(sort.locator('option[value="nodes-desc"]')).toBeDisabled();
  await expect(sort.locator('option[value="size-desc"]')).toBeEnabled();
  await expect(page.getByText('Filter by dimensions', { exact: true })).toBeHidden();

  await type.selectOption('graph');
  await sort.selectOption('nodes-asc');
  await expect(results(page)).toHaveText(['Small graph', 'Large graph']);
  await page.getByText('Filter by dimensions', { exact: true }).click();
  await page.getByLabel('Minimum edges', { exact: true }).fill('100');
  await expect(results(page)).toHaveText(['Large graph']);
  await page.reload();
  await expect(type).toHaveValue('graph');
  await expect(page.getByLabel('Minimum edges', { exact: true })).toHaveValue('100');
  await expect(results(page)).toHaveText(['Large graph']);

  await type.selectOption('hypergraph');
  await expect(page.getByLabel('Minimum edges', { exact: true })).toBeHidden();
  await expect(page.getByLabel('Minimum hyperedges', { exact: true })).toBeVisible();
  await expect(results(page)).toHaveText(['Hypergraph']);
  expect(new URL(page.url()).searchParams.has('min_edges')).toBe(false);
  await type.selectOption('');
  await expect(sort).toHaveValue('relevance');
  await expect(results(page)).toHaveCount(4);
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page).toHaveURL(/\/datasets\/$/);

  await openCatalog(page, '/datasets/?min_samples=100&sort=predictors-desc');
  await expect(type).toHaveValue('tabular');
  await expect(results(page)).toHaveText(['Iris']);
  await page.getByLabel('Minimum columns', { exact: true }).fill('5');
  await expect(results(page)).toHaveText(['Iris']);
  await page.getByLabel('Minimum feature columns', { exact: true }).fill('5');
  await expect(results(page)).toHaveCount(0);

  await openCatalog(page, '/datasets/?min_columns=5&sort=columns-desc');
  await expect(type).toHaveValue('tabular');
  await expect(sort).toHaveValue('columns-desc');
  await expect(page.getByLabel('Minimum columns', { exact: true })).toHaveValue('5');
  await expect(results(page)).toHaveText(['Iris']);
});

test('requires all numeric filters and the task filter to match the same task', async ({ page }) => {
  const entry = {
    ...defaults[0], id: 'example:tasks@1', name: 'tasks', title: 'Different tasks',
    tasks: ['classification', 'regression'],
    dimensions: [
      { task: 'regression', type: 'regression', split: null, samples: 100, predictors: 4 },
      { task: 'classification', type: 'classification', split: null, samples: 10, predictors: 100 },
    ],
  };
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets: [entry] } }));
  await openCatalog(page, '/datasets/?min_samples=50&min_predictors=50');
  await expect(results(page)).toHaveCount(0);
  await page.getByLabel('Minimum feature columns', { exact: true }).fill('');
  await expect(results(page)).toHaveText(['Different tasks']);
  await page.getByLabel('Task', { exact: true }).selectOption('classification');
  await expect(results(page)).toHaveCount(0);
});

test('keeps declared defaults until other versions are requested', async ({ page }) => {
  const iris = defaults.find(entry => entry.name === 'iris');
  const other = { ...iris, id: 'uci:iris@2', version: '2', default: false, url: '/datasets/uci/iris/2' };
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets: [iris, other] } }));
  await openCatalog(page);
  await expect(results(page)).toHaveCount(1);
  await page.getByLabel('Include other versions', { exact: true }).check();
  await expect(results(page)).toHaveCount(2);
  expect(new URL(page.url()).searchParams.get('versions')).toBe('1');
  await page.reload();
  await expect(page.getByLabel('Include other versions', { exact: true })).toBeChecked();
  await expect(results(page)).toHaveCount(2);
});

test('restores shared URLs and filters after navigating to a detail page and back', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.contextual-nav [aria-label="Datasets"]')).toHaveCount(0);
  await page.evaluate(() => { window.catalogNavigationTest = true; });
  await page.locator('.desktop-sections').getByRole('link', { name: 'Datasets', exact: true }).click();
  await expect(page.getByRole('search', { name: 'Dataset filters' })).toBeVisible();
  await page.getByLabel('Search datasets', { exact: true }).fill('iris');
  await page.getByLabel('Source', { exact: true }).selectOption('uci');
  const shared = page.url();
  await table(page).getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Iris', exact: true })).toBeVisible();
  expect(await page.evaluate(() => window.catalogNavigationTest)).toBe(true);
  await expect(page.locator('.desktop-sections a[aria-current=true]')).toHaveText('Datasets');
  await page.goBack();
  await expect(page.getByLabel('Search datasets', { exact: true })).toHaveValue('iris');
  await expect(page.getByLabel('Source', { exact: true })).toHaveValue('uci');
  await expect(results(page)).toHaveText(['Iris']);
  await page.goto(shared);
  await expect(results(page)).toHaveText(['Iris']);
  await expect(page.locator('.catalog-filters')).toHaveCount(1);
});

test('ignores malformed URL values and reports contradictory ranges', async ({ page }) => {
  await openCatalog(page, '/datasets/?task=made-up&min_samples=-1&sort=invalid');
  await expect(results(page)).toHaveCount(defaults.length);
  await expect(page.getByLabel('Task', { exact: true })).toHaveValue('');
  await page.getByText('Filter by dimensions', { exact: true }).click();
  for (const dimension of ['rows', 'feature columns']) {
    const min = page.getByLabel(`Minimum ${dimension}`, { exact: true });
    const max = page.getByLabel(`Maximum ${dimension}`, { exact: true });
    await min.fill('100');
    await max.fill('10');
    await expect(page.locator('.catalog-status[role="status"]')).toHaveText(`Minimum ${dimension} must not exceed maximum ${dimension}.`);
    await min.fill('');
    await max.fill('');
  }
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(results(page)).toHaveCount(defaults.length);
});

test('keeps the static table available if search metadata fails to load', async ({ page }) => {
  await page.route('**/datasets/catalog.json', route => route.abort());
  await page.goto('/datasets/');
  await expect(page.locator('.catalog-status')).toContainText('Search could not load.');
  await expect(page.locator('main table').getByRole('link')).toHaveCount(defaults.length);
});

test('shows recently checked download status in the catalog and detail', async ({ page }) => {
  await page.route('**/datasets/availability.json', route => route.fulfill({
    json: {
      schema_version: 1,
      index_sha256: catalog.registry.index_sha256,
      checked_at: new Date().toISOString(),
      datasets: { 'uci:iris@1': 'degraded' },
    },
  }));
  await openCatalog(page, '/datasets/?q=iris');
  await expect(page.locator('.catalog-availability[data-availability-id="uci:iris@1"]')).toHaveText('Reachable with link issues');
  await expect(page.getByText(/Download locations checked .+ UTC/)).toBeVisible();
  await table(page).getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.locator('main [data-index-sha256]'))
    .toContainText(/Reachable with link issues\. Checked .+ UTC/);
});

for (const reason of ['stale report', 'different snapshot']) {
  test(`shows unknown availability with a ${reason}`, async ({ page }) => {
    await page.route('**/datasets/availability.json', route => route.fulfill({
      json: {
        schema_version: 1,
        index_sha256: reason === 'different snapshot' ? 'different' : catalog.registry.index_sha256,
        checked_at: reason === 'stale report' ? '2000-01-01T00:00:00Z' : new Date().toISOString(),
        datasets: { 'uci:iris@1': 'reachable' },
      },
    }));
    await openCatalog(page, '/datasets/?q=iris');
    await expect(page.getByText('Download availability is unknown for this registry.')).toBeVisible();
    await expect(page.locator('.catalog-availability[data-availability-id="uci:iris@1"]')).toHaveText('Unknown');
  });
}

test('provides catalog navigation, details, and examples without JavaScript', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL });
  const page = await context.newPage();
  await page.goto('/datasets/');
  await expect(page.getByRole('navigation', { name: 'Documentation', exact: true })).toBeHidden();
  await expect(page.getByRole('navigation', { name: 'On this page', exact: true })).toBeHidden();
  const contentWidth = await page.locator('.page-content').evaluate(element => element.getBoundingClientRect().width);
  const mainWidth = await page.locator('main').evaluate(element => element.getBoundingClientRect().width);
  expect(mainWidth).toBeCloseTo(contentWidth, 0);
  await expect(page.getByRole('columnheader', { name: 'Rows', exact: true })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Feature columns', exact: true })).toBeVisible();
  await expect(page.locator('main table').getByRole('link')).toHaveCount(defaults.length);
  await page.locator('main table').getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Iris', exact: true })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Rows', exact: true })).toBeVisible();
  await expect(page.getByRole('columnheader', { name: 'Feature columns', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Python', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'R', exact: true })).toBeVisible();
  const metadata = await page.getByRole('link', { name: 'complete registry record', exact: true }).getAttribute('href');
  const response = await page.request.get(new URL(metadata, page.url()).href);
  expect(response.ok()).toBe(true);
  expect((await response.json()).name).toBe('iris');
  await context.close();
});

test('fits a narrow screen and loads search assets only on the catalog', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const requests = [];
  page.on('request', request => { requests.push(new URL(request.url()).pathname); });
  await page.goto('/');
  expect(requests).not.toContain('/minisearch.js');
  expect(requests).not.toContain('/datasets/catalog.json');
  expect(requests).not.toContain('/datasets/availability.json');
  await openCatalog(page);
  await expect(results(page)).toHaveCount(defaults.length);
  expect(requests).toContain('/minisearch.js');
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
