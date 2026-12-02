import { useEffect, useRef, useState } from 'react';
import { Download, ExternalLink, Moon, Sun } from 'lucide-react';
import { CompareMatrix } from './components/CompareMatrix';
import { ConceptCards } from './components/ConceptCards';
import { ContextPreviews } from './components/ContextPreviews';
import { Workbench } from './components/Workbench';
import { CONCEPTS, INITIAL_CONFIGS, getConceptById } from './data/concepts';
import { ConceptId, LogoConfig } from './types/logo';
import { downloadSvg } from './utils/exportLogo';

const STORAGE_KEY_NOTES = 'vscodium_rust_logo_notes_v1';
const STORAGE_KEY_FAV = 'vscodium_rust_logo_fav_v1';

const DEFAULT_NOTES: Record<ConceptId, string> = {
  'velocity-shard':
    'Sharp silhouette stands out immediately in a crowded dock. Strong speed narrative against Electron.',
  'silent-core':
    'Calm, refined presence. Subtle warm amber glow nods to Rust without relying on a literal gear.',
  'modular-nexus':
    'Structural planes cleanly map to Laravel + MCP + extensions. Crisp monochrome readability.',
};

export default function App() {
  const [activeConceptId, setActiveConceptId] = useState<ConceptId>('velocity-shard');
  const [configs, setConfigs] = useState<Record<ConceptId, LogoConfig>>(INITIAL_CONFIGS);
  const [darkMode, setDarkMode] = useState<boolean>(true);
  const [favoriteId, setFavoriteId] = useState<ConceptId | null>(() => {
    try {
      const saved = localStorage.getItem(STORAGE_KEY_FAV);
      if (
        saved === 'velocity-shard' ||
        saved === 'silent-core' ||
        saved === 'modular-nexus'
      ) {
        return saved;
      }
    } catch {
      // Ignore storage restrictions
    }
    return null;
  });

  const [notes, setNotes] = useState<Record<ConceptId, string>>(() => {
    try {
      const raw = localStorage.getItem(STORAGE_KEY_NOTES);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<Record<ConceptId, string>>;
        return { ...DEFAULT_NOTES, ...parsed };
      }
    } catch {
      // Ignore storage restrictions
    }
    return DEFAULT_NOTES;
  });

  const workbenchSvgRef = useRef<SVGSVGElement | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    if (darkMode) {
      root.classList.add('dark');
    } else {
      root.classList.remove('dark');
    }
  }, [darkMode]);

  const activeConcept = getConceptById(activeConceptId);
  const activeConfig = configs[activeConceptId];

  const handleUpdateConfig = (patch: Partial<LogoConfig>) => {
    setConfigs((prev) => ({
      ...prev,
      [activeConceptId]: {
        ...prev[activeConceptId],
        ...patch,
      },
    }));
  };

  const handleResetConcept = () => {
    const def = getConceptById(activeConceptId);
    setConfigs((prev) => ({
      ...prev,
      [activeConceptId]: { ...def.defaultConfig },
    }));
  };

  const handleToggleFavorite = (id: ConceptId) => {
    setFavoriteId((prev) => {
      const next = prev === id ? null : id;
      try {
        if (next) {
          localStorage.setItem(STORAGE_KEY_FAV, next);
        } else {
          localStorage.removeItem(STORAGE_KEY_FAV);
        }
      } catch {
        // Ignore storage restrictions
      }
      return next;
    });
  };

  const handleUpdateNote = (id: ConceptId, value: string) => {
    setNotes((prev) => {
      const next = { ...prev, [id]: value };
      try {
        localStorage.setItem(STORAGE_KEY_NOTES, JSON.stringify(next));
      } catch {
        // Ignore storage restrictions
      }
      return next;
    });
  };

  const handleHeaderExport = () => {
    if (!workbenchSvgRef.current) return;
    downloadSvg(
      workbenchSvgRef.current,
      `vscodium-rust-${activeConcept.id}-${activeConfig.variant}.svg`
    );
  };

  const favoriteConcept = favoriteId ? getConceptById(favoriteId) : null;

  return (
    <div className="min-h-screen bg-[#F6F7F9] dark:bg-[#0B0D10] text-zinc-900 dark:text-zinc-100 transition-colors duration-200">
      <header className="sticky top-0 z-40 border-b border-zinc-200/90 dark:border-zinc-800/80 bg-[#F6F7F9]/90 dark:bg-[#0B0D10]/90 backdrop-blur-md">
        <div className="max-w-[1280px] mx-auto px-4 sm:px-6 py-3 grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 lg:flex lg:justify-between lg:gap-8">
          <a
            href="../"
            className="font-display text-sm sm:text-base font-semibold tracking-tight text-zinc-950 dark:text-zinc-50"
          >
            VSCodium Rust
          </a>

          <nav
            aria-label="Primary sections"
            className="order-last col-span-2 flex flex-wrap items-center gap-x-4 gap-y-1 lg:order-none lg:gap-7 text-sm font-medium text-zinc-600 dark:text-zinc-400"
          >
            <a
              href="#concepts"
              className="hover:text-zinc-950 dark:hover:text-zinc-50 transition-colors whitespace-nowrap shrink-0"
            >
              Concepts
            </a>
            <a
              href="#workbench"
              className="hover:text-zinc-950 dark:hover:text-zinc-50 transition-colors whitespace-nowrap shrink-0"
            >
              Workbench
            </a>
            <a
              href="#contexts"
              className="hover:text-zinc-950 dark:hover:text-zinc-50 transition-colors whitespace-nowrap shrink-0"
            >
              Contexts
            </a>
            <a
              href="#compare"
              className="hover:text-zinc-950 dark:hover:text-zinc-50 transition-colors whitespace-nowrap shrink-0"
            >
              Compare
            </a>
          </nav>

          <button
            type="button"
            onClick={handleHeaderExport}
            className="inline-flex items-center gap-2 px-4 py-2 text-xs font-semibold rounded-lg bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950 hover:bg-zinc-800 dark:hover:bg-zinc-200 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" aria-hidden="true" />
            Export SVG
          </button>
        </div>
      </header>

      {/* Main Content Container */}
      <main id="top" className="max-w-[1280px] mx-auto px-6 py-12 sm:py-16 space-y-20 sm:space-y-24">
        {/* Editorial Hero Header + Workspace Controls */}
        <section className="flex flex-col gap-6 lg:flex-row lg:items-end lg:justify-between pb-10 border-b border-zinc-200 dark:border-zinc-800/80">
          <div className="max-w-3xl">
            <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400 mb-3">
              <span>Identity Exploration</span>
              <span aria-hidden="true">·</span>
              <a
                href="https://github.com/H4D3ZS/vscodium-rust"
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1 font-mono text-zinc-700 dark:text-zinc-300 hover:underline"
              >
                H4D3ZS/vscodium-rust
                <ExternalLink className="w-3 h-3" aria-hidden="true" />
              </a>
              {favoriteConcept && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="text-amber-600 dark:text-amber-400 font-medium">
                    Shortlisted: {favoriteConcept.title}
                  </span>
                </>
              )}
            </div>

            <h1 className="text-3xl sm:text-5xl font-bold tracking-tight text-zinc-950 dark:text-zinc-50 leading-[1.1] mb-4">
              Distinctive mark directions for a fast, native Rust IDE
            </h1>
            <p className="text-base text-zinc-600 dark:text-zinc-400 max-w-2xl leading-relaxed">
              Evaluate three original logo directions—Velocity Shard, Silent Core, and
              Modular Nexus—inspect their 3D material studies, customize live vector
              geometry, test at 16px favicon scale, and export production SVG or PNG assets.
            </p>
          </div>

          <div className="flex items-center gap-3 self-start lg:self-end shrink-0">
            <button
              type="button"
              onClick={() => setDarkMode((d) => !d)}
              className="inline-flex items-center gap-2 px-3.5 py-2 text-xs font-medium rounded-lg border border-zinc-300 dark:border-zinc-800 bg-white dark:bg-[#12151B] text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              {darkMode ? (
                <>
                  <Sun className="w-3.5 h-3.5" aria-hidden="true" />
                  Light Studio
                </>
              ) : (
                <>
                  <Moon className="w-3.5 h-3.5" aria-hidden="true" />
                  Dark Studio
                </>
              )}
            </button>
          </div>
        </section>

        {/* Section 1: The Three Concepts */}
        <ConceptCards
          activeConceptId={activeConceptId}
          configs={configs}
          favoriteId={favoriteId}
          onSelectConcept={setActiveConceptId}
          onToggleFavorite={handleToggleFavorite}
        />

        {/* Section 2: Interactive Refinement Workbench */}
        <Workbench
          activeConceptId={activeConceptId}
          config={activeConfig}
          svgRef={workbenchSvgRef}
          onSelectConcept={setActiveConceptId}
          onUpdateConfig={handleUpdateConfig}
          onResetConcept={handleResetConcept}
        />

        {/* Section 3: Real-World IDE Contexts */}
        <ContextPreviews
          activeConceptId={activeConceptId}
          config={activeConfig}
        />

        {/* Section 4: Side-by-Side Comparison Matrix */}
        <CompareMatrix
          configs={configs}
          activeConceptId={activeConceptId}
          favoriteId={favoriteId}
          notes={notes}
          onSelectConcept={setActiveConceptId}
          onToggleFavorite={handleToggleFavorite}
          onUpdateNote={handleUpdateNote}
        />
      </main>

      {/* Quiet Editorial Footer */}
      <footer className="border-t border-zinc-200 dark:border-zinc-800/80 mt-20">
        <div className="max-w-[1280px] mx-auto px-6 py-8 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4 text-xs text-zinc-500 dark:text-zinc-400">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              vscodium-rust Identity Studio
            </span>
            <span aria-hidden="true">·</span>
            <span>{CONCEPTS.length} concepts</span>
            <span aria-hidden="true">·</span>
            <span>9 vector sub-variants</span>
          </div>
          <a
            href="https://github.com/H4D3ZS/vscodium-rust"
            target="_blank"
            rel="noopener noreferrer"
            className="font-mono hover:text-zinc-900 dark:hover:text-zinc-200 transition-colors"
          >
            github.com/H4D3ZS/vscodium-rust
          </a>
        </div>
      </footer>
    </div>
  );
}
