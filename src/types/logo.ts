export type ConceptId = 'velocity-shard' | 'silent-core' | 'modular-nexus';

export type VelocityVariant = 'prism' | 'delta' | 'wedge';
export type SilentCoreVariant = 'eclipse' | 'halo' | 'lens';
export type ModularNexusVariant = 'interlock-v' | 'tri-hub' | 'monolith-c';

export type ConceptVariant = VelocityVariant | SilentCoreVariant | ModularNexusVariant;

export type EnclosureShape = 'squircle' | 'circle' | 'square' | 'raw';

export type StageBackdrop = 'charcoal' | 'graphite' | 'light' | 'alpha';

export interface PalettePreset {
  id: string;
  name: string;
  accent: string;
  accentSecondary: string;
  surface: string;
  surfaceEdge: string;
}

export interface VariantDefinition {
  id: ConceptVariant;
  label: string;
  description: string;
}

export interface LogoConfig {
  variant: ConceptVariant;
  paletteId: string;
  accent: string;
  accentSecondary: string;
  surface: string;
  surfaceEdge: string;
  enclosure: EnclosureShape;
  scale: number;        // 60 - 95 (%)
  glow: number;         // 0 - 100 (%)
  contrast: number;     // 20 - 100 (%)
  geometryParam: number; // Concept-specific parameter (-15..15 angle, -35..35 tilt, 0..14 gap)
}

export interface ConceptDefinition {
  id: ConceptId;
  indexLabel: string;
  title: string;
  focus: string;
  shapeSummary: string;
  meaningSummary: string;
  vibe: string;
  colorBrief: string;
  renderImagePath: string;
  geometryLabel: string;
  geometryUnit: string;
  geometryMin: number;
  geometryMax: number;
  variants: VariantDefinition[];
  palettes: PalettePreset[];
  defaultConfig: LogoConfig;
}
