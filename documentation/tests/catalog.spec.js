import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const catalog = JSON.parse(readFileSync(new URL('../generated/datasets/metadata/catalog.json', import.meta.url), 'utf8'));
const defaults = catalog.datasets.filter(entry => entry.default);
const table = page => page.locator('.catalog-table');
const results = page => table(page).getByRole('link');
const openCatalog = async (page, path = '/datasets/') => {
  await page.goto(path);
  await expect(page.getByRole('search', { name: 'Dataset filters' })).toBeVisible();
};

test('uses the dark theme background for catalog controls', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await openCatalog(page);
  const background = await page.locator('body').evaluate(body => getComputedStyle(body).backgroundColor);
  expect(background).not.toBe('rgb(255, 255, 255)');
  await expect(page.getByLabel('Source', { exact: true })).toHaveCSS('background-color', background);
  await expect(page.getByLabel('Search datasets', { exact: true })).toHaveCSS('background-color', background);
  await expect(page.getByRole('button', { name: 'Clear filters' })).toHaveCSS('background-color', background);
});

for (const width of [390, 800, 1280]) {
  test(`reserves space while dataset search loads at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    let releaseCatalog;
    const pending = new Promise(resolve => { releaseCatalog = resolve; });
    await page.route('**/datasets/catalog.json', async route => {
      await pending;
      await route.fulfill({ json: catalog });
    });
    await page.route('**/datasets/availability.json', route => route.fulfill({
      json: {
        schema_version: 1,
        index_sha256: catalog.registry.index_sha256,
        checked_at: new Date().toISOString(),
        datasets: {},
      },
    }));
    await page.goto('/datasets/');
    const datasetTable = page.locator('main table');
    const top = () => datasetTable.evaluate(element => element.getBoundingClientRect().top + window.scrollY);
    try {
      await expect(page.getByText('Loading dataset search…')).toBeVisible();
      const loadingTop = await top();
      releaseCatalog();
      await expect(page.getByRole('search', { name: 'Dataset filters' })).toBeVisible();
      await expect(page.getByText(/Download locations checked/)).toBeVisible();
      expect(await top()).toBeCloseTo(loadingTop, 0);
    } finally {
      releaseCatalog();
    }
  });
}

test('searches descriptions, exact identifiers, and misspelled names', async ({ page }) => {
  await openCatalog(page);
  await expect(results(page)).toHaveCount(defaults.length);
  await page.getByLabel('Search datasets', { exact: true }).fill('Fisher');
  await expect(table(page).getByRole('link', { name: 'Iris', exact: true })).toBeVisible();
  for (const query of ['uci:iris@1', 'iriz']) {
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
  const unspecified = defaults.filter(entry => entry.source === 'uci' && !entry.tasks.length);
  await expect(results(page)).toHaveCount(unspecified.length);
  await expect(results(page).filter({ hasText: 'Wholesale Customers' })).toBeVisible();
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
  await expect(results(page)).toHaveText(['DNA Scale']);
  await expect(table(page)).toContainText('1,186–2,000');
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await page.getByText('Filter by dimensions', { exact: true }).click();
  await page.getByLabel('Shape', { exact: true }).selectOption('wide');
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
    { ...iris, id: 'test:array@1', title: 'Array dataset', modality: 'array',
      dimensions: [{ ...dimension, components: 4 }] },
  ];
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets } }));
  await openCatalog(page);
  const type = page.getByLabel('Data type', { exact: true });
  const sort = page.getByLabel('Sort by', { exact: true });
  await expect(table(page)).toContainText('150 rows · 5 columns');
  await expect(table(page)).toContainText('100 nodes · 500 edges');
  await expect(table(page)).toContainText('4 components');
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
  await type.selectOption('array');
  await expect(results(page)).toHaveText(['Array dataset']);
  await page.getByLabel('Minimum components', { exact: true }).fill('5');
  await expect(results(page)).toHaveCount(0);
  await type.selectOption('');
  await expect(sort).toHaveValue('relevance');
  await expect(results(page)).toHaveCount(5);
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(page).toHaveURL(/\/datasets\/$/);

  await openCatalog(page, '/datasets/?min_samples=100&min_predictors=100&sort=predictors-desc');
  await expect(type).toHaveValue('tabular');
  await expect(sort).toHaveValue('relevance');
  await expect(sort.locator('option[value^="predictors-"]')).toHaveCount(0);
  await expect(table(page).getByRole('columnheader')).toHaveText([
    'Dataset', 'Source', 'Task', 'Rows', 'Columns', 'Size', 'Availability', 'License',
  ]);
  await expect(page.getByLabel('Minimum feature columns', { exact: true })).toHaveCount(0);
  await expect(results(page)).toHaveText(['Iris']);
  await page.getByLabel('Minimum columns', { exact: true }).fill('5');
  await expect(results(page)).toHaveText(['Iris']);
  expect(new URL(page.url()).searchParams.has('min_predictors')).toBe(false);
  await page.getByLabel('Minimum columns', { exact: true }).fill('6');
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
      { task: 'regression', type: 'regression', split: null, samples: 100, columns: 5 },
      { task: 'classification', type: 'classification', split: null, samples: 10, columns: 101 },
    ],
  };
  await page.route('**/datasets/catalog.json', route => route.fulfill({ json: { ...catalog, datasets: [entry] } }));
  await openCatalog(page, '/datasets/?min_samples=50&min_columns=50');
  await expect(results(page)).toHaveCount(0);
  await page.getByLabel('Minimum columns', { exact: true }).fill('');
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
  await expect(page.locator('body')).toHaveAttribute('data-layout', 'full');
  await page.getByLabel('Search datasets', { exact: true }).fill('iris');
  await page.getByLabel('Source', { exact: true }).selectOption('uci');
  const shared = page.url();
  await table(page).getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Iris', exact: true })).toBeVisible();
  await expect(page.locator('body')).toHaveAttribute('data-layout', 'docs');
  expect(await page.evaluate(() => window.catalogNavigationTest)).toBe(true);
  await expect(page.locator('.desktop-sections a[aria-current=true]')).toHaveText('Datasets');
  await page.goBack();
  await expect(page.getByLabel('Search datasets', { exact: true })).toHaveValue('iris');
  await expect(page.locator('body')).toHaveAttribute('data-layout', 'full');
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
  if (catalog.datasets.some(entry => entry.modality !== 'tabular')) {
    const type = page.getByLabel('Data type', { exact: true });
    await expect(type).toHaveValue('');
    await type.selectOption('tabular');
  }
  await page.getByText('Filter by dimensions', { exact: true }).click();
  for (const dimension of ['rows', 'columns']) {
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

const irisHistory = {
  first_checked_on: '2026-10-01',
  all_time: { reachable: 24, unavailable: 1, unknown: 2 },
  last_30_days: { reachable: 3, unavailable: 1, unknown: 1 },
};

test('shows all-time availability in its own column and recent availability on the detail page', async ({ page }) => {
  await page.route('**/datasets/availability.json', route => route.fulfill({
    json: {
      schema_version: 1,
      index_sha256: catalog.registry.index_sha256,
      checked_at: new Date().toISOString(),
      datasets: { 'uci:iris@1': 'degraded' },
      history: { 'uci:iris@1': irisHistory },
    },
  }));
  await openCatalog(page, '/datasets/?q=iris');
  await expect(table(page).getByRole('columnheader', { name: 'Size', exact: true })).toBeVisible();
  await expect(table(page).getByRole('columnheader', { name: 'Availability', exact: true })).toBeVisible();
  await expect(table(page).getByRole('cell', { name: '96% all time', exact: true })).toBeVisible();
  await expect(page.getByText(/Download locations checked .+ UTC/)).toBeVisible();
  await table(page).getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.getByText('96% all-time availability')).toBeVisible();
  await expect(page.getByText(/24 of 25 conclusive checks succeeded since Oct 1, 2026/)).toBeVisible();
  await expect(page.getByText(/75% over the 30 days ending at the last check/)).toBeVisible();
  await expect(page.getByText(/2 inconclusive checks overall/)).toBeVisible();
  await expect(page.getByText(/Download status.*Reachable with link issues\. Checked .+ UTC/)).toBeVisible();
});

for (const reason of ['stale report', 'different snapshot']) {
  test(`shows unknown latest status with a ${reason}`, async ({ page }) => {
    await page.route('**/datasets/availability.json', route => route.fulfill({
      json: {
        schema_version: 1,
        index_sha256: reason === 'different snapshot' ? 'different' : catalog.registry.index_sha256,
        checked_at: reason === 'stale report' ? '2000-01-01T00:00:00Z' : new Date().toISOString(),
        datasets: { 'uci:iris@1': 'reachable' },
        history: { 'uci:iris@1': irisHistory },
      },
    }));
    await openCatalog(page, '/datasets/?q=iris');
    await expect(page.getByText('Latest download status is unknown for this registry.')).toBeVisible();
    await expect(table(page).locator('[data-availability-id="uci:iris@1"]'))
      .toHaveText(reason === 'stale report' ? '96% all time' : 'Unknown');
  });
}

test('provides catalog navigation, details, and examples without JavaScript', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, baseURL });
  const page = await context.newPage();
  await page.goto('/datasets/');
  const selector = await page.getByRole('link', { name: 'Download the registry selector' }).getAttribute('href');
  const selectorResponse = await page.request.get(new URL(selector, page.url()).href);
  expect(selectorResponse.ok()).toBe(true);
  expect(await selectorResponse.json()).toEqual(catalog.registry);
  await expect(page.locator('main table').getByRole('link')).toHaveCount(defaults.length);
  await page.locator('main table').getByRole('link', { name: 'Iris', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Iris', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Python', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'R', exact: true })).toBeVisible();
  const metadata = await page.getByRole('link', { name: 'complete registry record', exact: true }).getAttribute('href');
  const response = await page.request.get(new URL(metadata, page.url()).href);
  expect(response.ok()).toBe(true);
  expect((await response.json()).name).toBe('iris');
  const publicRecord = await page.request.get('/datasets/uci/iris/1.json');
  expect(publicRecord.ok()).toBe(true);
  expect(await publicRecord.json()).toEqual(await response.json());
  await context.close();
});

test('loads search assets only on the catalog', async ({ page }) => {
  const requests = [];
  page.on('request', request => { requests.push(new URL(request.url()).pathname); });
  await page.goto('/');
  expect(requests).not.toContain('/catalog.js');
  expect(requests).not.toContain('/minisearch.js');
  expect(requests).not.toContain('/datasets/catalog.json');
  expect(requests).not.toContain('/datasets/availability.json');
  await openCatalog(page);
  await expect(results(page)).toHaveCount(defaults.length);
  expect(requests).toContain('/minisearch.js');
});
