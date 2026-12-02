import React, { useState } from 'react';
import {
  Check,
  Copy,
  Folder,
  Globe,
  GitBranch,
  Terminal,
} from 'lucide-react';
import { getConceptById } from '../data/concepts';
import { ConceptId, LogoConfig } from '../types/logo';
import { LogoMark } from './LogoMark';

interface ContextPreviewsProps {
  activeConceptId: ConceptId;
  config: LogoConfig;
}

const SCALE_SIZES = [128, 64, 48, 32, 24, 16];

export const ContextPreviews: React.FC<ContextPreviewsProps> = ({
  activeConceptId,
  config,
}) => {
  const concept = getConceptById(activeConceptId);
  const [githubTheme, setGithubTheme] = useState<'dark' | 'light'>('dark');
  const [copiedReadme, setCopiedReadme] = useState(false);

  const readmeSnippet = `<p align="center">
  <img src="./assets/vscodium-rust-${concept.id}.svg" width="96" height="96" alt="vscodium-rust logo" />
</p>
<h1 align="center">vscodium-rust</h1>
<p align="center">Fast, lightweight Rust-powered IDE for Laravel, MCP servers, and modern extensions.</p>`;

  const handleCopyReadme = async () => {
    try {
      await navigator.clipboard.writeText(readmeSnippet);
      setCopiedReadme(true);
      setTimeout(() => setCopiedReadme(false), 1800);
    } catch {
      // Ignore clipboard failures in restricted environments
    }
  };

  return (
    <section id="contexts" className="scroll-mt-24 space-y-8">
      <div className="max-w-2xl">
        <p className="text-xs font-medium text-zinc-500 dark:text-zinc-400 mb-2">
          Real-World IDE Environment Tests
        </p>
        <h2 className="text-2xl sm:text-3xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">
          Test legibility from 16px favicon to desktop dock
        </h2>
      </div>

      {/* 1. Optical Scale Strip (Dark & Light) */}
      <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] overflow-hidden">
        <div className="px-6 py-4 border-b border-zinc-200 dark:border-zinc-800/90 flex items-center justify-between gap-4">
          <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
            Pixel Scale Stress Test
          </h3>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 font-mono tabular-nums">
            128px → 16px favicon
          </p>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 divide-y md:divide-y-0 md:divide-x divide-zinc-200 dark:divide-zinc-800/90">
          {/* Dark surface legibility */}
          <div className="bg-[#0D1015] px-6 py-8">
            <p className="text-xs text-zinc-400 mb-5">Dark OS Chrome</p>
            <div className="flex flex-wrap items-end justify-between gap-4">
              {SCALE_SIZES.map((px) => (
                <div key={`dark-${px}`} className="flex flex-col items-center gap-2.5">
                  <div style={{ width: px, height: px }} className="shrink-0">
                    <LogoMark conceptId={activeConceptId} config={config} size={px} />
                  </div>
                  <span className="text-[11px] font-mono tabular-nums text-zinc-400">
                    {px}px
                  </span>
                </div>
              ))}
            </div>
          </div>

          {/* Light surface legibility */}
          <div className="bg-[#F7F8FA] px-6 py-8">
            <p className="text-xs text-zinc-500 mb-5">Light OS Chrome</p>
            <div className="flex flex-wrap items-end justify-between gap-4">
              {SCALE_SIZES.map((px) => (
                <div key={`light-${px}`} className="flex flex-col items-center gap-2.5">
                  <div style={{ width: px, height: px }} className="shrink-0">
                    <LogoMark conceptId={activeConceptId} config={config} size={px} />
                  </div>
                  <span className="text-[11px] font-mono tabular-nums text-zinc-500">
                    {px}px
                  </span>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>

      {/* 2. Desktop Dock + IDE Window Chrome Split */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        {/* Desktop Dock & App Launcher (5 cols) */}
        <div className="lg:col-span-5 flex flex-col justify-between rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] p-6">
          <div>
            <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100 mb-1">
              Desktop Dock Presence
            </h3>
            <p className="text-xs text-zinc-500 dark:text-zinc-400 mb-6">
              See how {concept.title} stands out alongside standard developer utilities.
            </p>
          </div>

          {/* Simulated Desktop Wallpaper + Dock */}
          <div className="rounded-xl bg-gradient-to-b from-[#161B24] via-[#10141C] to-[#0A0C11] p-6 pt-12 flex flex-col items-center justify-end border border-zinc-800/80 min-h-[210px]">
            <div className="inline-flex items-end gap-3 px-4 py-2.5 rounded-2xl bg-white/[0.08] backdrop-blur-md border border-white/10 shadow-xl">
              {/* Files */}
              <div className="w-11 h-11 rounded-xl bg-zinc-800 border border-zinc-700/80 flex items-center justify-center text-zinc-300 transition-transform duration-150 hover:-translate-y-1">
                <Folder className="w-5 h-5" aria-hidden="true" />
              </div>
              {/* Terminal */}
              <div className="w-11 h-11 rounded-xl bg-zinc-900 border border-zinc-700/80 flex items-center justify-center text-zinc-200 transition-transform duration-150 hover:-translate-y-1">
                <Terminal className="w-5 h-5" aria-hidden="true" />
              </div>
              {/* Live vscodium-rust Icon */}
              <div className="relative group flex flex-col items-center">
                <span className="absolute -top-8 px-2 py-0.5 text-[11px] font-medium text-zinc-100 bg-zinc-900/95 border border-zinc-700/80 rounded whitespace-nowrap opacity-100">
                  vscodium-rust
                </span>
                <div className="w-14 h-14 -translate-y-1 transition-transform duration-150 hover:-translate-y-2 drop-shadow-lg">
                  <LogoMark conceptId={activeConceptId} config={config} size={56} />
                </div>
              </div>
              {/* Browser */}
              <div className="w-11 h-11 rounded-xl bg-zinc-800 border border-zinc-700/80 flex items-center justify-center text-zinc-300 transition-transform duration-150 hover:-translate-y-1">
                <Globe className="w-5 h-5" aria-hidden="true" />
              </div>
              {/* Git */}
              <div className="w-11 h-11 rounded-xl bg-zinc-800 border border-zinc-700/80 flex items-center justify-center text-zinc-300 transition-transform duration-150 hover:-translate-y-1">
                <GitBranch className="w-5 h-5" aria-hidden="true" />
              </div>
            </div>
          </div>

          <p className="mt-4 text-xs text-zinc-500 dark:text-zinc-400">
            Hover dock icons to check silhouette separation against dark desktop panels.
          </p>
        </div>

        {/* IDE Titlebar & Empty Workspace Watermark (7 cols) */}
        <div className="lg:col-span-7 flex flex-col rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-[#0D1015] overflow-hidden">
          {/* Native Window Titlebar */}
          <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 bg-[#12161E] border-b border-zinc-800/90">
            <div className="flex items-center gap-2.5">
              <div className="w-5 h-5 shrink-0">
                <LogoMark conceptId={activeConceptId} config={config} size={20} />
              </div>
              <span className="text-xs font-medium text-zinc-200">
                vscodium-rust
              </span>
              <span className="text-xs text-zinc-400 hidden sm:inline">
                — laravel-mcp-workspace
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] font-mono text-zinc-400">
              <span>Cargo.toml</span>
              <span className="text-zinc-300">mcp.json</span>
              <span>routes/web.php</span>
            </div>
          </div>

          {/* Editor Split: Activity Rail + Empty Workspace Watermark */}
          <div className="flex flex-1 min-h-[240px]">
            {/* Minimal Activity Bar */}
            <div className="w-11 border-r border-zinc-800/80 bg-[#10131A] flex flex-col items-center py-3 gap-4 text-zinc-500">
              <div className="w-5 h-5 opacity-95">
                <LogoMark
                  conceptId={activeConceptId}
                  config={{ ...config, enclosure: 'raw' }}
                  size={20}
                />
              </div>
              <Folder className="w-4 h-4 text-zinc-400" aria-hidden="true" />
              <GitBranch className="w-4 h-4" aria-hidden="true" />
              <Terminal className="w-4 h-4" aria-hidden="true" />
            </div>

            {/* Empty Editor Splash Stage */}
            <div className="flex-1 flex flex-col items-center justify-center p-8 text-center">
              <div className="w-24 h-24 opacity-20 mb-4">
                <LogoMark
                  conceptId={activeConceptId}
                  config={{ ...config, enclosure: 'raw' }}
                  monochrome
                  monochromeColor="#94A3B8"
                  size={96}
                />
              </div>
              <p className="text-xs text-zinc-400 mb-1">
                Empty Editor Watermark & Titlebar Preview
              </p>
              <p className="text-[11px] font-mono text-zinc-400">
                Cmd+P Open File · Cmd+Shift+P Command Palette
              </p>
            </div>
          </div>
        </div>
      </div>

      {/* 3. GitHub README Header Lockup */}
      <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-3 px-6 py-4 border-b border-zinc-200 dark:border-zinc-800/90">
          <div>
            <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              GitHub Repository & README Lockup
            </h3>
            <p className="text-xs text-zinc-500 dark:text-zinc-400">
              github.com/H4D3ZS/vscodium-rust
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <div className="inline-flex items-center p-1 rounded-lg bg-zinc-100 dark:bg-zinc-900">
              <button
                type="button"
                onClick={() => setGithubTheme('dark')}
                className={`px-2.5 py-1 text-xs font-medium rounded-md transition-colors cursor-pointer ${
                  githubTheme === 'dark'
                    ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                    : 'text-zinc-500 dark:text-zinc-400'
                }`}
              >
                GitHub Dark
              </button>
              <button
                type="button"
                onClick={() => setGithubTheme('light')}
                className={`px-2.5 py-1 text-xs font-medium rounded-md transition-colors cursor-pointer ${
                  githubTheme === 'light'
                    ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                    : 'text-zinc-500 dark:text-zinc-400'
                }`}
              >
                GitHub Light
              </button>
            </div>

            <button
              type="button"
              onClick={handleCopyReadme}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-zinc-200 dark:border-zinc-800 text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              {copiedReadme ? (
                <>
                  <Check className="w-3.5 h-3.5" aria-hidden="true" />
                  Copied Markdown
                </>
              ) : (
                <>
                  <Copy className="w-3.5 h-3.5" aria-hidden="true" />
                  Copy README Header
                </>
              )}
            </button>
          </div>
        </div>

        <div
          className={`px-8 py-12 flex flex-col items-center text-center transition-colors ${
            githubTheme === 'dark'
              ? 'bg-[#0D1117] text-[#E6EDF3]'
              : 'bg-[#FFFFFF] text-[#1F2328]'
          }`}
        >
          <div className="w-20 h-20 mb-5">
            <LogoMark conceptId={activeConceptId} config={config} size={80} />
          </div>
          <h4 className="font-display text-2xl sm:text-3xl font-bold tracking-tight mb-2">
            vscodium-rust
          </h4>
          <p
            className={`text-sm max-w-lg leading-relaxed ${
              githubTheme === 'dark' ? 'text-[#8B949E]' : 'text-[#59636E]'
            }`}
          >
            Fast, low-RAM Rust IDE built to cut through Electron bloat—unifying
            Laravel workflows, MCP servers, and extensions in one lightweight hub.
          </p>
        </div>
      </div>
    </section>
  );
};
