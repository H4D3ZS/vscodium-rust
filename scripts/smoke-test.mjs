#!/usr/bin/env node
// GUI smoke-test harness (plan M7) — renders each security panel + the
// unified browser-panel tool strip in a real (headless) browser against the
// plain Vite dev server, and fails on any console error / page error.
//
// This is NOT a full app test: Tauri's `invoke()` is backed by
// `tauri_bridge.ts`'s browser-mode mock (resolves most calls to `null`/`[]`),
// so panels that need a live Rust backend response render in their "empty
// state" here, not their "loaded data" state. What this DOES catch: a lazy
// chunk that throws on import, a component that crashes with no data, a
// broken store wiring — the class of bug four dead-wiring investigations this
// session (MobHunt, fingerprint, correlation, the Frida UI) all would have
// been caught by immediately if this harness had existed first.
//
// Scope (v1, deliberately bounded — see docs/cyberifrit-ide-completion-plan.md M7):
//   - The 11 Cyber Ops sidebar tabs (driven via `window.useStore`, which the
//     app itself exposes — see src/App.tsx / src/store/index.ts).
//   - The External Browser panel's unified tool-tab strip (11 tabs, driven by
//     click since `activeTool` is local component state, not store state).
// NOT covered yet: the iPhone Mirror panel (nested in RightSidebar's local
// `view` state behind a tab whose selector wasn't chased down this pass) and
// the general editor/LSP/terminal surface. Extend SECURITY_TABS / BROWSER_TABS
// below, or add a new section, rather than starting a second script.

import { chromium } from 'playwright';
import { spawn } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

// `.pathname` yields `/C:/...` on Windows, which mangles into a bad path —
// use fileURLToPath so the drive-letter path is real (see check-architecture.mjs).
const REPO_ROOT = fileURLToPath(new URL('..', import.meta.url));

const PORT = 5173;
const BASE_URL = `http://localhost:${PORT}`;
const BOOT_TIMEOUT_MS = 30_000;

const SECURITY_TABS = [
    'overview', 'vega', 'proxy', 'repeater', 'intruder', 'oast',
    'mobhunt', 'fingerprint', 'correlation', 'chunks', 'review', 'arsenal',
];

// Visible label text on each BrowserSurface tool-tab button (see
// src/components/BrowserSurface.tsx TOOL_TABS).
const BROWSER_TABS = [
    'Browser', 'Vega DAST', 'Proxy', 'Repeater', 'Intruder', 'OAST',
    'MobHunt', 'Fingerprints', 'Correlation', 'Bundles', 'Arsenal',
];

function waitForServer(url, timeoutMs) {
    const deadline = Date.now() + timeoutMs;
    return new Promise((resolve, reject) => {
        const tryOnce = async () => {
            try {
                const res = await fetch(url);
                if (res.ok || res.status < 500) return resolve();
            } catch { /* not up yet */ }
            if (Date.now() > deadline) return reject(new Error(`vite dev server did not come up within ${timeoutMs}ms`));
            setTimeout(tryOnce, 300);
        };
        tryOnce();
    });
}

async function main() {
    console.log('[smoke] starting vite dev server...');
    const vite = spawn('npx', ['vite', '--configLoader', 'native', '--port', String(PORT), '--strictPort'], {
        cwd: REPO_ROOT,
        stdio: ['ignore', 'pipe', 'pipe'],
        shell: true,
    });
    let viteOutput = '';
    vite.stdout.on('data', (d) => { viteOutput += d.toString(); });
    vite.stderr.on('data', (d) => { viteOutput += d.toString(); });

    let exitCode = 1;
    let browser;
    try {
        await waitForServer(BASE_URL, BOOT_TIMEOUT_MS);
        console.log('[smoke] vite is up, launching headless chromium...');

        browser = await chromium.launch();
        const page = await browser.newPage();

        const errors = [];
        page.on('console', (msg) => {
            if (msg.type() === 'error') errors.push(`[console.error] ${msg.text()}`);
        });
        page.on('pageerror', (err) => {
            errors.push(`[pageerror] ${err.message}`);
        });

        console.log(`[smoke] navigating to ${BASE_URL}...`);
        // Pre-seed the first-run onboarding flag (src/components/onboarding/
        // AgentSetupWizard.tsx `SETUP_KEY`) so the wizard's modal overlay
        // doesn't block every subsequent click — this harness is testing the
        // panels, not the onboarding flow.
        await page.addInitScript(() => {
            localStorage.setItem('agent.setup.done', '1');
        });
        await page.goto(BASE_URL, { waitUntil: 'domcontentloaded', timeout: 30_000 });
        // App boot (monaco init, settings hydration, deferred init) — give it
        // a moment past DOM-ready before judging the first console errors.
        await sleep(2000);

        const results = [];

        // ── Security sidebar tabs ────────────────────────────────────────
        for (const tab of SECURITY_TABS) {
            const before = errors.length;
            await page.evaluate((t) => {
                const store = window.useStore;
                if (!store) throw new Error('window.useStore not found — app did not boot far enough to expose it');
                store.getState().setActiveSidebarView('security-view');
                window.dispatchEvent(new CustomEvent('hades:security-tab', { detail: { tab: t } }));
            }, tab).catch((e) => errors.push(`[eval:security:${tab}] ${e.message}`));
            await sleep(400);
            const newErrors = errors.slice(before);
            results.push({ surface: `security/${tab}`, ok: newErrors.length === 0, errors: newErrors });
        }

        // ── External Browser panel unified tool strip ───────────────────
        await page.evaluate(() => {
            window.useStore.getState().setActiveSidebarView('explorer-view'); // leave security view first
        }).catch(() => {});
        await sleep(200);

        const toggleBefore = errors.length;
        // The titlebar's globe icon is the one confirmed call site for
        // toggleExternalBrowser() (see TitleBar.tsx) — no verified global
        // keydown listener for the Ctrl+Shift+U text shown in its tooltip
        // (that may route through Tauri's native global-shortcut registration,
        // which doesn't fire in this browser-only harness), so click it directly.
        await page.locator('i[title*="External Bug Bounty Browser"]').first().click({ timeout: 5000 })
            .catch((e) => errors.push(`[click:browser:toggle] ${e.message}`));
        await sleep(600);
        results.push({ surface: 'browser-panel/toggle', ok: errors.length === toggleBefore, errors: errors.slice(toggleBefore) });

        for (const label of BROWSER_TABS) {
            const before = errors.length;
            try {
                await page.getByRole('button', { name: label, exact: true }).first().click({ timeout: 3000 });
                await sleep(400);
            } catch (e) {
                errors.push(`[click:browser:${label}] ${e.message}`);
            }
            const newErrors = errors.slice(before);
            results.push({ surface: `browser-panel/${label}`, ok: newErrors.length === 0, errors: newErrors });
        }

        // ── Report ────────────────────────────────────────────────────────
        console.log('\n[smoke] ── results ──────────────────────────────────');
        let anyFail = false;
        for (const r of results) {
            const mark = r.ok ? 'PASS' : 'FAIL';
            if (!r.ok) anyFail = true;
            console.log(`  ${mark}  ${r.surface}`);
            for (const e of r.errors) console.log(`        ${e}`);
        }
        console.log(`[smoke] ${results.filter(r => r.ok).length}/${results.length} surfaces clean`);

        exitCode = anyFail ? 1 : 0;
    } catch (e) {
        console.error('[smoke] fatal:', e.message);
        console.error('[smoke] last vite output:\n' + viteOutput.slice(-2000));
        exitCode = 1;
    } finally {
        if (browser) await browser.close().catch(() => {});
        vite.kill();
        // Give the child process a moment to release the port before we exit.
        await sleep(300);
    }
    process.exit(exitCode);
}

main();
