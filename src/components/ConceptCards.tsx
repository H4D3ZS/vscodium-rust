import React, { useState } from 'react';
import { ArrowUpRight, Bookmark, Check } from 'lucide-react';
import { CONCEPTS } from '../data/concepts';
import { ConceptId, LogoConfig } from '../types/logo';
import { LogoMark } from './LogoMark';

interface ConceptCardsProps {
  activeConceptId: ConceptId;
  configs: Record<ConceptId, LogoConfig>;
  favoriteId: ConceptId | null;
  onSelectConcept: (id: ConceptId) => void;
  onToggleFavorite: (id: ConceptId) => void;
}

export const ConceptCards: React.FC<ConceptCardsProps> = ({
  activeConceptId,
  configs,
  favoriteId,
  onSelectConcept,
  onToggleFavorite,
}) => {
  const [previewMode, setPreviewMode] = useState<'render' | 'vector'>('render');
  const [failedImages, setFailedImages] = useState<Record<string, boolean>>({});

  return (
    <section id="concepts" className="scroll-mt-24">
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between mb-8">
        <div className="max-w-2xl">
          <p className="text-xs font-medium text-zinc-500 dark:text-zinc-400 mb-2">
            Three Visual Directions · H4D3ZS/vscodium-rust
          </p>
          <h2 className="text-2xl sm:text-3xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">
            Explore the core logo concepts
          </h2>
        </div>

        <div
          className="inline-flex items-center p-1 rounded-lg bg-zinc-200/80 dark:bg-zinc-900 border border-zinc-300/70 dark:border-zinc-800 self-start sm:self-auto"
          role="group"
          aria-label="Concept preview style"
        >
          <button
            type="button"
            onClick={() => setPreviewMode('render')}
            className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              previewMode === 'render'
                ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                : 'text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
            }`}
          >
            3D Material Study
          </button>
          <button
            type="button"
            onClick={() => setPreviewMode('vector')}
            className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
              previewMode === 'vector'
                ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                : 'text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
            }`}
          >
            Live Editable Vector
          </button>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
        {CONCEPTS.map((concept) => {
          const isActive = activeConceptId === concept.id;
          const isFav = favoriteId === concept.id;
          const config = configs[concept.id];
          const imgFailed = failedImages[concept.id];

          return (
            <article
              key={concept.id}
              className={`group flex flex-col rounded-2xl border transition-colors duration-200 overflow-hidden bg-white dark:bg-[#12151B] ${
                isActive
                  ? 'border-zinc-900 dark:border-zinc-400'
                  : 'border-zinc-200 dark:border-zinc-800/90 hover:border-zinc-400 dark:hover:border-zinc-700'
              }`}
            >
              {/* Visual Frame */}
              <button
                type="button"
                onClick={() => onSelectConcept(concept.id)}
                className="relative aspect-square w-full overflow-hidden bg-[#14171D] text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-amber-500 cursor-pointer"
                aria-label={`Select ${concept.title} for refinement`}
                aria-pressed={isActive}
              >
                {previewMode === 'render' && !imgFailed ? (
                  <img
                    src={concept.renderImagePath}
                    alt={`${concept.title} 3D industrial app icon render`}
                    width={640}
                    height={640}
                    loading="lazy"
                    decoding="async"
                    referrerPolicy="no-referrer"
                    onError={() =>
                      setFailedImages((prev) => ({ ...prev, [concept.id]: true }))
                    }
                    className="h-full w-full object-cover transition-transform duration-300 ease-out group-hover:scale-[1.03]"
                  />
                ) : (
                  <div className="h-full w-full flex items-center justify-center p-10 bg-gradient-to-b from-[#171B22] to-[#0E1015]">
                    <div className="w-full max-w-[240px] aspect-square transition-transform duration-300 ease-out group-hover:scale-[1.03]">
                      <LogoMark conceptId={concept.id} config={config} />
                    </div>
                  </div>
                )}

                {/* Subtle bottom scrim strictly for contrast on active indicator */}
                {isActive && (
                  <div aria-hidden="true" className="absolute inset-x-0 bottom-0 h-20 bg-gradient-to-t from-black/75 via-black/30 to-transparent pointer-events-none flex items-end justify-between px-5 pb-4">
                    <span className="text-xs font-medium text-white tracking-wide flex items-center gap-1.5">
                      <Check className="w-3.5 h-3.5" aria-hidden="true" />
                      Active in Workbench
                    </span>
                  </div>
                )}
              </button>

              {/* Editorial Brief Body */}
              <div className="flex flex-col flex-1 p-6">
                <div className="flex items-start justify-between gap-4 mb-3">
                  <div>
                    <p className="text-xs text-zinc-500 dark:text-zinc-400 mb-1 tabular-nums">
                      {concept.indexLabel} · {concept.focus}
                    </p>
                    <h3 className="text-lg font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">
                      {concept.title}
                    </h3>
                  </div>

                  <button
                    type="button"
                    onClick={() => onToggleFavorite(concept.id)}
                    aria-label={isFav ? `Remove ${concept.title} from shortlist` : `Shortlist ${concept.title}`}
                    aria-pressed={isFav}
                    className={`p-2 rounded-lg border transition-colors shrink-0 cursor-pointer ${
                      isFav
                        ? 'border-amber-500/60 bg-amber-500/10 text-amber-600 dark:text-amber-400'
                        : 'border-zinc-200 dark:border-zinc-800 text-zinc-500 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-100 hover:border-zinc-300 dark:hover:border-zinc-700'
                    }`}
                  >
                    <Bookmark
                      className="w-4 h-4"
                      fill={isFav ? 'currentColor' : 'none'}
                      aria-hidden="true"
                    />
                  </button>
                </div>

                <dl className="space-y-3 text-sm text-zinc-600 dark:text-zinc-400 flex-1">
                  <div>
                    <dt className="text-xs font-medium text-zinc-900 dark:text-zinc-200 mb-0.5">
                      The Shape
                    </dt>
                    <dd className="leading-relaxed">{concept.shapeSummary}</dd>
                  </div>
                  <div>
                    <dt className="text-xs font-medium text-zinc-900 dark:text-zinc-200 mb-0.5">
                      The Meaning
                    </dt>
                    <dd className="leading-relaxed">{concept.meaningSummary}</dd>
                  </div>
                </dl>

                <div className="mt-5 pt-4 border-t border-zinc-200/80 dark:border-zinc-800/80 flex items-center justify-between gap-3">
                  <p className="text-xs text-zinc-500 dark:text-zinc-400 truncate">
                    {concept.vibe}
                  </p>
                  <button
                    type="button"
                    onClick={() => {
                      onSelectConcept(concept.id);
                      document.getElementById('workbench')?.scrollIntoView({ behavior: 'smooth' });
                    }}
                    className="inline-flex items-center gap-1 text-xs font-semibold text-zinc-900 dark:text-zinc-100 hover:underline whitespace-nowrap shrink-0 cursor-pointer"
                  >
                    Refine
                    <ArrowUpRight className="w-3.5 h-3.5" aria-hidden="true" />
                  </button>
                </div>
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
};
