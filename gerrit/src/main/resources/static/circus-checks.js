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
        runs: runs.map(run => toCheckRun(this.plugin, change, run)),
      };
    }
  }

  function toCheckRun(plugin, change, run) {
    const completed = run.status === 'completed';
    const rerun = {
      name: 'Rerun',
      tooltip: 'Rerun the failed builds of this evaluation',
      primary: true,
      callback: () => rerunCheck(plugin, change, run.name),
    };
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
      actions: run.rerunnable ? [rerun] : [],
      results: completed
        ? [
            {
              category: CATEGORIES[run.conclusion ?? ''] ?? 'ERROR',
              summary: summaryOf(run),
              message: run.log ? messageOf(run.log) : undefined,
              tags: (run.tags ?? []).map(name => ({name})),
              links: linksOf(run),
            },
          ]
        : [],
    };
  }

  async function rerunCheck(plugin, change, check) {
    const path =
      `/changes/${encodeURIComponent(change.repo)}~${change.changeNumber}` +
      `/revisions/${change.patchsetNumber}` +
      `/${encodeURIComponent(plugin.getPluginName())}~ci-rerun`;
    // An error callback keeps Gerrit from opening its error dialog, so the toast says why.
    let response;
    try {
      response = await plugin.restApi().fetch('POST', path, {check}, () => {});
    } catch (e) {
      return {message: `Cannot rerun ${check}: ${e.message}`};
    }
    if (response.ok) return {message: `Rerunning ${check}`, shouldReload: true};
    return {message: `Cannot rerun ${check}: ${(await response.text()).trim()}`};
  }

  function summaryOf(run) {
    const conclusion = (run.conclusion ?? 'completed').replaceAll('_', ' ');
    const took = durationOf(run.started_at, run.completed_at);
    return took ? `${conclusion} in ${took}` : conclusion;
  }

  function durationOf(start, end) {
    if (!start || !end) return '';
    const seconds = Math.round((new Date(end) - new Date(start)) / 1000);
    if (!(seconds >= 0)) return '';
    const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
    return h ? `${h}h ${m}m` : m ? `${m}m ${s}s` : `${s}s`;
  }

  // Gerrit previews a collapsed result with the message's raw text, and gr-circus-result shows
  // the log when it expands, so the message is the line that says what went wrong.
  function messageOf(log) {
    const lines = log.split('\n');
    const lead =
      lines.find(line => line.startsWith('error:')) ?? lines.findLast(line => line.trim()) ?? '';
    return lead.trim().replace(/\/nix\/store\/[0-9a-z]{32}-/g, '');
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
    a {
      color: var(--link-color);
      text-decoration: none;
    }
    .empty {
      color: var(--deemphasized-text-color);
    }
    .entry {
      border-bottom: 1px solid var(--border-color);
      max-width: 1200px;
    }
    summary {
      align-items: center;
      cursor: pointer;
      display: flex;
      gap: var(--spacing-m);
      list-style: none;
      padding: 6px var(--spacing-s);
    }
    summary::-webkit-details-marker {
      display: none;
    }
    summary:hover {
      background: var(--hover-background-color);
    }
    .chevron {
      color: var(--deemphasized-text-color);
      transition: transform 0.1s;
    }
    .chevron.hidden {
      visibility: hidden;
    }
    details[open] .chevron {
      transform: rotate(90deg);
    }
    .subject {
      color: var(--primary-text-color);
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .muted {
      color: var(--deemphasized-text-color);
      white-space: nowrap;
    }
    .spacer {
      flex: 1;
    }
    .time {
      font-variant-numeric: tabular-nums;
      min-width: 9em;
      text-align: right;
    }
    .progress {
      background: var(--border-color);
      border-radius: 2px;
      display: flex;
      height: 4px;
      overflow: hidden;
      width: 96px;
    }
    .progress .succeeded { background: var(--success-foreground, #4caf72); }
    .progress .failed { background: var(--error-foreground, #e8615a); }
    .progress .running { background: var(--link-color, #8ab4f8); }
    .body {
      display: grid;
      gap: var(--spacing-m);
      grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
      padding: var(--spacing-xs, 4px) var(--spacing-s) var(--spacing-l) 52px;
    }
    .lane {
      border: 1px solid var(--border-color);
      border-radius: 6px;
      padding: var(--spacing-s) 0;
    }
    .lane h4 {
      align-items: baseline;
      color: var(--deemphasized-text-color);
      display: flex;
      font-size: 11px;
      font-weight: 500;
      letter-spacing: 0.06em;
      margin: 0 0 2px;
      padding: 0 var(--spacing-m);
      text-transform: uppercase;
    }
    .lane h4 .count {
      font-variant-numeric: tabular-nums;
      letter-spacing: 0;
      margin-left: auto;
    }
    .check {
      align-items: center;
      color: var(--primary-text-color);
      display: flex;
      gap: 6px;
      line-height: 24px;
      padding: 0 var(--spacing-m);
    }
    a.check:hover {
      background: var(--hover-background-color);
    }
    .check .name {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .check.succeeded .name,
    .check.pending .name {
      color: var(--deemphasized-text-color);
    }
    .check.failed .name {
      color: var(--error-foreground, #e8615a);
    }
    .check .muted {
      font-size: 11px;
      font-variant-numeric: tabular-nums;
      margin-left: auto;
    }
    .icon {
      flex: none;
      font-family: 'Material Symbols Outlined';
      font-size: 15px;
      font-variation-settings: 'FILL' 1;
      line-height: 1;
    }
  `;

  /** Lists the patch sets whose circus evaluations or builds are queued or running. */
  class GrCircusCiQueue extends HTMLElement {
    connectedCallback() {
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      document.title = 'CI';
      this.open = new Set();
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
      root.append(...this.queue.map(entry => renderEntry(entry, this.open)));
    }
  }

  // The graph's node states, which the icons and the progress bar are keyed by.
  function stateOf(run) {
    if (run.status === 'queued') return 'pending';
    if (run.status === 'in_progress') return 'running';
    return ['succeeded', 'unsupported_system'].includes(run.conclusion) ? 'succeeded' : 'failed';
  }

  const STATE_ORDER = ['failed', 'running', 'pending', 'succeeded'];

  function renderEntry(entry, open) {
    // A release project's branch or tag has no change, so it links to its first run on circus.
    const url = entry.ref
      ? entry.runs[0]?.url
      : `/c/${encodeURIComponent(entry.project)}/+/${entry.change}/${entry.patch_set}`;
    const key = entry.ref ?? `${entry.change},${entry.patch_set}`;
    const evaluation = entry.runs.find(run => run.label);
    const builds = entry.runs.filter(run => !run.label);
    const checks = builds.filter(run => run.lane);
    const counts = Object.fromEntries(STATE_ORDER.map(state => [state, 0]));
    for (const run of checks) counts[stateOf(run)]++;

    const byLane = new Map((entry.lanes ?? []).map(lane => [lane, []]));
    // A dependency matters here only while it builds or once it failed, and the graph has the rest.
    for (const run of builds) {
      if (!run.lane && !['running', 'failed'].includes(stateOf(run))) continue;
      const lane = run.lane ?? 'dependencies';
      if (!byLane.has(lane)) byLane.set(lane, []);
      byLane.get(lane).push(run);
    }
    const progress = el('span', {class: 'progress'});
    for (const state of ['succeeded', 'failed', 'running']) {
      if (counts[state]) progress.append(el('span', {class: state, style: `flex: ${counts[state]}`}));
    }
    if (counts.pending) progress.append(el('span', {style: `flex: ${counts.pending}`}));
    const overall = STATE_ORDER.find(state => counts[state]) ?? 'running';
    const since = evaluation?.started_at ? ` · ${elapsed(evaluation.started_at)}` : '';
    const done = checks.length ? `${counts.succeeded}/${checks.length}` : 'evaluating';

    const details = el('details', {class: 'entry'});
    details.open = open.has(key);
    details.addEventListener('toggle', () => (details.open ? open.add(key) : open.delete(key)));
    details.append(
      el(
        'summary',
        {},
        el('span', {class: `icon chevron${checks.length ? '' : ' hidden'}`}, 'chevron_right'),
        iconOf(overall === 'succeeded' ? 'running' : overall),
        el('a', {href: url}, key),
        el('a', {class: 'subject', href: url}, entry.subject),
        el('span', {class: 'muted'}, entry.owner ?? ''),
        el('span', {class: 'spacer'}),
        checks.length ? progress : '',
        el('span', {class: 'muted time'}, `${done}${since}`),
      ),
    );

    const body = el('div', {class: 'body'});
    for (const [lane, runs] of byLane) {
      if (runs.length === 0) continue;
      const passed = runs.filter(run => stateOf(run) === 'succeeded').length;
      body.append(
        el(
          'section',
          {class: 'lane'},
          el('h4', {}, lane, el('span', {class: 'count'}, `${passed}/${runs.length}`)),
          ...renderChecks(runs),
        ),
      );
    }
    if (checks.length) details.append(body);
    return details;
  }

  // A lane names its checks without the system its title already gives.
  function renderChecks(runs) {
    const sorted = [...runs].sort(
      (a, b) =>
        STATE_ORDER.indexOf(stateOf(a)) - STATE_ORDER.indexOf(stateOf(b)) ||
        a.name.localeCompare(b.name),
    );
    return sorted.map(run => {
      const state = stateOf(run);
      const name = run.name.replace(/^drv:[0-9a-z]{32}-/, '').replace(/^[a-z0-9_]+-(linux|darwin)\./, '');
      const title = `${run.description ?? run.name}\n${(run.conclusion ?? run.status).replaceAll('_', ' ')}`;
      const check = el(
        'a',
        {class: `check ${state}`, href: run.log_url ?? run.url, title},
        iconOf(state),
        el('span', {class: 'name'}, name),
      );
      if (state === 'running' && run.started_at) check.append(el('span', {class: 'muted'}, elapsed(run.started_at)));
      return check;
    });
  }

  function iconOf(state) {
    const [icon, color] = NODE_ICONS[state] ?? ['error', 'var(--error-foreground, #e8615a)'];
    return el('span', {class: 'icon', style: `color: ${color}`}, icon);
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

  const LOG_STYLE = `
    :host {
      display: block;
      padding: var(--spacing-l) var(--spacing-xl);
      font-family: var(--font-family);
      font-size: var(--font-size-normal);
      color: var(--primary-text-color);
      --fg0: #24292f; --fg1: #cf222e; --fg2: #116329; --fg3: #9a6700;
      --fg4: #0550ae; --fg5: #8250df; --fg6: #1b7c83; --fg7: #6e7781;
      --fg8: #57606a; --fg9: #a40e26; --fg10: #1a7f37; --fg11: #633c01;
      --fg12: #218bff; --fg13: #a475f9; --fg14: #3192aa; --fg15: #8c959f;
    }
    :host(.dark) {
      --fg0: #484f58; --fg1: #ff7b72; --fg2: #3fb950; --fg3: #d29922;
      --fg4: #58a6ff; --fg5: #bc8cff; --fg6: #39c5cf; --fg7: #b1bac4;
      --fg8: #6e7681; --fg9: #ffa198; --fg10: #56d364; --fg11: #e3b341;
      --fg12: #79c0ff; --fg13: #d2a8ff; --fg14: #56d4dd; --fg15: #ffffff;
    }
    header {
      align-items: baseline;
      display: flex;
      flex-wrap: wrap;
      gap: var(--spacing-m);
      margin-bottom: var(--spacing-m);
    }
    h1 {
      font-size: var(--font-size-h1);
      font-weight: var(--font-weight-h1);
      margin: 0;
    }
    a {
      color: var(--link-color);
      text-decoration: none;
    }
    .status {
      border-radius: var(--border-radius);
      font-size: var(--font-size-small);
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
    .empty,
    .times {
      color: var(--deemphasized-text-color);
    }
    .times {
      margin: 0 0 var(--spacing-s);
    }
    .log {
      background: var(--background-color-secondary);
      border: 1px solid var(--border-color);
      border-radius: var(--border-radius);
      counter-reset: line;
      font-family: var(--monospace-font-family);
      font-size: var(--font-size-mono);
      line-height: var(--line-height-mono);
      overflow: auto;
      padding: var(--spacing-s) 0;
    }
    .l {
      min-height: var(--line-height-mono);
      padding-right: var(--spacing-m);
      white-space: pre;
    }
    .l::before {
      color: var(--deemphasized-text-color);
      content: counter(line);
      counter-increment: line;
      display: inline-block;
      margin-right: var(--spacing-m);
      min-width: 5ch;
      text-align: right;
      user-select: none;
    }
    .l.target {
      background: var(--error-background);
    }
    :host(.inline) {
      padding: 0;
    }
    :host(.inline) .log {
      max-height: 24em;
    }
    .b { font-weight: bold; }
    .d { opacity: 0.7; }
    .i { font-style: italic; }
    .u { text-decoration: underline; }
  `;

  const LOG_PATH = /\/x\/[^/]+\/log\/(\d+)\/(\d+)\/([0-9a-fA-F-]{36})\/?$/;
  const ERROR_LINE = /^\s*error(\[|:)/i;

  /** Shows the full log of a circus build of a patch set, with its colors. */
  class GrCircusLog extends HTMLElement {
    connectedCallback() {
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      this.onResize = () => this.fit();
      window.addEventListener('resize', this.onResize);
      this.load();
    }

    disconnectedCallback() {
      window.removeEventListener('resize', this.onResize);
    }

    async load() {
      const root = this.shadowRoot;
      root.replaceChildren(el('style', {}, LOG_STYLE), el('p', {class: 'empty'}, 'Loading'));
      const path = LOG_PATH.exec(window.location.pathname);
      if (!path) {
        root.lastChild.textContent = 'This is not the address of a build log.';
        return;
      }
      const [, change, patchset, build] = path;
      const name = encodeURIComponent(this.plugin.getPluginName());
      const revision = `/changes/${change}/revisions/${patchset}`;
      const raw = `${revision}/${name}~log?build=${build}`;
      document.title = 'Log';
      let runs;
      let text;
      try {
        text = await logText(`${raw}&ansi`);
        runs = (await this.plugin.restApi().get(`${revision}/${name}~ci-runs`)) ?? [];
      } catch (e) {
        root.lastChild.textContent = `Cannot load the log: ${e}`;
        return;
      }
      const run = runs.find(r => r.log_url?.endsWith(`/${build}`)) ?? {name: build};
      document.title = `${run.name} log`;
      const state = run.status === 'completed' ? (run.conclusion ?? 'completed') : run.status;
      const tone = ['queued', 'in_progress', 'succeeded'].includes(state) ? state : 'failed';
      const base = window.CANONICAL_PATH ?? '';
      const header = el(
        'header',
        {},
        el('h1', {}, run.name),
        state ? el('span', {class: `status ${tone}`}, state.replaceAll('_', ' ')) : '',
        el('a', {href: `${base}/c/${change}/${patchset}`}, `Change ${change},${patchset}`),
        el('a', {href: `${base}${raw}`, target: '_blank'}, 'Raw log'),
        run.url ? el('a', {href: run.url, target: '_blank'}, 'circus') : '',
      );
      this.log = logOf(text);
      this.classList.toggle('dark', isDark());
      root.replaceChildren(el('style', {}, LOG_STYLE), header, this.log);
      this.fit();
      scrollToError(this.log, tone === 'failed');
    }

    fit() {
      if (!this.log) return;
      const top = this.log.getBoundingClientRect().top;
      this.log.style.height = `${Math.max(200, window.innerHeight - top - 16)}px`;
    }
  }

  /** Shows the log of a circus result in its expanded row on the Checks tab, with its colors. */
  class GrCircusResult extends HTMLElement {
    set result(result) {
      if (result === this.current) return;
      this.current = result;
      this.load();
    }

    async load() {
      const result = this.current;
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      const root = this.shadowRoot;
      const path = (result?.links ?? [])
        .map(link => LOG_PATH.exec(new URL(link.url, window.location.href).pathname))
        .find(Boolean);
      if (!path) {
        root.replaceChildren(el('pre', {}, result?.message ?? ''));
        return;
      }
      const [, change, patchset, build] = path;
      const name = encodeURIComponent(this.plugin.getPluginName());
      const raw = `/changes/${change}/revisions/${patchset}/${name}~log?build=${build}&ansi`;
      root.replaceChildren(el('style', {}, LOG_STYLE), el('p', {class: 'empty'}, 'Loading'));
      let text;
      try {
        text = await logText(raw);
      } catch (e) {
        root.lastChild.textContent = `Cannot load the log: ${e}`;
        return;
      }
      if (result !== this.current) return;
      const log = logOf(text);
      this.classList.add('inline');
      this.classList.toggle('dark', isDark());
      root.replaceChildren(el('style', {}, LOG_STYLE), timesOf(result), log);
      scrollToError(log, result.category === 'ERROR');
    }
  }

  // Gerrit hands the expanded row its run's fields along with the result's.
  function timesOf(result) {
    const at = time => time.toLocaleString([], {dateStyle: 'medium', timeStyle: 'short'});
    const parts = [];
    if (result.startedTimestamp) parts.push(`Started ${at(result.startedTimestamp)}`);
    if (result.finishedTimestamp) parts.push(`finished ${at(result.finishedTimestamp)}`);
    const took = durationOf(result.startedTimestamp, result.finishedTimestamp);
    if (took) parts.push(`took ${took}`);
    return el('p', {class: 'times'}, parts.join(', '));
  }

  // The plugin REST API answers a failed request with Gerrit's error dialog and consumes the
  // body, so a missing log would interrupt the page instead of showing in place.
  async function logText(path) {
    const response = await fetch(`${window.CANONICAL_PATH ?? ''}${path}`, {
      credentials: 'same-origin',
    });
    const text = await response.text();
    if (!response.ok) throw new Error(text.trim() || `HTTP ${response.status}`);
    return text;
  }

  function logOf(text) {
    const lines = text.endsWith('\n') ? text.slice(0, -1).split('\n') : text.split('\n');
    const log = el('div', {class: 'log'});
    log.innerHTML = ansiToHtml(lines)
      .map(line => `<div class="l">${line}</div>`)
      .join('');
    return log;
  }

  function scrollToError(log, failed) {
    const target = failed
      ? [...log.children].findIndex(line => ERROR_LINE.test(line.textContent))
      : -1;
    if (target >= 0) {
      const line = log.children[target];
      line.classList.add('target');
      log.scrollTop = line.offsetTop - log.clientHeight / 3;
    } else {
      log.scrollTop = log.scrollHeight;
    }
  }

  function isDark() {
    const rgb = getComputedStyle(document.body).backgroundColor.match(/\d+/g);
    if (!rgb) return false;
    const [r, g, b] = rgb.map(Number);
    return 0.299 * r + 0.587 * g + 0.114 * b < 128;
  }

  const PLAIN_STYLE = {fg: null, bg: null, b: false, d: false, i: false, u: false};
  const ESCAPES = {'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'};
  // CSI sequences, of which only SGR (ending in m) changes how text looks.
  const CSI = /\x1b\[([0-9;:?]*)[ -/]*([@-~])/g;

  function escape(text) {
    return text.replace(/[&<>"]/g, c => ESCAPES[c]).replace(/[\x00-\x08\x0b-\x1f\x7f]/g, '');
  }

  /** Returns the lines as HTML, with the colors and weights that their SGR sequences set. */
  function ansiToHtml(lines) {
    const style = {...PLAIN_STYLE};
    return lines.map(line => {
      let out = '';
      let last = 0;
      for (const match of line.matchAll(CSI)) {
        out += styled(escape(line.slice(last, match.index)), style);
        if (match[2] === 'm') applySgr(style, match[1]);
        last = match.index + match[0].length;
      }
      return out + styled(escape(line.slice(last)), style);
    });
  }

  function styled(html, style) {
    if (!html) return '';
    const classes = ['b', 'd', 'i', 'u'].filter(flag => style[flag]);
    const css = [];
    if (style.fg !== null) css.push(`color:${colorOf(style.fg)}`);
    if (style.bg !== null) css.push(`background:${colorOf(style.bg)}`);
    if (classes.length === 0 && css.length === 0) return html;
    const attributes = [
      classes.length ? `class="${classes.join(' ')}"` : '',
      css.length ? `style="${css.join(';')}"` : '',
    ];
    return `<span ${attributes.join(' ')}>${html}</span>`;
  }

  function colorOf(color) {
    return typeof color === 'number' ? `var(--fg${color})` : color;
  }

  function applySgr(style, params) {
    const codes = params === '' ? [0] : params.split(/[;:]/).map(Number);
    for (let i = 0; i < codes.length; i++) {
      const code = codes[i];
      if (code === 0) Object.assign(style, PLAIN_STYLE);
      else if (code === 1) style.b = true;
      else if (code === 2) style.d = true;
      else if (code === 3) style.i = true;
      else if (code === 4) style.u = true;
      else if (code === 22) style.b = style.d = false;
      else if (code === 23) style.i = false;
      else if (code === 24) style.u = false;
      else if (code >= 30 && code <= 37) style.fg = code - 30;
      else if (code === 39) style.fg = null;
      else if (code >= 40 && code <= 47) style.bg = code - 40;
      else if (code === 49) style.bg = null;
      else if (code >= 90 && code <= 97) style.fg = code - 90 + 8;
      else if (code >= 100 && code <= 107) style.bg = code - 100 + 8;
      else if (code === 38 || code === 48) {
        let color = null;
        if (codes[i + 1] === 5) {
          color = color256(codes[i + 2]);
          i += 2;
        } else if (codes[i + 1] === 2) {
          color = `rgb(${codes[i + 2]},${codes[i + 3]},${codes[i + 4]})`;
          i += 4;
        }
        if (code === 38) style.fg = color;
        else style.bg = color;
      }
    }
  }

  function color256(index) {
    if (!(index >= 0 && index <= 255)) return null;
    if (index < 16) return index;
    if (index >= 232) {
      const gray = 8 + (index - 232) * 10;
      return `rgb(${gray},${gray},${gray})`;
    }
    const level = v => (v ? 55 + v * 40 : 0);
    const cube = index - 16;
    const [r, g, b] = [Math.floor(cube / 36), Math.floor(cube / 6) % 6, cube % 6].map(level);
    return `rgb(${r},${g},${b})`;
  }

  const GRAPH_STYLE = `
    :host { display: block; flex: 1 1 auto; min-width: 0; overflow-x: auto;
      padding: var(--spacing-l, 12px) var(--spacing-xl, 16px); }
    .empty { color: var(--deemphasized-text-color); }
    h3 { margin: 0 0 var(--spacing-m, 8px); font-weight: var(--font-weight-normal, 400); }
    h3 a { color: inherit; }
    h3 span { color: var(--deemphasized-text-color); margin-left: 12px; font-size: var(--font-size-small, 12px); }
    .graph { position: relative; margin-bottom: var(--spacing-xl, 16px); }
    .lane { position: absolute; left: 0; right: 0; border-top: 1px solid var(--border-color); }
    .lane span { position: absolute; left: 4px; top: 6px; color: var(--deemphasized-text-color);
      font-size: 11px; text-transform: uppercase; letter-spacing: .06em; }
    a.node { position: absolute; height: 30px; box-sizing: border-box; display: flex; align-items: center;
      gap: 6px; padding: 0 8px; background: var(--background-color-secondary);
      border: 1px solid var(--border-color); border-radius: 4px;
      white-space: nowrap; text-decoration: none; color: var(--primary-text-color); }
    a.node:hover { background: var(--hover-background-color); border-color: var(--link-color); }
    a.node.failed { border-color: var(--error-foreground, #e8615a); }
    a.node.cached .name { color: var(--deemphasized-text-color); }
    a.node .name { overflow: hidden; text-overflow: ellipsis; }
    a.node .time { margin-left: auto; color: var(--deemphasized-text-color); font-size: 11px;
      font-variant-numeric: tabular-nums; }
    .icon { font-family: 'Material Symbols Outlined'; font-size: 16px; line-height: 1; flex: none;
      font-variation-settings: 'FILL' 1; }
    svg { position: absolute; left: 0; top: 0; pointer-events: none; }
    path { fill: none; stroke: var(--border-color); stroke-width: 1.4; }
    path.hot { stroke: var(--link-color); stroke-width: 2; }
  `;

  const NODE_ICONS = {
    succeeded: ['check_circle', 'var(--success-foreground, #4caf72)'],
    running: ['timelapse', 'var(--link-color, #8ab4f8)'],
    pending: ['schedule', 'var(--deemphasized-text-color, #7c7f86)'],
  };
  const COL_W = 236;
  const NODE_W = 210;
  const ROW_H = 38;
  const LANE_PAD = 26;

  /** Draws the builds of a patch set's evaluations as a graph in place of the Checks runs list. */
  class GrCircusGraph extends HTMLElement {
    set change(change) {
      this.changeNum = change;
      this.reload();
    }

    set patchset(patchset) {
      this.patchsetNum = patchset;
      this.reload();
    }

    connectedCallback() {
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      this.reload();
    }

    disconnectedCallback() {
      window.clearTimeout(this.timer);
    }

    reload() {
      window.clearTimeout(this.timer);
      if (!this.shadowRoot || !this.changeNum || !this.patchsetNum) return;
      this.load();
    }

    async load() {
      const name = encodeURIComponent(this.plugin.getPluginName());
      const path = `/changes/${this.changeNum}/revisions/${this.patchsetNum}/${name}~ci-graph`;
      let graph;
      try {
        graph = await this.plugin.restApi().get(path);
      } catch (e) {
        this.shadowRoot.replaceChildren(el('style', {}, GRAPH_STYLE), el('p', {class: 'empty'}, `Cannot load the builds: ${e}`));
        return;
      }
      const evaluations = graph?.evaluations ?? [];
      const root = this.shadowRoot;
      root.replaceChildren(el('style', {}, GRAPH_STYLE));
      if (evaluations.length === 0) {
        root.append(el('p', {class: 'empty'}, 'circus has not evaluated this patch set.'));
      }
      for (const evaluation of evaluations) root.append(...renderGraph(evaluation, graph?.lanes ?? []));
      const busy = evaluations.some(e => e.nodes.some(n => n.status === 'pending' || n.status === 'running'));
      if (busy) this.timer = window.setTimeout(() => this.load(), POLL_MS);
    }
  }

  function renderGraph(evaluation, lanes) {
    const nodes = new Map(evaluation.nodes.map(node => [node.id, {...node, kids: []}]));
    for (const node of nodes.values()) {
      for (const dep of node.depends_on ?? []) nodes.get(dep)?.kids.push(node.id);
    }
    const isDependency = node => node.job.startsWith('drv:');
    const label = node =>
      isDependency(node)
        ? node.job.slice(4).replace(/^[0-9a-z]{32}-/, '')
        : node.system && node.job.startsWith(`${node.system}.`)
          ? node.job.slice(node.system.length + 1)
          : node.job;

    const laneMemo = new Map();
    const laneOf = node => {
      if (laneMemo.has(node.id)) return laneMemo.get(node.id);
      let lane;
      if (!isDependency(node)) {
        lane = node.lane;
      } else {
        const dependents = new Set(node.kids.map(kid => laneOf(nodes.get(kid))));
        lane = dependents.size === 1 ? [...dependents][0] : 'shared';
      }
      laneMemo.set(node.id, lane);
      return lane;
    };
    const heights = new Map();
    const height = node => {
      if (!heights.has(node.id)) {
        heights.set(node.id, node.kids.length ? 1 + Math.max(...node.kids.map(kid => height(nodes.get(kid)))) : 0);
      }
      return heights.get(node.id);
    };
    const durationOf = node => {
      if (node.status === 'succeeded' && !node.started_at) return 'cached';
      if (!node.started_at) return '';
      const end = node.completed_at ? Date.parse(node.completed_at) : Date.now();
      const seconds = Math.max(0, Math.round((end - Date.parse(node.started_at)) / 1000));
      return seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
    };

    const order = [...lanes];
    for (const node of nodes.values()) if (!order.includes(laneOf(node))) order.push(laneOf(node));
    const box = el('div', {class: 'graph'});
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    box.append(svg);
    const positions = new Map();
    let top = 0;
    let width = 0;
    for (const lane of order) {
      const members = [...nodes.values()].filter(node => laneOf(node) === lane);
      if (members.length === 0) continue;
      const deepest = Math.max(...members.map(height));
      const columns = new Map();
      for (const node of members) {
        const column = deepest - height(node);
        if (!columns.has(column)) columns.set(column, []);
        columns.get(column).push(node);
      }
      const row = el('div', {class: 'lane'}, el('span', {}, lane));
      row.style.top = `${top}px`;
      box.append(row);
      for (const [column, list] of columns) {
        list.sort((a, b) => label(a).localeCompare(label(b)));
        list.forEach((node, index) => {
          const x = column * COL_W;
          const y = top + LANE_PAD + index * ROW_H;
          positions.set(node.id, {x, y});
          width = Math.max(width, x + NODE_W);
          const time = durationOf(node);
          const [icon, color] = NODE_ICONS[node.status] ?? ['error', 'var(--error-foreground, #e8615a)'];
          const link = el(
            'a',
            {
              class: `node${time === 'cached' ? ' cached' : ''}${NODE_ICONS[node.status] ? '' : ' failed'}`,
              href: node.log_url ?? node.url,
              title: `${node.job}\n${node.status.replaceAll('_', ' ')}${time ? `, ${time}` : ''}`,
            },
            el('span', {class: 'icon'}, icon),
            el('span', {class: 'name'}, label(node)),
            el('span', {class: 'time'}, time),
          );
          link.style.cssText = `left:${x}px;top:${y}px;width:${NODE_W}px`;
          link.firstChild.style.color = color;
          link.addEventListener('mouseenter', () => highlight(node.id, true));
          link.addEventListener('mouseleave', () => highlight(node.id, false));
          box.append(link);
        });
      }
      top += LANE_PAD + Math.max(...[...columns.values()].map(list => list.length)) * ROW_H + 8;
    }
    box.style.height = `${top}px`;
    box.style.width = `${width}px`;
    svg.setAttribute('width', width);
    svg.setAttribute('height', top);
    const paths = [];
    for (const node of nodes.values()) {
      for (const dep of node.depends_on ?? []) {
        const from = positions.get(dep);
        const to = positions.get(node.id);
        if (!from || !to) continue;
        const [x1, y1, x2, y2] = [from.x + NODE_W, from.y + 15, to.x, to.y + 15];
        const middle = (x1 + x2) / 2;
        const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        path.setAttribute('d', `M${x1},${y1} C${middle},${y1} ${middle},${y2} ${x2},${y2}`);
        path.dataset.from = dep;
        path.dataset.to = node.id;
        svg.append(path);
        paths.push(path);
      }
    }
    function highlight(id, on) {
      for (const path of paths) {
        if (path.dataset.from === id || path.dataset.to === id) path.classList.toggle('hot', on);
      }
    }
    const checks = [...nodes.values()].filter(node => !isDependency(node));
    const passed = checks.filter(node => node.status === 'succeeded').length;
    const heading = el(
      'h3',
      {},
      el('a', {href: evaluation.url, target: '_blank'}, evaluation.name),
      el('span', {}, `${passed} of ${checks.length} checks passed, ${nodes.size - checks.length} build steps`),
    );
    return [heading, box];
  }

  /** Heads the change list's column of CI states. */
  class GrCircusLanesHeader extends HTMLElement {
    connectedCallback() {
      this.textContent = 'CI';
      this.style.cssText = 'display: block; padding: 0 var(--spacing-m, 8px)';
    }
  }

  /** Shows one icon per graph row in a change list row, for the change's current patch set. */
  class GrCircusLanes extends HTMLElement {
    set change(change) {
      if (change?._number === this.current?._number && change?.current_revision === this.current?.current_revision) return;
      this.current = change;
      this.load();
    }

    connectedCallback() {
      this.load();
    }

    async load() {
      const change = this.current;
      if (!change || !this.plugin || !this.isConnected) return;
      if (!this.shadowRoot) this.attachShadow({mode: 'open'});
      const path =
        `/changes/${encodeURIComponent(change.project)}~${change._number}/revisions/current` +
        `/${encodeURIComponent(this.plugin.getPluginName())}~ci-lanes`;
      let ci;
      try {
        ci = await this.plugin.restApi().get(path);
      } catch {
        return;
      }
      if (change !== this.current || !ci) return;
      const href = `${window.CANONICAL_PATH ?? ''}/c/${change.project}/+/${change._number}?tab=checks`;
      const link = el('a', {href});
      if (ci.state === 'unevaluated') {
        link.append(el('span', {class: 'icon waiting', title: 'No CI run yet, circus starts once a ci-trusted member uploads or votes Code-Review +1'}, 'hourglass_empty'));
      } else if (ci.state === 'evaluating') {
        link.append(el('span', {class: 'icon waiting', title: 'circus is evaluating this patch set'}, 'schedule'));
      }
      for (const lane of ci.lanes) {
        const [icon, color] = NODE_ICONS[lane.status] ?? ['error', 'var(--error-foreground, #e8615a)'];
        const mark = el('span', {class: 'icon', title: `${lane.lane}: ${lane.passed} of ${lane.total} passed`}, icon);
        mark.style.color = color;
        link.append(mark);
      }
      this.shadowRoot.replaceChildren(el('style', {}, LANES_STYLE), link);
    }
  }

  const LANES_STYLE = `
    :host { display: block; padding: 0 var(--spacing-m, 8px); white-space: nowrap; }
    a { display: inline-flex; gap: 2px; text-decoration: none; }
    .icon { font-family: 'Material Symbols Outlined'; font-size: 16px; line-height: 1;
      font-variation-settings: 'FILL' 1; }
    .waiting { color: var(--deemphasized-text-color); font-variation-settings: 'FILL' 0; }
  `;

  customElements.define('gr-circus-ci-queue', GrCircusCiQueue);
  customElements.define('gr-circus-lanes', GrCircusLanes);
  customElements.define('gr-circus-lanes-header', GrCircusLanesHeader);
  customElements.define('gr-circus-graph', GrCircusGraph);
  customElements.define('gr-circus-log', GrCircusLog);
  customElements.define('gr-circus-result', GrCircusResult);

  window.Gerrit.install(plugin => {
    plugin.checks().register(new CircusChecksProvider(plugin), {fetchPollingIntervalSeconds: 30});
    plugin.screen('ci', 'gr-circus-ci-queue');
    plugin.screen('log', 'gr-circus-log');
    plugin.registerCustomComponent('check-result-expanded', 'gr-circus-result', {replace: true});
    plugin.registerCustomComponent('checks-runs', 'gr-circus-graph', {replace: true});
    plugin.registerDynamicCustomComponent('change-list-header', 'gr-circus-lanes-header');
    plugin.registerDynamicCustomComponent('change-list-item-cell', 'gr-circus-lanes');
  });
})();
