import React, { useState } from 'react';
import {
  Check,
  Copy,
  Download,
  Grid,
  Image as ImageIcon,
  RotateCcw,
  SlidersHorizontal,
} from 'lucide-react';
import { CONCEPTS, getConceptById } from '../data/concepts';
import {
  ConceptId,
  EnclosureShape,
  LogoConfig,
  StageBackdrop,
} from '../types/logo';
import { downloadPng, downloadSvg, serializeCleanSvg } from '../utils/exportLogo';
import { LogoMark } from './LogoMark';

interface WorkbenchProps {
  activeConceptId: ConceptId;
  config: LogoConfig;
  svgRef: React.RefObject<SVGSVGElement | null>;
  onSelectConcept: (id: ConceptId) => void;
  onUpdateConfig: (patch: Partial<LogoConfig>) => void;
  onResetConcept: () => void;
}

const ENCLOSURE_OPTIONS: { id: EnclosureShape; label: string }[] = [
  { id: 'squircle', label: 'Squircle' },
  { id: 'circle', label: 'Circle' },
  { id: 'square', label: 'Square' },
  { id: 'raw', label: 'Raw Mark' },
];

const BACKDROP_OPTIONS: { id: StageBackdrop; label: string }[] = [
  { id: 'charcoal', label: 'Charcoal' },
  { id: 'graphite', label: 'Graphite' },
  { id: 'light', label: 'Light' },
  { id: 'alpha', label: 'Alpha' },
];

const PNG_SIZES = [512, 256, 128, 64, 32, 16];

export const Workbench: React.FC<WorkbenchProps> = ({
  activeConceptId,
  config,
  svgRef,
  onSelectConcept,
  onUpdateConfig,
  onResetConcept,
}) => {
  const concept = getConceptById(activeConceptId);

  const [stageMode, setStageMode] = useState<'vector' | 'render'>('vector');
  const [backdrop, setBackdrop] = useState<StageBackdrop>('charcoal');
  const [showBlueprint, setShowBlueprint] = useState(false);
  const [monochrome, setMonochrome] = useState(false);
  const [pngSize, setPngSize] = useState<number>(512);
  const [copiedSvg, setCopiedSvg] = useState(false);
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [renderFallback, setRenderFallback] = useState(false);

  const backdropClass: Record<StageBackdrop, string> = {
    charcoal: 'bg-[#0A0C10]',
    graphite: 'bg-[#1D2129]',
    light: 'bg-[#F4F5F7]',
    alpha: 'bg-alpha-grid-dark',
  };

  const monochromeColor = backdrop === 'light' ? '#111317' : '#F4F4F5';

  const handleCopySvg = async () => {
    if (!svgRef.current) return;
    try {
      const code = serializeCleanSvg(svgRef.current);
      await navigator.clipboard.writeText(code);
      setCopiedSvg(true);
      setTimeout(() => setCopiedSvg(false), 1800);
    } catch {
      setExportStatus('Clipboard unavailable');
      setTimeout(() => setExportStatus(null), 2000);
    }
  };

  const handleDownloadSvg = () => {
    if (!svgRef.current) return;
    downloadSvg(svgRef.current, `vscodium-rust-${concept.id}-${config.variant}.svg`);
    setExportStatus('Saved SVG');
    setTimeout(() => setExportStatus(null), 1800);
  };

  const handleDownloadPng = async () => {
    if (!svgRef.current) return;
    try {
      await downloadPng(
        svgRef.current,
        pngSize,
        `vscodium-rust-${concept.id}-${config.variant}`
      );
      setExportStatus(`Saved ${pngSize}px PNG`);
      setTimeout(() => setExportStatus(null), 1800);
    } catch {
      setExportStatus('PNG export failed');
      setTimeout(() => setExportStatus(null), 2200);
    }
  };

  return (
    <section id="workbench" className="scroll-mt-24">
      <div className="flex flex-col gap-4 md:flex-row md:items-end md:justify-between mb-6">
        <div>
          <p className="text-xs font-medium text-zinc-500 dark:text-zinc-400 mb-2">
            Interactive Refinement Workbench
          </p>
          <h2 className="text-2xl sm:text-3xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">
            Tune geometry, finish, and proportion
          </h2>
        </div>

        <div
          className="inline-flex max-w-full flex-wrap items-center p-1 rounded-lg bg-zinc-200/80 dark:bg-zinc-900 border border-zinc-300/70 dark:border-zinc-800 self-start md:self-auto"
          role="group"
          aria-label="Select logo concept"
        >
          {CONCEPTS.map((c) => {
            const active = c.id === activeConceptId;
            return (
              <button
                key={c.id}
                type="button"
                aria-pressed={active}
                onClick={() => {
                  onSelectConcept(c.id);
                  setRenderFallback(false);
                }}
                className={`px-3.5 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                  active
                    ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                    : 'text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
                }`}
              >
                {c.indexLabel}. {c.title.replace('The ', '')}
              </button>
            );
          })}
        </div>
      </div>

      {/* Main 2-column split: Stage + Inspector */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        {/* Stage Canvas (7 cols) */}
        <div className="lg:col-span-7 flex flex-col rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] overflow-hidden">
          {/* Stage Top Toolbar */}
          <div className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5 border-b border-zinc-200 dark:border-zinc-800/90">
            <div className="inline-flex items-center gap-1 p-1 rounded-lg bg-zinc-100 dark:bg-zinc-900/90">
              <button
                type="button"
                onClick={() => setStageMode('vector')}
                className={`px-2.5 py-1 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                  stageMode === 'vector'
                    ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                    : 'text-zinc-500 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
                }`}
              >
                Live Vector
              </button>
              <button
                type="button"
                onClick={() => setStageMode('render')}
                className={`px-2.5 py-1 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                  stageMode === 'render'
                    ? 'bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-50 shadow-xs'
                    : 'text-zinc-500 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
                }`}
              >
                3D Material
              </button>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {stageMode === 'vector' && (
                <>
                  <button
                    type="button"
                    onClick={() => setShowBlueprint((v) => !v)}
                    aria-pressed={showBlueprint}
                    className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-md border transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                      showBlueprint
                        ? 'border-sky-500/60 bg-sky-500/10 text-sky-600 dark:text-sky-400'
                        : 'border-zinc-200 dark:border-zinc-800 text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-100'
                    }`}
                  >
                    <Grid className="w-3.5 h-3.5" aria-hidden="true" />
                    Guides
                  </button>
                  <button
                    type="button"
                    onClick={() => setMonochrome((v) => !v)}
                    aria-pressed={monochrome}
                    className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-md border transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                      monochrome
                        ? 'border-zinc-900 dark:border-zinc-300 bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950'
                        : 'border-zinc-200 dark:border-zinc-800 text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-100'
                    }`}
                  >
                    Silhouette
                  </button>
                </>
              )}

              <div
                className="inline-flex items-center gap-1 pl-2 border-l border-zinc-200 dark:border-zinc-800"
                role="group"
                aria-label="Canvas surface"
              >
                {BACKDROP_OPTIONS.map((b) => (
                  <button
                    key={b.id}
                    type="button"
                    onClick={() => setBackdrop(b.id)}
                    className={`px-2 py-1 text-xs font-medium rounded transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                      backdrop === b.id
                        ? 'bg-zinc-200 dark:bg-zinc-800 text-zinc-900 dark:text-zinc-100'
                        : 'text-zinc-500 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-200'
                    }`}
                  >
                    {b.label}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Optical Preview Viewport */}
          <div
            className={`relative flex-1 min-h-[380px] sm:min-h-[460px] flex items-center justify-center p-8 sm:p-12 transition-colors duration-200 ${backdropClass[backdrop]}`}
          >
            {stageMode === 'vector' ? (
              <div className="w-full max-w-[320px] sm:max-w-[360px] aspect-square drop-shadow-[0_24px_48px_rgba(0,0,0,0.45)]">
                <LogoMark
                  svgRef={svgRef}
                  conceptId={activeConceptId}
                  config={config}
                  monochrome={monochrome}
                  monochromeColor={monochromeColor}
                  showBlueprint={showBlueprint}
                />
              </div>
            ) : !renderFallback ? (
              <div className="w-full max-w-[360px] aspect-square rounded-[22%] overflow-hidden shadow-2xl border border-white/10">
                <img
                  src={concept.renderImagePath}
                  alt={`${concept.title} 3D studio material render`}
                  width={640}
                  height={640}
                  loading="lazy"
                  decoding="async"
                  referrerPolicy="no-referrer"
                  onError={() => setRenderFallback(true)}
                  className="w-full h-full object-cover"
                />
              </div>
            ) : (
              <div className="flex flex-col items-center justify-center gap-2 text-zinc-400">
                <ImageIcon className="w-8 h-8" aria-hidden="true" />
                <p className="text-sm">{concept.title} material study</p>
              </div>
            )}

            {/* Keep hidden exportable SVG mounted when viewing 3D material mode so Export still works seamlessly */}
            {stageMode === 'render' && (
              <div className="sr-only" aria-hidden="true">
                <LogoMark
                  svgRef={svgRef}
                  conceptId={activeConceptId}
                  config={config}
                />
              </div>
            )}
          </div>

          {/* Stage Footer Readout */}
          <div className="flex flex-wrap items-center justify-between gap-3 px-5 py-3 border-t border-zinc-200 dark:border-zinc-800/90 text-xs text-zinc-500 dark:text-zinc-400">
            <div className="flex items-center gap-2 font-mono tabular-nums">
              <span>512 × 512</span>
              <span aria-hidden="true">·</span>
              <span>{config.enclosure}</span>
              <span aria-hidden="true">·</span>
              <span>{config.accent.toUpperCase()}</span>
            </div>
            <p className="text-zinc-500 dark:text-zinc-400">
              {concept.variants.find((v) => v.id === config.variant)?.description}
            </p>
          </div>
        </div>

        {/* Right Parametric Inspector (5 cols) */}
        <div className="lg:col-span-5 flex flex-col rounded-2xl border border-zinc-200 dark:border-zinc-800/90 bg-white dark:bg-[#12151B] p-6">
          <div className="flex items-center justify-between gap-3 pb-4 border-b border-zinc-200 dark:border-zinc-800/80">
            <div className="flex items-center gap-2">
              <SlidersHorizontal
                className="w-4 h-4 text-zinc-500 dark:text-zinc-400"
                aria-hidden="true"
              />
              <h3 className="text-base font-semibold text-zinc-900 dark:text-zinc-50">
                {concept.title}
              </h3>
            </div>
            <button
              type="button"
              onClick={onResetConcept}
              className="inline-flex items-center gap-1.5 text-xs font-medium text-zinc-500 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-100 transition-colors cursor-pointer whitespace-nowrap shrink-0"
            >
              <RotateCcw className="w-3.5 h-3.5" aria-hidden="true" />
              Reset
            </button>
          </div>

          <div className="space-y-6 py-5 flex-1">
            {/* Sub-variant geometry selector */}
            <div>
              <label className="block text-xs font-medium text-zinc-700 dark:text-zinc-300 mb-2">
                Structural Variant
              </label>
              <div className="grid grid-cols-3 gap-2">
                {concept.variants.map((variant) => {
                  const selected = config.variant === variant.id;
                  return (
                    <button
                      key={variant.id}
                      type="button"
                      onClick={() => {
                        onUpdateConfig({ variant: variant.id });
                        setStageMode('vector');
                      }}
                      className={`px-3 py-2 text-xs font-medium rounded-lg border transition-colors whitespace-nowrap truncate cursor-pointer ${
                        selected
                          ? 'border-zinc-900 dark:border-zinc-200 bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950'
                          : 'border-zinc-200 dark:border-zinc-800 text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600'
                      }`}
                    >
                      {variant.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Color Finish Presets + Custom Accent */}
            <div>
              <div className="flex items-center justify-between mb-2">
                <label className="text-xs font-medium text-zinc-700 dark:text-zinc-300">
                  Color Finish
                </label>
                <label className="inline-flex items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400 cursor-pointer">
                  <span>Custom Accent</span>
                  <input
                    type="color"
                    value={config.accent}
                    onChange={(e) => {
                      onUpdateConfig({
                        paletteId: 'custom',
                        accent: e.target.value,
                        accentSecondary: e.target.value,
                      });
                      setStageMode('vector');
                    }}
                    className="w-6 h-6 rounded border border-zinc-300 dark:border-zinc-700 bg-transparent cursor-pointer"
                    aria-label="Pick custom accent color"
                  />
                </label>
              </div>
              <div className="grid grid-cols-2 gap-2">
                {concept.palettes.map((palette) => {
                  const selected = config.paletteId === palette.id;
                  return (
                    <button
                      key={palette.id}
                      type="button"
                      onClick={() => {
                        onUpdateConfig({
                          paletteId: palette.id,
                          accent: palette.accent,
                          accentSecondary: palette.accentSecondary,
                          surface: palette.surface,
                          surfaceEdge: palette.surfaceEdge,
                        });
                        setStageMode('vector');
                      }}
                      className={`flex items-center gap-2.5 px-3 py-2 rounded-lg border text-left transition-colors cursor-pointer ${
                        selected
                          ? 'border-zinc-900 dark:border-zinc-300 bg-zinc-100 dark:bg-zinc-800/80 text-zinc-900 dark:text-zinc-50'
                          : 'border-zinc-200 dark:border-zinc-800 text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600'
                      }`}
                    >
                      <span
                        className="w-4 h-4 rounded-sm shrink-0 border border-black/20 dark:border-white/15"
                        style={{ backgroundColor: palette.accent }}
                        aria-hidden="true"
                      />
                      <span className="text-xs font-medium truncate">
                        {palette.name}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Icon Enclosure Shape */}
            <div>
              <label className="block text-xs font-medium text-zinc-700 dark:text-zinc-300 mb-2">
                Icon Container
              </label>
              <div className="grid grid-cols-4 gap-2">
                {ENCLOSURE_OPTIONS.map((opt) => {
                  const selected = config.enclosure === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => {
                        onUpdateConfig({ enclosure: opt.id });
                        setStageMode('vector');
                      }}
                      className={`px-2 py-2 text-xs font-medium rounded-lg border transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                        selected
                          ? 'border-zinc-900 dark:border-zinc-200 bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950'
                          : 'border-zinc-200 dark:border-zinc-800 text-zinc-600 dark:text-zinc-400 hover:border-zinc-400 dark:hover:border-zinc-600'
                      }`}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Parametric Sliders */}
            <div className="space-y-4 pt-2 border-t border-zinc-200/80 dark:border-zinc-800/80">
              {/* Concept-specific geometry control */}
              <div>
                <div className="flex items-center justify-between text-xs mb-1.5">
                  <label
                    htmlFor="slider-geometry"
                    className="font-medium text-zinc-700 dark:text-zinc-300"
                  >
                    {concept.geometryLabel}
                  </label>
                  <span className="font-mono tabular-nums text-zinc-500 dark:text-zinc-400">
                    {config.geometryParam}
                    {concept.geometryUnit}
                  </span>
                </div>
                <input
                  id="slider-geometry"
                  type="range"
                  min={concept.geometryMin}
                  max={concept.geometryMax}
                  step={1}
                  value={config.geometryParam}
                  onChange={(e) => {
                    onUpdateConfig({ geometryParam: Number(e.target.value) });
                    setStageMode('vector');
                  }}
                  style={{ color: config.accent }}
                  className="studio-slider w-full bg-zinc-200 dark:bg-zinc-800"
                />
              </div>

              {/* Optical Scale */}
              <div>
                <div className="flex items-center justify-between text-xs mb-1.5">
                  <label
                    htmlFor="slider-scale"
                    className="font-medium text-zinc-700 dark:text-zinc-300"
                  >
                    Mark Optical Scale
                  </label>
                  <span className="font-mono tabular-nums text-zinc-500 dark:text-zinc-400">
                    {config.scale}%
                  </span>
                </div>
                <input
                  id="slider-scale"
                  type="range"
                  min={60}
                  max={96}
                  step={1}
                  value={config.scale}
                  onChange={(e) => {
                    onUpdateConfig({ scale: Number(e.target.value) });
                    setStageMode('vector');
                  }}
                  style={{ color: config.accent }}
                  className="studio-slider w-full bg-zinc-200 dark:bg-zinc-800"
                />
              </div>

              {/* Ambient Glow / Luminance */}
              <div>
                <div className="flex items-center justify-between text-xs mb-1.5">
                  <label
                    htmlFor="slider-glow"
                    className="font-medium text-zinc-700 dark:text-zinc-300"
                  >
                    Accent Luminance
                  </label>
                  <span className="font-mono tabular-nums text-zinc-500 dark:text-zinc-400">
                    {config.glow}%
                  </span>
                </div>
                <input
                  id="slider-glow"
                  type="range"
                  min={0}
                  max={100}
                  step={1}
                  value={config.glow}
                  onChange={(e) => {
                    onUpdateConfig({ glow: Number(e.target.value) });
                    setStageMode('vector');
                  }}
                  style={{ color: config.accent }}
                  className="studio-slider w-full bg-zinc-200 dark:bg-zinc-800"
                />
              </div>

              {/* Surface Metallic Contrast */}
              <div>
                <div className="flex items-center justify-between text-xs mb-1.5">
                  <label
                    htmlFor="slider-contrast"
                    className="font-medium text-zinc-700 dark:text-zinc-300"
                  >
                    Surface Facet Contrast
                  </label>
                  <span className="font-mono tabular-nums text-zinc-500 dark:text-zinc-400">
                    {config.contrast}%
                  </span>
                </div>
                <input
                  id="slider-contrast"
                  type="range"
                  min={20}
                  max={100}
                  step={1}
                  value={config.contrast}
                  onChange={(e) => {
                    onUpdateConfig({ contrast: Number(e.target.value) });
                    setStageMode('vector');
                  }}
                  style={{ color: config.accent }}
                  className="studio-slider w-full bg-zinc-200 dark:bg-zinc-800"
                />
              </div>
            </div>
          </div>

          {/* Export Actions */}
          <div className="pt-4 border-t border-zinc-200 dark:border-zinc-800/80 space-y-3">
            <div className="grid grid-cols-2 gap-2.5">
              <button
                type="button"
                onClick={handleDownloadSvg}
                className="inline-flex items-center justify-center gap-2 px-4 py-2.5 text-xs font-semibold rounded-lg text-zinc-950 transition-opacity hover:opacity-90 whitespace-nowrap shrink-0 cursor-pointer"
                style={{ backgroundColor: config.accent }}
              >
                <Download className="w-3.5 h-3.5" aria-hidden="true" />
                Download SVG
              </button>
              <button
                type="button"
                onClick={handleCopySvg}
                className="inline-flex items-center justify-center gap-2 px-4 py-2.5 text-xs font-medium rounded-lg border border-zinc-300 dark:border-zinc-700 text-zinc-900 dark:text-zinc-100 hover:bg-zinc-100 dark:hover:bg-zinc-800/70 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
              >
                {copiedSvg ? (
                  <>
                    <Check className="w-3.5 h-3.5" aria-hidden="true" />
                    Copied SVG
                  </>
                ) : (
                  <>
                    <Copy className="w-3.5 h-3.5" aria-hidden="true" />
                    Copy SVG
                  </>
                )}
              </button>
            </div>

            <div className="flex items-center gap-2">
              <select
                value={pngSize}
                onChange={(e) => setPngSize(Number(e.target.value))}
                aria-label="Select PNG resolution"
                className="px-3 py-2 text-xs font-mono rounded-lg border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-900 text-zinc-800 dark:text-zinc-200 cursor-pointer"
              >
                {PNG_SIZES.map((s) => (
                  <option key={s} value={s}>
                    {s} × {s} px
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={handleDownloadPng}
                className="flex-1 inline-flex items-center justify-center gap-2 px-4 py-2 text-xs font-medium rounded-lg border border-zinc-200 dark:border-zinc-800 text-zinc-700 dark:text-zinc-300 hover:border-zinc-400 dark:hover:border-zinc-600 hover:text-zinc-950 dark:hover:text-zinc-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" aria-hidden="true" />
                Export PNG
              </button>
            </div>

            {exportStatus && (
              <p className="text-xs text-zinc-500 dark:text-zinc-400 text-center" role="status">
                {exportStatus}
              </p>
            )}
          </div>
        </div>
      </div>
    </section>
  );
};
