export const { mount, mountAvailability } = (() => {
  const assets = new URL('.', import.meta.url);
  const collator = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
  const formatNumber = new Intl.NumberFormat('en-US');
  const checkDate = new Intl.DateTimeFormat('en-US', {
    dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC',
  });
  const checkDay = new Intl.DateTimeFormat('en-US', {
    dateStyle: 'medium', timeZone: 'UTC',
  });
  const percent = new Intl.NumberFormat('en-US', { style: 'percent', maximumFractionDigits: 1 });
  const availabilityLabels = new Map([
    ['reachable', 'Reachable'],
    ['degraded', 'Reachable with link issues'],
    ['unavailable', 'Unavailable'],
    ['unknown', 'Check inconclusive'],
    ['metadata-only', 'Metadata only'],
  ]);
  const maxReportAge = 48 * 60 * 60 * 1000;
  const modalityLabels = { tabular: 'Tabular', graph: 'Graph', hypergraph: 'Hypergraph', array: 'Array' };
  const dimensionLabels = {
    samples: 'Rows', columns: 'Columns',
    nodes: 'Nodes', edges: 'Edges', hyperedges: 'Hyperedges', components: 'Components',
  };
  const dimensionFields = {
    tabular: ['samples', 'columns'],
    graph: ['nodes', 'edges'],
    hypergraph: ['nodes', 'hyperedges'],
    array: ['components'],
  };
  const modalityOf = entry => entry.modality ?? 'tabular';
  let catalogPromise;
  let availabilityPromise;

  const element = (tag, text, className) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const loadCatalog = () => {
    if (!catalogPromise) {
      catalogPromise = Promise.all([
        fetch(new URL('datasets/catalog.json', assets)).then(response => {
          if (!response.ok) throw new Error('Unable to load the dataset catalog.');
          return response.json();
        }),
        import(new URL('minisearch.js', assets).href),
      ]).then(([catalog, { default: MiniSearch }]) => {
        if (catalog.schema_version !== 1) throw new Error('Unsupported dataset catalog.');
        const search = new MiniSearch({
          idField: 'id',
          fields: ['id', 'name', 'title', 'description', 'authors'],
          extractField: (entry, field) => field === 'authors' ? entry.authors.join(' ') : entry[field],
          searchOptions: {
            prefix: true,
            fuzzy: term => term.length > 3 ? 0.2 : false,
            combineWith: 'AND',
            boost: { id: 8, name: 6, title: 4 },
          },
        });
        search.addAll(catalog.datasets);
        return { entries: catalog.datasets, search, indexDigest: catalog.registry.index_sha256 };
      }).catch(error => {
        catalogPromise = undefined;
        throw error;
      });
    }
    return catalogPromise;
  };
  const loadAvailability = async indexDigest => {
    availabilityPromise ??= fetch(new URL('datasets/availability.json', assets), {
      signal: AbortSignal.timeout(10000),
    }).then(response => response.ok ? response.json() : null).catch(() => null);
    const report = await availabilityPromise;
    if (report?.schema_version !== 1 || report.index_sha256 !== indexDigest ||
        !report.datasets || typeof report.datasets !== 'object' || Array.isArray(report.datasets)) return null;
    return Date.parse(report.checked_at) <= Date.now() ? report : null;
  };
  const isRecent = report => report && Date.now() - Date.parse(report.checked_at) <= maxReportAge;
  const availabilityLabel = (report, id) =>
    (isRecent(report) && availabilityLabels.get(report.datasets[id])) || 'Unknown';
  const availabilityScore = counts => {
    if (!counts) return null;
    const conclusive = counts.reachable + counts.unavailable;
    return conclusive > 0 ? percent.format(counts.reachable / conclusive) : null;
  };
  const catalogAvailability = (report, id) => {
    const score = availabilityScore(report?.history?.[id]?.all_time);
    return score ? `${score} all time` : availabilityLabel(report, id);
  };
  const checkedAt = report => `${checkDate.format(Date.parse(report.checked_at))} UTC`;
  const countRange = (dimensions, field) => {
    const values = dimensions.map(dimension => dimension[field]).filter(value => value != null);
    if (!values.length) return 'Unknown';
    const low = Math.min(...values);
    const high = Math.max(...values);
    return low === high ? formatNumber.format(low) : `${formatNumber.format(low)}–${formatNumber.format(high)}`;
  };
  const structureCount = (dimensions, field) => {
    const count = countRange(dimensions, field);
    const label = dimensionLabels[field].toLowerCase();
    return `${count} ${count === '1' ? label.slice(0, -1) : label}`;
  };
  const size = bytes => {
    if (bytes === null) return 'Unknown';
    for (const [unit, scale] of [['GiB', 1024 ** 3], ['MiB', 1024 ** 2], ['KiB', 1024]]) {
      if (bytes >= scale) return `${(bytes / scale).toLocaleString('en-US', { maximumFractionDigits: 1, minimumFractionDigits: 1 })} ${unit}`;
    }
    return `${formatNumber.format(bytes)} B`;
  };

  async function mountAvailability(content, { signal, props: { datasetId, indexDigest } }) {
    const report = await loadAvailability(indexDigest);
    if (signal.aborted) return;
    const summary = report?.history?.[datasetId];
    const allTime = availabilityScore(summary?.all_time);
    const unknown = summary?.all_time?.unknown ?? 0;
    const inconclusive = unknown
      ? `${formatNumber.format(unknown)} inconclusive ${unknown === 1 ? 'check' : 'checks'} overall.`
      : '';
    if (allTime) {
      const { reachable, unavailable } = summary.all_time;
      const firstCheck = checkDay.format(Date.parse(summary.first_checked_on));
      const counts = `${formatNumber.format(reachable)} of ${formatNumber.format(reachable + unavailable)} conclusive checks succeeded since ${firstCheck}.`;
      const headline = element('p');
      headline.append(element('strong', `${allTime} all-time availability`), `. ${counts}`);
      content.append(headline);
      const recent = availabilityScore(summary.last_30_days);
      const recentSummary = recent ? `${recent} over the 30 days ending at the last check.` : '';
      const context = [recentSummary, inconclusive].filter(Boolean).join(' ');
      if (context) content.append(element('p', context, 'catalog-status'));
    } else if (unknown) {
      content.append(element('p', `No conclusive availability checks yet. ${inconclusive}`, 'catalog-status'));
    }
    const status = isRecent(report)
      ? `Download status — ${availabilityLabel(report, datasetId)}. Checked ${checkedAt(report)}.`
      : 'Latest download status is unknown for this registry.';
    content.append(element('p', status, 'catalog-status'));
  }

  async function mount(content, { signal }) {
    const table = content.parentElement.nextElementSibling;
    if (table?.tagName !== 'TABLE') return;
    const status = element('p', undefined, 'catalog-status');
    status.setAttribute('role', 'status');
    let entries, search, indexDigest;
    try {
      ({ entries, search, indexDigest } = await loadCatalog());
    } catch {
      status.textContent = 'Search could not load. Browse the table below, or reload the page to try again.';
      content.append(status);
      return;
    }
    if (signal.aborted) return;

    document.querySelector('main').classList.add('catalog-page');
    table.classList.add('catalog-table');
    table.setAttribute('aria-label', 'Dataset search results');
    let availability;
    const availabilityNote = element('p', undefined, 'catalog-status');
    availabilityNote.textContent = 'Checking download availability…';
    const form = element('form', undefined, 'catalog-filters');
    form.setAttribute('role', 'search');
    form.setAttribute('aria-label', 'Dataset filters');
    const controls = new Map();
    const field = (label, name, input, parent = form) => {
      const wrapper = element('div', undefined, `catalog-field catalog-field-${name}`);
      const caption = element('label', label);
      input.id = `catalog-${name}`;
      caption.htmlFor = input.id;
      wrapper.append(caption, input);
      input.name = name;
      controls.set(name, input);
      parent.append(wrapper);
      return input;
    };
    const select = (label, name, options, parent) => {
      const input = element('select');
      for (const [value, text] of options) {
        const option = element('option', text);
        option.value = value;
        input.append(option);
      }
      return field(label, name, input, parent);
    };
    const values = key => [...new Set(entries.map(entry => entry[key]))].sort(collator.compare);
    const query = field('Search datasets', 'q', element('input'));
    query.type = 'search';
    query.placeholder = 'Name, topic, or author';
    query.autocomplete = 'off';
    const categories = element('div', undefined, 'catalog-categories');
    form.append(categories);
    const modalities = [...new Set(entries.map(modalityOf))];
    const tabularOnly = modalities.length === 1 && modalities[0] === 'tabular';
    const availableFields = [...new Set(modalities.flatMap(modality => dimensionFields[modality]))];
    if (!tabularOnly) {
      select('Data type', 'modality', [
        ['', 'All data types'],
        ...Object.entries(modalityLabels).filter(([modality]) => modalities.includes(modality)),
      ], categories);
    }
    select('Source', 'source', [['', 'All sources'], ...values('source').map(value => [value, value])], categories);
    select('Task', 'task', [['', 'All tasks'], ...[...new Set(entries.flatMap(entry => entry.tasks))].sort().map(value => [value, value]), ['unspecified', 'No task specified']], categories);
    select('Representation', 'storage', [['', 'Any'], ...values('storage').map(value => [value, value])], categories);
    select('License', 'license', [['', 'All licenses'], ...values('license').map(value => [value, value])], categories);
    const sortControl = select('Sort by', 'sort', [
      ['relevance', 'Relevance'], ['name', 'Name (A–Z)'],
      ...availableFields.flatMap(field => [
        [`${field}-asc`, `${dimensionLabels[field]}: low to high`],
        [`${field}-desc`, `${dimensionLabels[field]}: high to low`],
      ]),
      ['size-asc', 'Size: small to large'], ['size-desc', 'Size: large to small'],
    ], categories);
    const advanced = element('details', undefined, 'catalog-dimensions');
    advanced.append(element('summary', 'Filter by dimensions'));
    const ranges = element('div', undefined, 'catalog-ranges');
    advanced.append(ranges);
    const rangeFields = availableFields.flatMap(field => [
      [`min_${field}`, `Minimum ${dimensionLabels[field].toLowerCase()}`],
      [`max_${field}`, `Maximum ${dimensionLabels[field].toLowerCase()}`],
    ]);
    for (const [name, label] of rangeFields) {
      const input = field(label, name, element('input'), ranges);
      input.type = 'number';
      input.min = '0';
      input.max = String(Number.MAX_SAFE_INTEGER);
      input.step = '1';
      input.placeholder = 'Any';
      input.inputMode = 'numeric';
    }
    if (modalities.includes('tabular')) {
      select('Shape', 'shape', [['', 'Any shape'], ['wide', 'More features than rows (p > n)']], ranges);
    }
    form.append(advanced);
    const actions = element('div', undefined, 'catalog-actions');
    if (entries.some(entry => !entry.default)) {
      const versions = field('Include other versions', 'versions', element('input'), actions);
      versions.type = 'checkbox';
      versions.parentElement.prepend(versions);
    }
    const reset = element('button', 'Clear filters');
    reset.type = 'reset';
    actions.append(reset);
    form.append(actions);
    content.append(form, status, availabilityNote);

    const value = name => controls.get(name)?.value || '';
    const number = name => value(name) === '' ? null : Number(value(name));
    const selectedModality = () => tabularOnly ? 'tabular' : value('modality');
    const syncDimensionControls = fields => {
      const active = new Set(fields.flatMap(field => [`min_${field}`, `max_${field}`]));
      if (selectedModality() === 'tabular') active.add('shape');
      for (const [name, input] of controls) {
        if (input.type !== 'number' && name !== 'shape') continue;
        input.parentElement.hidden = input.disabled = !active.has(name);
        if (input.disabled) input.value = '';
      }
      advanced.hidden = !fields.length;
      for (const option of sortControl.options) {
        const [field] = option.value.split('-');
        const available = !availableFields.includes(field) || fields.includes(field);
        option.hidden = option.disabled = !available;
      }
      if (!sortControl.value || sortControl.selectedOptions[0].disabled) sortControl.value = 'relevance';
    };
    const matchingDimensions = (entry, fields) => entry.dimensions.filter(dimension => {
      if (value('task') && (dimension.type || 'unspecified') !== value('task')) return false;
      for (const field of fields) {
        const min = number(`min_${field}`);
        const max = number(`max_${field}`);
        if (min !== null && (dimension[field] == null || dimension[field] < min)) return false;
        if (max !== null && (dimension[field] == null || dimension[field] > max)) return false;
      }
      return value('shape') !== 'wide' || (
        dimension.predictors !== null && dimension.samples !== null && dimension.predictors > dimension.samples
      );
    });
    const restore = () => {
      const params = new URL(location.href).searchParams;
      const savedCount = value => /^\d+$/.test(value) && Number(value) <= Number.MAX_SAFE_INTEGER;
      const tabularLink = !params.has('modality') && (
        params.get('shape') === 'wide' ||
        dimensionFields.tabular.some(field =>
          savedCount(params.get(`min_${field}`)) ||
          savedCount(params.get(`max_${field}`)) ||
          [`${field}-asc`, `${field}-desc`].includes(params.get('sort'))
        )
      );
      for (const [name, input] of controls) {
        const saved = (name === 'modality' && tabularLink ? 'tabular' : params.get(name)) || '';
        if (input.type === 'checkbox') input.checked = saved === '1';
        else if (input.type === 'number') input.value = savedCount(saved) ? saved : '';
        else if (input.tagName === 'SELECT') input.value = Array.from(input.options).some(option => option.value === saved) ? saved : input.options[0].value;
        else input.value = saved;
      }
      advanced.open = [...controls].some(([name, input]) => (name.startsWith('min_') || name.startsWith('max_') || name === 'shape') && input.value !== '');
    };
    const writeUrl = () => {
      const url = new URL(location.href);
      url.searchParams.delete('min_predictors');
      url.searchParams.delete('max_predictors');
      for (const [name, input] of controls) {
        const saved = input.type === 'checkbox' ? (input.checked ? '1' : '') :
          input.type === 'number' && input.value !== '' ? String(input.valueAsNumber) : input.value;
        if (saved && !(name === 'sort' && saved === 'relevance')) url.searchParams.set(name, saved);
        else url.searchParams.delete(name);
      }
      // The documentation router owns the rest of the history entry.
      history.replaceState(history.state, '', url);
    };
    const render = (updateUrl = true) => {
      const modality = selectedModality();
      const fields = dimensionFields[modality] || [];
      syncDimensionControls(fields);
      if (!form.checkValidity()) {
        status.textContent = 'Enter nonnegative whole numbers for dimensions.';
        return;
      }
      for (const field of fields) {
        if (number(`min_${field}`) !== null && number(`max_${field}`) !== null && number(`min_${field}`) > number(`max_${field}`)) {
          const label = dimensionLabels[field].toLowerCase();
          status.textContent = `Minimum ${label} must not exceed maximum ${label}.`;
          return;
        }
      }
      const text = value('q').trim();
      const scores = text ? new Map(search.search(text).map(result => [result.id, result.score])) : null;
      const available = entries.filter(entry => controls.get('versions')?.checked || entry.default);
      const dimensionsByEntry = new Map();
      const matches = available.filter(entry =>
        (!scores || scores.has(entry.id)) &&
        (!modality || modality === modalityOf(entry)) &&
        (!value('source') || value('source') === entry.source) &&
        (!value('storage') || value('storage') === entry.storage) &&
        (!value('license') || value('license') === entry.license)
      ).filter(entry => {
        const dimensions = matchingDimensions(entry, fields);
        dimensionsByEntry.set(entry, dimensions);
        return dimensions.length > 0;
      });
      const sortValue = (entry, field) => {
        if (field === 'size') return entry.download_bytes;
        const values = dimensionsByEntry.get(entry).map(dimension => dimension[field]).filter(value => value != null);
        return values.length ? Math.min(...values) : null;
      };
      matches.sort((a, b) => {
        const sort = value('sort');
        if (sort === 'relevance' && scores) {
          const comparison = scores.get(b.id) - scores.get(a.id);
          if (comparison) return comparison;
        } else if (sort !== 'relevance' && sort !== 'name') {
          const [field, direction] = sort.split('-');
          const left = sortValue(a, field), right = sortValue(b, field);
          if (left === null && right !== null) return 1;
          if (right === null && left !== null) return -1;
          const comparison = (left - right) * (direction === 'desc' ? -1 : 1);
          if (comparison) return comparison;
        }
        return collator.compare(a.title, b.title) || collator.compare(a.id, b.id);
      });
      const head = element('thead');
      const header = element('tr');
      const headers = [
        'Dataset', 'Source', 'Task',
        ...(fields.length ? fields.map(field => dimensionLabels[field]) : ['Structure']),
        'Size', 'Availability', 'License',
      ];
      for (const title of headers) {
        const cell = element('th', title);
        cell.scope = 'col';
        header.append(cell);
      }
      head.append(header);
      const body = element('tbody');
      for (const entry of matches) {
        const dimensions = dimensionsByEntry.get(entry);
        const row = element('tr');
        const title = element('td');
        const link = element('a', entry.title);
        link.href = entry.url;
        title.append(link, element('span', entry.id, 'catalog-id'));
        row.append(title);
        for (const text of [
          entry.source,
          [...new Set(dimensions.map(dimension => dimension.type || 'No task specified'))].join(', '),
          ...(fields.length ? fields.map(field => countRange(dimensions, field)) : [
            dimensionFields[modalityOf(entry)].map(field =>
              structureCount(dimensions, field)
            ).join(' · '),
          ]),
        ]) row.append(element('td', text));
        const availabilityCell = element('td', catalogAvailability(availability, entry.id));
        availabilityCell.dataset.availabilityId = entry.id;
        row.append(element('td', size(entry.download_bytes)), availabilityCell, element('td', entry.license));
        body.append(row);
      }
      if (!matches.length) {
        const row = element('tr');
        const cell = element('td', 'No datasets match these filters. Try fewer filters or a different search.');
        cell.colSpan = headers.length;
        row.append(cell);
        body.append(row);
      }
      table.replaceChildren(head, body);
      status.textContent = `${matches.length} of ${available.length} dataset${controls.get('versions')?.checked ? ' versions' : (available.length === 1 ? '' : 's')}`;
      if (updateUrl) writeUrl();
    };
    form.addEventListener('input', () => render());
    form.addEventListener('submit', event => { event.preventDefault(); render(); });
    form.addEventListener('reset', () => { setTimeout(() => { advanced.open = false; render(); }, 0); });
    const restoreAndRender = () => { restore(); render(false); };
    window.addEventListener('popstate', restoreAndRender, { signal });
    restoreAndRender();
    loadAvailability(indexDigest).then(report => {
      if (signal.aborted) return;
      availability = report;
      availabilityNote.textContent = isRecent(availability)
        ? `Download locations checked ${checkedAt(availability)}. Datamonger verifies the files when you fetch them.`
        : 'Latest download status is unknown for this registry.';
      for (const cell of table.querySelectorAll('[data-availability-id]')) {
        cell.textContent = catalogAvailability(availability, cell.dataset.availabilityId);
      }
    });
  }
  return { mount, mountAvailability };
})();
