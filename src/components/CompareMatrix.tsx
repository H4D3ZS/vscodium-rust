import React from 'react';
import { Bookmark, Check } from 'lucide-react';
import { CONCEPTS } from '../data/concepts';
import { ConceptId, LogoConfig } from '../types/logo';
import { LogoMark } from './LogoMark';

interface CompareMatrixProps {
  configs: Record<ConceptId, LogoConfig>;
  activeConceptId: ConceptId;
  favoriteId: ConceptId | null;
  notes: Record<ConceptId, string>;
  onSelectConcept: (id: ConceptId) => void;
  onToggleFavorite: (id: ConceptId) => void;
  onUpdateNote: (id: ConceptId, value: string) => void;
}

export const CompareMatrix: React.FC<CompareMatrixProps> = ({
  configs,
  activeConceptId,
  favoriteId,
  notes,
  onSelectConcept,
  onToggleFavorite,
  onUpdateNote,
}) => {
  return (
    <section id="compare" className="scroll-mt-24">
      <div className="max-w-2xl mb-8">
        <p className="text-xs font-medium text-zinc-500 dark:text-zinc-400 mb-2">
          Side-by-Side Decision Matrix
        </p>
        <h2 className="text-2xl sm:text-3xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">
          Compare all three marks under real constraints
        </h2>
      </div>

      <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] overflow-hidden">
        <div className="grid grid-cols-1 lg:grid-cols-3 divide-y lg:divide-y-0 lg:divide-x divide-zinc-200 dark:divide-zinc-800/90">
          {CONCEPTS.map((concept) => {
            const cfg = configs[concept.id];
            const isFav = favoriteId === concept.id;
            const isActive = activeConceptId === concept.id;

            return (
              <div key={concept.id} className="p-6 flex flex-col">
                {/* Column Header */}
                <div className="flex items-start justify-between gap-3 pb-5 border-b border-zinc-200/80 dark:border-zinc-800/80">
                  <div>
                    <p className="text-xs text-zinc-500 dark:text-zinc-400 tabular-nums mb-0.5">
                      {concept.indexLabel} · {concept.focus}
                    </p>
                    <h3 className="text-base font-semibold text-zinc-900 dark:text-zinc-50">
                      {concept.title}
                    </h3>
                  </div>

                  <button
                    type="button"
                    onClick={() => onToggleFavorite(concept.id)}
                    aria-pressed={isFav}
                    className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-lg border transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                      isFav
                        ? 'border-amber-500/60 bg-amber-500/10 text-amber-600 dark:text-amber-400'
                        : 'border-zinc-200 dark:border-zinc-800 text-zinc-600 dark:text-zinc-400 hover:border-zinc-400 dark:hover:border-zinc-600'
                    }`}
                  >
                    <Bookmark
                      className="w-3.5 h-3.5"
                      fill={isFav ? 'currentColor' : 'none'}
                      aria-hidden="true"
                    />
                    {isFav ? 'Shortlisted' : 'Shortlist'}
                  </button>
                </div>

                {/* Test Row 1: App Icon + 16px Favicon + Monochrome Silhouette */}
                <div className="grid grid-cols-3 gap-3 py-5 border-b border-zinc-200/80 dark:border-zinc-800/80">
                  <div className="flex flex-col items-center gap-2">
                    <div className="w-16 h-16 flex items-center justify-center">
                      <LogoMark conceptId={concept.id} config={cfg} size={64} />
                    </div>
                    <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                      App Icon
                    </span>
                  </div>

                  <div className="flex flex-col items-center justify-center gap-2">
                    <div className="w-16 h-16 rounded-lg bg-[#0D1015] border border-zinc-800 flex items-center justify-center">
                      <LogoMark conceptId={concept.id} config={cfg} size={16} />
                    </div>
                    <span className="text-[11px] font-mono tabular-nums text-zinc-500 dark:text-zinc-400">
                      16px Tab
                    </span>
                  </div>

                  <div className="flex flex-col items-center justify-center gap-2">
                    <div className="w-16 h-16 rounded-lg bg-zinc-100 dark:bg-zinc-900 border border-zinc-200 dark:border-zinc-800 flex items-center justify-center p-2.5">
                      <LogoMark
                        conceptId={concept.id}
                        config={{ ...cfg, enclosure: 'raw' }}
                        monochrome
                        monochromeColor="currentColor"
                        size={42}
                        className="text-zinc-900 dark:text-zinc-100"
                      />
                    </div>
                    <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                      Silhouette
                    </span>
                  </div>
                </div>

                {/* Test Row 2: Horizontal Wordmark Lockup */}
                <div className="py-5 border-b border-zinc-200/80 dark:border-zinc-800/80">
                  <p className="text-[11px] text-zinc-500 dark:text-zinc-400 mb-3">
                    Wordmark Lockup
                  </p>
                  <div className="flex items-center gap-3 px-4 py-3 rounded-lg bg-[#0D1015] border border-zinc-800/90">
                    <div className="w-7 h-7 shrink-0">
                      <LogoMark conceptId={concept.id} config={cfg} size={28} />
                    </div>
                    <span className="font-display text-sm font-semibold tracking-tight text-zinc-100">
                      vscodium-rust
                    </span>
                  </div>
                </div>

                {/* Test Row 3: Personal Concept Notes */}
                <div className="py-5 flex-1 flex flex-col">
                  <label
                    htmlFor={`notes-${concept.id}`}
                    className="text-xs font-medium text-zinc-700 dark:text-zinc-300 mb-2"
                  >
                    Direction Notes
                  </label>
                  <textarea
                    id={`notes-${concept.id}`}
                    rows={3}
                    value={notes[concept.id]}
                    onChange={(e) => onUpdateNote(concept.id, e.target.value)}
                    placeholder={`Write your thoughts on ${concept.title}...`}
                    className="w-full rounded-lg border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-[#0D1015] px-3 py-2 text-xs text-zinc-800 dark:text-zinc-200 placeholder:text-zinc-400 dark:placeholder:text-zinc-600 focus:outline-none focus:border-zinc-500 dark:focus:border-zinc-500 resize-none leading-relaxed"
                  />
                </div>

                {/* Footer Action */}
                <button
                  type="button"
                  onClick={() => {
                    onSelectConcept(concept.id);
                    document.getElementById('workbench')?.scrollIntoView({ behavior: 'smooth' });
                  }}
                  className={`w-full inline-flex items-center justify-center gap-2 px-4 py-2 text-xs font-medium rounded-lg border transition-colors cursor-pointer whitespace-nowrap ${
                    isActive
                      ? 'border-zinc-900 dark:border-zinc-200 bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950'
                      : 'border-zinc-200 dark:border-zinc-800 text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600'
                  }`}
                >
                  {isActive && <Check className="w-3.5 h-3.5" aria-hidden="true" />}
                  {isActive ? 'Editing in Workbench' : 'Load into Workbench'}
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
};
