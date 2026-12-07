// Gerrit loads this file as a classic script that shares its globals with other plugins, so it
// keeps to its own scope and uses the string values of the checks API's enums instead of imports.
(() => {
  const STATUSES = {
    queued: 'SCHEDULED',
    in_progress: 'RUNNING',
    completed: 'COMPLETED',
  };

  const CATEGORIES = {
    succeeded: 'SUCCESS',
    unsupported_system: 'INFO',
    cancelled: 'WARNING',
    aborted: 'WARNING',
  };

  const POLL_MS = 15_000;

  /** Shows the circus evaluations and builds of patch sets on the Checks tab. */
  class CircusChecksProvider {
    constructor(plugin) {
      this.plugin = plugin;
    }

    async fetch(change) {
      const path =
        `/changes/${encodeURIComponent(change.repo)}~${change.changeNumber}` +
        `/revisions/${change.patchsetNumber}` +
        `/${encodeURIComponent(this.plugin.getPluginName())}~ci-runs`;
      let runs;
      try {
        runs = (await this.plugin.restApi().get(path)) ?? [];
      } catch (e) {
        return {responseCode: 'ERROR', errorMessage: String(e)};
      }
      return {
        responseCode: 'OK',
        runs: runs.map(run => toCheckRun(change, run)),
      };
    }
  }

  function toCheckRun(change, run) {
    const completed = run.status === 'completed';
    return {
      change: change.changeNumber,
      patchset: change.patchsetNumber,
      checkName: run.name,
      checkDescription: run.description,
      checkLink: run.url,
      labelName: run.label,
      status: STATUSES[run.status] ?? 'RUNNABLE',
      statusLink: run.url,
      startedTimestamp: run.started_at ? new Date(run.started_at) : undefined,
      finishedTimestamp: run.completed_at ? new Date(run.completed_at) : undefined,
      results: completed
        ? [
            {
              category: CATEGORIES[run.conclusion ?? ''] ?? 'ERROR',
              summary: (run.conclusion ?? 'completed').replaceAll('_', ' '),
              message: run.log ? '```\n' + run.log.replaceAll('```', "'''") + '\n```' : undefined,
              tags: (run.tags ?? []).map(name => ({name})),
              links: linksOf(run),
            },
          ]
        : [],
    };
  }

  function linksOf(run) {
    const links = [];
    if (run.log_url) links.push({url: run.log_url, tooltip: 'Log', primary: true, icon: 'code'});
    if (run.url) {
      links.push({url: run.url, tooltip: 'circus', primary: !run.log_url, icon: 'external'});
    }
    return links;
  }

  const STYLE = `
    :host {
      display: block;
      padding: var(--spacing-l) var(--spacing-xl);
      font-family: var(--font-family);
      font-size: var(--font-size-normal);
      color: var(--primary-text-color);
    }
    h1 {
      font-size: var(--font-size-h1);
      font-weight: var(--font-weight-h1);
      margin: 0 0 var(--spacing-l);
    }
    table {
      border-collapse: collapse;
      width: 100%;
    }
    th,
    td {
      border-bottom: 1px solid var(--border-color);
      padding: var(--spacing-s) var(--spacing-m);
      text-align: left;
      vertical-align: top;
    }
    th {
      color: var(--deemphasized-text-color);
      font-weight: var(--font-weight-bold);
    }
    a {
      color: var(--link-color);
      text-decoration: none;
    }
    .run {
      display: block;
      white-space: nowrap;
    }
    .status {
      border-radius: var(--border-radius);
      display: inline-block;
      font-size: var(--font-size-small);
      margin-right: var(--spacing-s);
      min-width: 6em;
      padding: 0 var(--spacing-s);
    }
    .queued {
      background: var(--warning-background);
    }
    .in_progress {
      background: var(--info-background);
    }
    .succeeded {
      background: var(--success-background);
    }
    .failed {
      background: var(--error-background);
    }
    .empty {
      color: var(--deemphasized-text-color);
    }
  `;

  /** Lists the patch sets whose circus evaluations or builds are queued or running. */
  class GrCircusCiQueue extends HTMLElement {
    connectedCallback() {
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      document.title = 'CI';
      this.render();
      this.load();
      this.timer = window.setInterval(() => this.load(), POLL_MS);
    }

    disconnectedCallback() {
      window.clearInterval(this.timer);
    }

    async load() {
      try {
        const path = `/config/server/${encodeURIComponent(this.plugin.getPluginName())}~ci-queue`;
        this.queue = (await this.plugin.restApi().get(path)) ?? [];
        this.error = undefined;
      } catch (e) {
        this.error = String(e);
      }
      this.render();
    }

    render() {
      const root = this.shadowRoot;
      root.replaceChildren(el('style', {}, STYLE), el('h1', {}, 'CI'));
      if (this.error) {
        root.append(el('p', {class: 'empty'}, `Cannot load the queue: ${this.error}`));
      }
      if (!this.queue) {
        root.append(el('p', {class: 'empty'}, 'Loading'));
        return;
      }
      if (this.queue.length === 0) {
        root.append(el('p', {class: 'empty'}, 'No evaluations or builds are queued or running.'));
        return;
      }
      const head = el(
        'tr',
        {},
        ...['Change', 'Subject', 'Owner', 'Checks'].map(name => el('th', {}, name)),
      );
      root.append(
        el(
          'table',
          {},
          el('thead', {}, head),
          el('tbody', {}, ...this.queue.map(entry => renderEntry(entry))),
        ),
      );
    }
  }

  function renderEntry(entry) {
    const url = `/c/${encodeURIComponent(entry.project)}/+/${entry.change}/${entry.patch_set}`;
    const pending = entry.runs.filter(run => run.conclusion !== 'succeeded');
    const passed = entry.runs.length - pending.length;
    const checks = el('td', {}, ...pending.map(run => renderRun(run)));
    if (passed > 0) {
      const status = el('span', {class: 'status succeeded'}, `${passed} passed`);
      checks.append(el('span', {class: 'run'}, status));
    }
    return el(
      'tr',
      {},
      el('td', {}, el('a', {href: url}, `${entry.change},${entry.patch_set}`)),
      el('td', {}, el('a', {href: url}, entry.subject)),
      el('td', {}, entry.owner ?? ''),
      checks,
    );
  }

  function renderRun(run) {
    const state = run.status === 'completed' ? (run.conclusion ?? 'completed') : run.status;
    const tone = ['queued', 'in_progress', 'succeeded'].includes(state) ? state : 'failed';
    const name = run.url ? el('a', {href: run.url, target: '_blank'}, run.name) : run.name;
    const since =
      run.started_at && run.status !== 'completed' ? ` · ${elapsed(run.started_at)}` : '';
    return el(
      'span',
      {class: 'run'},
      el('span', {class: `status ${tone}`}, state.replaceAll('_', ' ')),
      name,
      since,
    );
  }

  function el(tag, attributes, ...children) {
    const element = document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
    element.append(...children);
    return element;
  }

  function elapsed(since) {
    const seconds = Math.max(0, Math.round((Date.now() - Date.parse(since)) / 1000));
    return seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
  }

  customElements.define('gr-circus-ci-queue', GrCircusCiQueue);

  window.Gerrit.install(plugin => {
    plugin.checks().register(new CircusChecksProvider(plugin), {fetchPollingIntervalSeconds: 30});
    plugin.screen('ci', 'gr-circus-ci-queue');
  });
})();
