import React, { useId } from 'react';
import { ConceptId, LogoConfig } from '../types/logo';

interface LogoMarkProps {
  conceptId: ConceptId;
  config: LogoConfig;
  size?: number | string;
  monochrome?: boolean;
  monochromeColor?: string;
  showBlueprint?: boolean;
  className?: string;
  svgRef?: React.RefObject<SVGSVGElement | null>;
}

/**
 * Computes a subtly brighter or darker hex color for metallic bevel shading.
 */
function shiftHex(hex: string, amount: number): string {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return hex;
  const num = parseInt(clean, 16);
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  const r = clamp((num >> 16) + amount);
  const g = clamp(((num >> 8) & 0xff) + amount);
  const b = clamp((num & 0xff) + amount);
  return `#${((1 << 24) + (r << 16) + (g << 8) + b).toString(16).slice(1)}`;
}

export const LogoMark: React.FC<LogoMarkProps> = ({
  conceptId,
  config,
  size = '100%',
  monochrome = false,
  monochromeColor = '#E4E4E7',
  showBlueprint = false,
  className = '',
  svgRef,
}) => {
  const rawId = useId();
  const uid = rawId.replace(/[^a-zA-Z0-9_-]/g, '');

  const scaleFactor = config.scale / 100;
  const glowOpacity = Math.max(0, Math.min(1, config.glow / 100));
  const contrastFactor = config.contrast / 100;

  const accent = monochrome ? monochromeColor : config.accent;
  const accentLight = monochrome
    ? monochromeColor
    : config.accentSecondary || shiftHex(config.accent, 65);
  const accentDark = monochrome ? monochromeColor : shiftHex(config.accent, -55);

  // Anodized metal & ceramic facet colors modulated by contrast slider
  const metalLight = monochrome
    ? monochromeColor
    : shiftHex('#525B6B', Math.round((contrastFactor - 0.5) * 70));
  const metalMid = monochrome
    ? monochromeColor
    : shiftHex('#2B303A', Math.round((contrastFactor - 0.5) * 35));
  const metalDark = monochrome
    ? monochromeColor
    : shiftHex('#14171D', Math.round((0.5 - contrastFactor) * 20));

  const bgTop = shiftHex(config.surface, 14);
  const bgBottom = shiftHex(config.surface, -10);

  const renderEnclosure = () => {
    if (config.enclosure === 'raw' || monochrome) return null;

    const rimStroke = config.surfaceEdge;

    if (config.enclosure === 'circle') {
      return (
        <g>
          <circle cx="256" cy="256" r="240" fill={`url(#bg-${uid})`} />
          <circle
            cx="256"
            cy="256"
            r="238"
            fill="none"
            stroke={`url(#rim-${uid})`}
            strokeWidth="4"
          />
        </g>
      );
    }

    if (config.enclosure === 'square') {
      return (
        <g>
          <rect x="16" y="16" width="480" height="480" rx="28" fill={`url(#bg-${uid})`} />
          <rect
            x="18"
            y="18"
            width="476"
            height="476"
            rx="26"
            fill="none"
            stroke={rimStroke}
            strokeWidth="3"
            strokeOpacity="0.85"
          />
        </g>
      );
    }

    // Default: Apple/macOS-style continuous squircle
    return (
      <g>
        <rect x="16" y="16" width="480" height="480" rx="112" fill={`url(#bg-${uid})`} />
        <rect
          x="18"
          y="18"
          width="476"
          height="476"
          rx="110"
          fill="none"
          stroke={`url(#rim-${uid})`}
          strokeWidth="3.5"
        />
      </g>
    );
  };

  const renderVelocityShard = () => {
    const rake = config.geometryParam; // -18..18 deg

    if (config.variant === 'delta') {
      // Twin aerodynamic darts carving a razor-sharp negative-space channel
      return (
        <g transform={`rotate(${rake}, 256, 256)`}>
          {!monochrome && glowOpacity > 0.05 && (
            <polygon
              points="406,104 206,304 108,408 260,348 348,260"
              fill={accent}
              opacity={glowOpacity * 0.24}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Upper primary dart */}
          <polygon
            points="414,98 118,224 218,254 274,218"
            fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
          />
          <polygon
            points="414,98 274,218 218,254 242,272"
            fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
            opacity={monochrome ? 0.65 : 1}
          />
          {/* Lower speed blade */}
          <polygon
            points="414,98 292,294 256,294 226,396 368,252"
            fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
          />
          {/* Razor accent leading bevel */}
          <polygon
            points="414,98 262,272 226,396 286,292"
            fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
            opacity={monochrome ? 0.85 : 0.95}
          />
          {/* Trailing wake sliver */}
          <polygon
            points="184,296 98,414 214,326"
            fill={monochrome ? monochromeColor : accentLight}
            opacity={monochrome ? 0.55 : 0.9}
          />
        </g>
      );
    }

    if (config.variant === 'wedge') {
      // Aggressive forward-swept stealth monoblade chevron
      return (
        <g transform={`rotate(${rake}, 256, 256)`}>
          {!monochrome && glowOpacity > 0.05 && (
            <polygon
              points="132,120 412,256 132,392 212,256"
              fill={accent}
              opacity={glowOpacity * 0.25}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Outer upper wing */}
          <polygon
            points="112,114 422,256 244,256 184,186"
            fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
          />
          {/* Outer lower wing */}
          <polygon
            points="112,398 422,256 244,256 184,326"
            fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
          />
          {/* Machined accent leading shear edge */}
          <polygon
            points="112,114 422,256 376,256 152,150"
            fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
            opacity={monochrome ? 0.7 : 1}
          />
          {/* Inner razor needle */}
          <polygon
            points="158,218 290,256 158,294 196,256"
            fill={monochrome ? monochromeColor : accentLight}
            opacity={monochrome ? 0.5 : 0.92}
          />
        </g>
      );
    }

    // Default 'prism': Razor-sharp faceted diagonal crystal shard (matches Concept 1 render)
    return (
      <g transform={`rotate(${rake}, 256, 256)`}>
        {!monochrome && glowOpacity > 0.05 && (
          <polygon
            points="406,106 300,312 106,406 212,200"
            fill={accent}
            opacity={glowOpacity * 0.3}
            filter={`url(#glow-${uid})`}
          />
        )}
        {/* Outer machined metallic copper/blue bevel frame */}
        <polygon
          points="414,98 308,316 98,414 204,196"
          fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
        />
        {/* Lower bevel shadow facet */}
        {!monochrome && (
          <polygon
            points="414,98 308,316 98,414 274,274"
            fill={accentDark}
            opacity="0.48"
          />
        )}
        {/* Inner brushed dark titanium upper facet */}
        <polygon
          points="374,138 220,214 138,374 260,252"
          fill={monochrome ? (config.surface === '#FFFFFF' ? '#FFFFFF' : '#0B0D10') : `url(#metalA-${uid})`}
          opacity={monochrome ? 0.35 : 1}
        />
        {/* Inner brushed dark titanium lower facet */}
        <polygon
          points="374,138 292,298 138,374 260,252"
          fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
          opacity={monochrome ? 0.65 : 1}
        />
        {/* Crisp center specular ridge */}
        {!monochrome && (
          <line
            x1="398"
            y1="114"
            x2="114"
            y2="398"
            stroke={accentLight}
            strokeWidth="2.5"
            strokeOpacity="0.65"
          />
        )}
      </g>
    );
  };

  const renderSilentCore = () => {
    const tilt = config.geometryParam; // -36..36 deg

    if (config.variant === 'halo') {
      // Concentric calm core with calibrated asymmetric glowing crescent halo
      return (
        <g transform={`rotate(${tilt}, 256, 256)`}>
          {!monochrome && glowOpacity > 0.05 && (
            <circle
              cx="256"
              cy="256"
              r="142"
              fill="none"
              stroke={accent}
              strokeWidth="22"
              opacity={glowOpacity * 0.32}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Subtle full technical orbit hairline */}
          <circle
            cx="256"
            cy="256"
            r="144"
            fill="none"
            stroke={monochrome ? monochromeColor : accent}
            strokeWidth="3"
            strokeOpacity={monochrome ? 0.35 : 0.25}
          />
          {/* Luminous energy crescent arc */}
          <path
            d="M 131 184 A 144 144 0 1 1 364 352"
            fill="none"
            stroke={monochrome ? monochromeColor : `url(#ringGrad-${uid})`}
            strokeWidth="12"
            strokeLinecap="round"
          />
          {/* Satin matte ceramic core */}
          <circle
            cx="256"
            cy="256"
            r="96"
            fill={monochrome ? monochromeColor : `url(#orbGrad-${uid})`}
          />
          {/* Subtle inner rim reflection */}
          {!monochrome && (
            <circle
              cx="256"
              cy="256"
              r="95"
              fill="none"
              stroke={accentLight}
              strokeWidth="2"
              strokeOpacity={0.18 + glowOpacity * 0.25}
            />
          )}
        </g>
      );
    }

    if (config.variant === 'lens') {
      // Dual balanced orbital arcs cradling a calm dark sphere
      return (
        <g transform={`rotate(${tilt}, 256, 256)`}>
          {!monochrome && glowOpacity > 0.05 && (
            <circle
              cx="256"
              cy="256"
              r="116"
              fill={accent}
              opacity={glowOpacity * 0.24}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Left & Right containment arcs */}
          <path
            d="M 190 112 A 158 158 0 0 0 190 400"
            fill="none"
            stroke={monochrome ? monochromeColor : `url(#ringGrad-${uid})`}
            strokeWidth="13"
            strokeLinecap="round"
          />
          <path
            d="M 322 112 A 158 158 0 0 1 322 400"
            fill="none"
            stroke={monochrome ? monochromeColor : `url(#ringGrad-${uid})`}
            strokeWidth="13"
            strokeLinecap="round"
            strokeOpacity={monochrome ? 0.7 : 0.72}
          />
          {/* Central satin orb */}
          <circle
            cx="256"
            cy="256"
            r="94"
            fill={monochrome ? monochromeColor : `url(#orbGrad-${uid})`}
          />
          {!monochrome && (
            <circle
              cx="256"
              cy="256"
              r="93"
              fill="none"
              stroke="#FFFFFF"
              strokeWidth="1.5"
              strokeOpacity="0.14"
            />
          )}
        </g>
      );
    }

    // Default 'eclipse': Matte dark ceramic orb + tilted orbital glow ring cleanly clipped behind/in-front
    return (
      <g>
        {/* Ambient subsurface halo behind orb */}
        {!monochrome && glowOpacity > 0.05 && (
          <circle
            cx="256"
            cy="256"
            r="116"
            fill={accent}
            opacity={glowOpacity * 0.38}
            filter={`url(#glowBig-${uid})`}
          />
        )}

        {/* Back half of the orbital ring (behind the sphere) */}
        <g transform={`rotate(${tilt}, 256, 256)`} clipPath={`url(#ringBack-${uid})`}>
          {!monochrome && glowOpacity > 0.05 && (
            <ellipse
              cx="256"
              cy="256"
              rx="182"
              ry="62"
              fill="none"
              stroke={accent}
              strokeWidth="22"
              opacity={glowOpacity * 0.45}
              filter={`url(#glow-${uid})`}
            />
          )}
          <ellipse
            cx="256"
            cy="256"
            rx="182"
            ry="62"
            fill="none"
            stroke={monochrome ? monochromeColor : `url(#ringGrad-${uid})`}
            strokeWidth="13"
            opacity={monochrome ? 0.45 : 0.8}
          />
        </g>

        {/* Smooth matte ceramic core sphere */}
        <circle
          cx="256"
          cy="256"
          r="106"
          fill={monochrome ? monochromeColor : `url(#orbGrad-${uid})`}
        />
        {!monochrome && (
          <circle
            cx="256"
            cy="256"
            r="105"
            fill="none"
            stroke={accentLight}
            strokeWidth="2"
            strokeOpacity={0.14 + glowOpacity * 0.28}
          />
        )}

        {/* Front half of the orbital ring (passing cleanly over the sphere) */}
        <g transform={`rotate(${tilt}, 256, 256)`} clipPath={`url(#ringFront-${uid})`}>
          {!monochrome && glowOpacity > 0.05 && (
            <ellipse
              cx="256"
              cy="256"
              rx="182"
              ry="62"
              fill="none"
              stroke={accent}
              strokeWidth="24"
              opacity={glowOpacity * 0.52}
              filter={`url(#glow-${uid})`}
            />
          )}
          <ellipse
            cx="256"
            cy="256"
            rx="182"
            ry="62"
            fill="none"
            stroke={monochrome ? monochromeColor : `url(#ringGrad-${uid})`}
            strokeWidth="14"
          />
          {!monochrome && (
            <ellipse
              cx="256"
              cy="256"
              rx="182"
              ry="62"
              fill="none"
              stroke={accentLight}
              strokeWidth="3.5"
              strokeOpacity="0.82"
            />
          )}
        </g>
      </g>
    );
  };

  const renderModularNexus = () => {
    const gap = config.geometryParam; // 0..16 px separation

    if (config.variant === 'tri-hub') {
      // Three interlocking structural planes representing Laravel, MCP, and Extensions
      const d = gap * 0.7;
      return (
        <g>
          {!monochrome && glowOpacity > 0.05 && (
            <circle
              cx="256"
              cy="256"
              r="112"
              fill={accent}
              opacity={glowOpacity * 0.2}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Top-left module */}
          <g transform={`translate(${-d}, ${-d * 0.6})`}>
            <polygon
              points="118,162 250,96 250,174 176,214 176,294 118,262"
              fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
            />
            <polyline
              points="176,214 250,174"
              fill="none"
              stroke={monochrome ? monochromeColor : accentLight}
              strokeWidth="5"
              strokeLinecap="round"
            />
          </g>
          {/* Top-right module */}
          <g transform={`translate(${d}, ${-d * 0.6})`}>
            <polygon
              points="394,162 262,96 262,174 336,214 336,294 394,262"
              fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
              opacity={monochrome ? 0.75 : 1}
            />
          </g>
          {/* Bottom keystone module with vibrant accent highlight */}
          <g transform={`translate(0, ${d * 1.15})`}>
            <polygon
              points="134,296 256,364 378,296 326,266 256,306 186,266"
              fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
              opacity={monochrome ? 0.55 : 1}
            />
            <polygon
              points="186,266 256,306 326,266 314,258 256,290 198,258"
              fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
            />
          </g>
        </g>
      );
    }

    if (config.variant === 'monolith-c') {
      // Three chamfered architectural blocks forming an understated abstract C
      const d = gap * 0.75;
      return (
        <g>
          {!monochrome && glowOpacity > 0.05 && (
            <rect
              x="166"
              y="150"
              width="28"
              height="212"
              fill={accent}
              opacity={glowOpacity * 0.35}
              filter={`url(#glow-${uid})`}
            />
          )}
          {/* Top structural beam */}
          <g transform={`translate(0, ${-d})`}>
            <polygon
              points="142,118 372,118 340,180 194,180"
              fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
            />
          </g>
          {/* Left spine block + vibrant inner accent rail */}
          <g transform={`translate(${-d}, 0)`}>
            <polygon
              points="126,136 188,196 188,316 126,376"
              fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
              opacity={monochrome ? 0.75 : 1}
            />
            <rect
              x="184"
              y="196"
              width="10"
              height="120"
              rx="2"
              fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
            />
          </g>
          {/* Bottom structural beam */}
          <g transform={`translate(0, ${d})`}>
            <polygon
              points="142,394 372,394 340,332 194,332"
              fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
              opacity={monochrome ? 0.6 : 1}
            />
          </g>
        </g>
      );
    }

    // Default 'interlock-v': Three sleek beveled architectural planes forming an abstract V (matches Concept 3 render)
    const d = gap * 0.75;
    return (
      <g>
        {/* Subtle glow along inner accent seam */}
        {!monochrome && glowOpacity > 0.05 && (
          <line
            x1={164 - d}
            y1={142 - d * 0.4}
            x2={244 - d}
            y2={342 - d * 0.4}
            stroke={accent}
            strokeWidth="18"
            strokeLinecap="round"
            opacity={glowOpacity * 0.42}
            filter={`url(#glow-${uid})`}
          />
        )}

        {/* Left beveled plane */}
        <g transform={`translate(${-d}, ${-d * 0.4})`}>
          {/* Main brushed face */}
          <polygon
            points="106,124 188,124 252,272 252,356"
            fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
          />
          {/* Top chamfer highlight */}
          <polygon
            points="106,124 188,124 168,146 126,146"
            fill={monochrome ? monochromeColor : metalLight}
            opacity={monochrome ? 0.85 : 0.9}
          />
          {/* Razor-thin signature accent seam along outer/inner bevel */}
          <polygon
            points="116,136 168,150 248,342 238,342 158,158 106,124"
            fill={monochrome ? monochromeColor : `url(#accentGrad-${uid})`}
          />
        </g>

        {/* Right beveled plane */}
        <g transform={`translate(${d}, ${-d * 0.4})`}>
          {/* Main brushed face */}
          <polygon
            points="406,124 324,124 260,272 260,356"
            fill={monochrome ? monochromeColor : `url(#metalB-${uid})`}
            opacity={monochrome ? 0.72 : 1}
          />
          {/* Top chamfer */}
          <polygon
            points="406,124 324,124 344,146 386,146"
            fill={monochrome ? monochromeColor : metalLight}
            opacity={monochrome ? 0.65 : 0.78}
          />
          {/* Subtle inner metallic ridge */}
          {!monochrome && (
            <line
              x1="344"
              y1="146"
              x2="262"
              y2="342"
              stroke="#FFFFFF"
              strokeWidth="2"
              strokeOpacity="0.22"
            />
          )}
        </g>

        {/* Bottom locking keystone plane */}
        <g transform={`translate(0, ${d * 0.9})`}>
          <polygon
            points="256,356 226,396 286,396"
            fill={monochrome ? monochromeColor : `url(#metalA-${uid})`}
            opacity={monochrome ? 0.55 : 0.92}
          />
          {!monochrome && (
            <line
              x1="230"
              y1="394"
              x2="282"
              y2="394"
              stroke={accent}
              strokeWidth="3"
              strokeOpacity="0.6"
            />
          )}
        </g>
      </g>
    );
  };

  const renderBlueprintOverlay = () => {
    if (!showBlueprint) return null;
    const guideStroke = '#38BDF8';
    return (
      <g data-export-ignore="true" opacity="0.45" pointerEvents="none">
        {/* Safe zone frame */}
        <rect
          x="64"
          y="64"
          width="384"
          height="384"
          rx="48"
          fill="none"
          stroke={guideStroke}
          strokeWidth="1.25"
          strokeDasharray="6 6"
        />
        {/* Inner optical circle */}
        <circle
          cx="256"
          cy="256"
          r="172"
          fill="none"
          stroke={guideStroke}
          strokeWidth="1"
          strokeDasharray="4 6"
        />
        <circle
          cx="256"
          cy="256"
          r="108"
          fill="none"
          stroke={guideStroke}
          strokeWidth="1"
          strokeDasharray="3 5"
        />
        {/* Axes & diagonals */}
        <line x1="256" y1="24" x2="256" y2="488" stroke={guideStroke} strokeWidth="1" />
        <line x1="24" y1="256" x2="488" y2="256" stroke={guideStroke} strokeWidth="1" />
        <line
          x1="48"
          y1="48"
          x2="464"
          y2="464"
          stroke={guideStroke}
          strokeWidth="0.9"
          strokeDasharray="4 6"
        />
        <line
          x1="464"
          y1="48"
          x2="48"
          y2="464"
          stroke={guideStroke}
          strokeWidth="0.9"
          strokeDasharray="4 6"
        />
      </g>
    );
  };

  return (
    <svg
      ref={svgRef}
      viewBox="0 0 512 512"
      width={size}
      height={size}
      className={className}
      role="img"
      aria-label={`vscodium-rust ${conceptId} logo concept`}
    >
      <defs>
        <linearGradient id={`bg-${uid}`} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor={bgTop} />
          <stop offset="100%" stopColor={bgBottom} />
        </linearGradient>

        <linearGradient id={`rim-${uid}`} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor={shiftHex(config.surfaceEdge, 32)} stopOpacity="0.9" />
          <stop offset="50%" stopColor={config.surfaceEdge} stopOpacity="0.5" />
          <stop offset="100%" stopColor={shiftHex(config.surfaceEdge, -15)} stopOpacity="0.7" />
        </linearGradient>

        <linearGradient id={`accentGrad-${uid}`} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor={accentLight} />
          <stop offset="52%" stopColor={accent} />
          <stop offset="100%" stopColor={accentDark} />
        </linearGradient>

        <linearGradient id={`ringGrad-${uid}`} x1="0%" y1="0%" x2="100%" y2="50%">
          <stop offset="0%" stopColor={accentDark} />
          <stop offset="45%" stopColor={accent} />
          <stop offset="85%" stopColor={accentLight} />
          <stop offset="100%" stopColor={accent} />
        </linearGradient>

        <linearGradient id={`metalA-${uid}`} x1="15%" y1="5%" x2="85%" y2="95%">
          <stop offset="0%" stopColor={metalLight} />
          <stop offset="55%" stopColor={metalMid} />
          <stop offset="100%" stopColor={metalDark} />
        </linearGradient>

        <linearGradient id={`metalB-${uid}`} x1="85%" y1="10%" x2="15%" y2="95%">
          <stop offset="0%" stopColor={metalMid} />
          <stop offset="60%" stopColor={metalDark} />
          <stop offset="100%" stopColor="#0C0E12" />
        </linearGradient>

        <radialGradient id={`orbGrad-${uid}`} cx="36%" cy="32%" r="68%">
          <stop offset="0%" stopColor={shiftHex('#4B5260', Math.round((contrastFactor - 0.5) * 60))} />
          <stop offset="42%" stopColor="#262A32" />
          <stop offset="84%" stopColor="#121418" />
          <stop offset="100%" stopColor="#090A0D" />
        </radialGradient>

        <filter id={`glow-${uid}`} x="-40%" y="-40%" width="180%" height="180%">
          <feGaussianBlur stdDeviation="14" />
        </filter>

        <filter id={`glowBig-${uid}`} x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur stdDeviation="28" />
        </filter>

        {/* Clip paths for Silent Core orbital ring passing behind and in front of the orb */}
        <clipPath id={`ringBack-${uid}`}>
          <rect x="0" y="0" width="512" height="256" />
        </clipPath>
        <clipPath id={`ringFront-${uid}`}>
          <rect x="0" y="256" width="512" height="256" />
        </clipPath>
      </defs>

      {renderEnclosure()}

      <g
        transform={`translate(256, 256) scale(${scaleFactor}) translate(-256, -256)`}
      >
        {conceptId === 'velocity-shard' && renderVelocityShard()}
        {conceptId === 'silent-core' && renderSilentCore()}
        {conceptId === 'modular-nexus' && renderModularNexus()}
      </g>

      {renderBlueprintOverlay()}
    </svg>
  );
};
