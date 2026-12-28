// What only a real browser can tell: that nothing scrolls behind the frame, that a form comes into view,
// and that colours stay readable, also in Windows high contrast. It drives the installed Edge or Chrome over the pretend backend.
//
//   npm run test:browser [folder for screenshots]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

import { createServer } from 'vite';

const FLYOUT = { window: 'flyout', width: 400, height: 640 };
const MAIN = { window: 'main', width: 1100, height: 760 };
const pictures = process.argv[2];

function browserPath() {
  const { ProgramFiles, 'ProgramFiles(x86)': x86, LOCALAPPDATA } = process.env;
  const found = [
    [x86, 'Microsoft/Edge/Application/msedge.exe'],
    [ProgramFiles, 'Microsoft/Edge/Application/msedge.exe'],
    [ProgramFiles, 'Google/Chrome/Application/chrome.exe'],
    [LOCALAPPDATA, 'Google/Chrome/Application/chrome.exe'],
  ].map(([folder, file]) => path.join(folder ?? '', file));
  const program = found.find((file) => existsSync(file));
  if (!program) throw new Error('This check needs Microsoft Edge or Google Chrome.');
  return program;
}

/** The contrast of two colours as the browser writes them, `rgb(…)`, by the formula of WCAG. */
function contrast(...colors) {
  const [light, dark] = colors
    .map((color) => {
      const [r, g, b] = color.match(/[\d.]+/g).map((part) => {
        const value = part / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    })
    .toSorted((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}

/** Waits for a value, at most ten seconds. */
async function until(what, read) {
  for (let attempt = 0; attempt < 200; attempt += 1) {
    const value = await read();
    if (value) return value;
    await sleep(50);
  }
  throw new Error(`Timed out: ${what}`);
}

/** One page of the browser, over its debugging protocol. */
async function connect(port) {
  const target = await until('the browser page', async () => {
    const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((answer) => answer.json());
    return list.find((entry) => entry.type === 'page');
  });
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  let last = 0;
  const waiting = new Map();
  socket.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(data);
    const answer = waiting.get(id);
    waiting.delete(id);
    if (error) answer?.reject(new Error(error.message));
    else answer?.resolve(result);
  };
  // A browser that ends, also when told to, may leave requests without an answer.
  socket.onclose = () => {
    for (const { reject } of waiting.values()) reject(new Error('The browser ended.'));
    waiting.clear();
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      if (socket.readyState !== WebSocket.OPEN) throw new Error('The browser ended.');
      last += 1;
      waiting.set(last, { resolve, reject });
      socket.send(JSON.stringify({ id: last, method, params }));
    });
  /** Runs an expression in the page and returns its value. */
  const read = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', { expression, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };
  return { send, read, close: () => socket.close() };
}

async function main() {
  const profile = mkdtempSync(path.join(os.tmpdir(), 'ui-browser-'));
  const root = fileURLToPath(new URL('..', import.meta.url));
  const server = await createServer({ root, logLevel: 'error', server: { port: 0, strictPort: false } });
  await server.listen();
  const address = server.resolvedUrls.local[0];
  const browser = spawn(
    browserPath(),
    [
      '--headless=new',
      '--disable-gpu',
      '--no-first-run',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      'about:blank',
    ],
    { stdio: 'ignore' },
  );
  let page;
  try {
    const portFile = path.join(profile, 'DevToolsActivePort');
    const port = await until(
      'the browser',
      () => existsSync(portFile) && readFileSync(portFile, 'utf8').split('\n')[0],
    );
    page = await connect(port);
    const { send, read } = page;
    // Without a window of its own the page would never count as focused, and show no focus ring.
    await send('Emulation.setFocusEmulationEnabled', { enabled: true });

    const show = async ({ window, width, height }, media = [], ready = '.card') => {
      await send('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      });
      await send('Emulation.setEmulatedMedia', { features: media });
      await send('Page.navigate', { url: `${address}?window=${window}` });
      await until(`the ${window} window`, () => read(`document.querySelector('${ready}') !== null`));
    };
    /** Presses the button with this text. */
    const press = async (text, within = 'body') => {
      const button = `[...document.querySelectorAll('${within} button')].find((b) => b.textContent.trim() === '${text}')`;
      await until(`the button ${text}`, () => read(`${button} !== undefined`));
      await read(`${button}.click()`);
      await sleep(150);
    };
    const picture = async (name) => {
      if (!pictures) return;
      const { data } = await send('Page.captureScreenshot');
      writeFileSync(path.join(pictures, `${name}.png`), Buffer.from(data, 'base64'));
    };

    for (const size of [FLYOUT, MAIN]) {
      await show(size);
      for (const view of ['Queue', 'Music', 'Rooms']) {
        await press(view, '.nav');
        const [extra, scrolls] = await read(
          `(() => {
            const page = document.documentElement;
            const content = document.querySelector('.content');
            content.scrollTop = content.scrollHeight;
            return [page.scrollHeight - page.clientHeight, content.scrollTop > 0];
          })()`,
        );
        assert.equal(extra, 0, `${size.window}, ${view}: the page itself scrolls by ${extra} pixels`);
        if (view === 'Queue') assert.ok(scrolls, `${size.window}: the queue is long enough to test this`);
        await picture(`${size.window}-${view}`);
      }
    }

    // The longest thing a row can open, in the narrowest window.
    await show(FLYOUT);
    await press('Music', '.nav');
    const more = `document.querySelector('.content [aria-label^="More for Test"]')`;
    await until('a favorite', () => read(`${more} !== null`));
    await read(`${more}.click()`);
    await press('Add to playlist');
    const wide = await read(
      `(() => { const c = document.querySelector('.content'); return c.scrollWidth - c.clientWidth; })()`,
    );
    assert.equal(wide, 0, `flyout: the list of playlists is ${wide} pixels too wide`);
    await picture('flyout-add-to-playlist');

    // The form opens above the list, so it has to come into view. The window is low, so that it is not.
    for (const [view, form] of [
      ['Alarms', 'Alarm'],
      ['Presets', 'Preset'],
    ]) {
      await show({ ...FLYOUT, height: 380 });
      await press('More', '.nav');
      await press(view, '.content');
      const edit = `document.querySelector('.content [aria-label^="Edit "]')`;
      await until('a row', () => read(`${edit} !== null`));
      await read(`(() => {
        const content = document.querySelector('.content');
        content.scrollTop = content.scrollHeight;
        ${edit}.focus();
        ${edit}.click();
      })()`);
      await sleep(150);
      const [top, bottom, high, inside] = await read(`(() => {
        const [all, form] = ['.content', '[aria-label="${form}"]'].map((part) => document.querySelector(part));
        const [view, first] = [all.getBoundingClientRect(), form.querySelector('input').getBoundingClientRect()];
        return [first.top - view.top, first.bottom - view.top, view.height, form.contains(document.activeElement)];
      })()`);
      assert.ok(inside, `${view}: the keyboard is in the form`);
      assert.ok(top >= 0 && bottom <= high, `${view}: the first field is in view, not at ${top} of ${high}`);
      await picture(`flyout-edit-${form}`);
    }

    // The ring of a focused tab must not lie outside the window, where nobody sees it.
    for (const size of [FLYOUT, { ...MAIN, width: 560 }]) {
      await show(size);
      const [style, offset] = await read(`(() => {
        const tab = document.querySelectorAll('.nav button')[2];
        tab.focus();
        const { outlineStyle, outlineOffset } = getComputedStyle(tab);
        return [outlineStyle, parseFloat(outlineOffset)];
      })()`);
      assert.equal(style, 'solid', `${size.window}: the focused tab has a ring`);
      assert.ok(offset < 0, `${size.window}: the ring is inside the tab`);
      await picture(`${size.window}-focus`);
    }

    // The screen after a reinstall is black in both themes.
    // Without this, scripts are not run before the page.
    await send('Page.enable');
    const { identifier } = await send('Page.addScriptToEvaluateOnNewDocument', {
      source: `window.mockSetup = (backend) =>
        backend.call('change_setting', { change: { setting: 'cameBack', value: true } });`,
    });
    for (const scheme of ['light', 'dark']) {
      for (const size of [FLYOUT, MAIN]) {
        await show(size, [{ name: 'prefers-color-scheme', value: scheme }], '.page.back');
        // A main button under the mouse once took the background of the others, and kept its ink.
        const at = await read(`(({ x, y, width, height }) => ({ x: x + width / 2, y: y + height / 2 }))(
          document.querySelector('.page.back button').getBoundingClientRect())`);
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at });
        assert.ok(
          await read(`document.querySelector('.page.back button').matches(':hover')`),
          'the mouse is over it',
        );
        await sleep(400);
        const pairs = await read(`['h2', 'p', 'button'].map((part) => {
          const found = document.querySelector('.page.back ' + part);
          const { color, backgroundColor } = getComputedStyle(found);
          const page = getComputedStyle(found.closest('.page')).backgroundColor;
          return [part, color, part === 'button' ? backgroundColor : page];
        })`);
        for (const [part, ink, ground] of pairs) {
          const ratio = contrast(ink, ground);
          assert.ok(
            ratio >= 4.5,
            `${scheme}, ${size.window}, Back together: ${part} has a contrast of ${ratio}`,
          );
        }
        await picture(`${size.window}-${scheme}-back`);
      }
    }
    await send('Page.removeScriptToEvaluateOnNewDocument', { identifier });

    for (const scheme of ['light', 'dark']) {
      await show(MAIN, [
        { name: 'forced-colors', value: 'active' },
        { name: 'prefers-color-scheme', value: scheme },
      ]);
      await press('Music', '.nav');
      const [canvas, ...lines] = await read(
        `[getComputedStyle(document.body).backgroundColor,
          ...[...document.querySelectorAll('.tabs button:not([aria-current])')].map((tab) => getComputedStyle(tab).borderBottomColor)]`,
      );
      assert.ok(
        lines.length > 0 && lines.every((line) => line === canvas),
        `${scheme}: only the current tab has a line, not ${lines}`,
      );
      await picture(`contrast-${scheme}-Music`);

      await press('Queue', '.nav');
      const [row, title, detail] = await until('the playing track', () =>
        read(
          `(() => {
            const row = document.querySelector('.list > li[aria-current]');
            return row && [getComputedStyle(row).backgroundColor, ...['.title', '.sub'].map((part) => getComputedStyle(row.querySelector(part)).color)];
          })()`,
        ),
      );
      assert.ok(row === canvas || row.endsWith(', 0)'), `${scheme}: the current track is filled with ${row}`);
      assert.equal(title, detail, `${scheme}: the title and the artist of the current track have one color`);
      await picture(`contrast-${scheme}-Queue`);
    }
    console.log('The interface fits its windows, and its colours are readable, also in high contrast.');
  } finally {
    await page?.send('Browser.close').catch(() => {});
    page?.close();
    browser.kill();
    await server.close();
    // The browser lets go of its files a moment later.
    rmSync(profile, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  }
}

await main();
