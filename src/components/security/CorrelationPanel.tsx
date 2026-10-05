import React, { useCallback, useEffect, useRef, useState } from 'react';
import { correlationRepository } from '../../infrastructure/security/TauriCorrelationRepository';
import type { CorrelationFinding } from '../../domain/security/ICorrelationRepository';

const SEV_COLOR: Record<string, string> = {
    critical: '#ef4444',
    high: '#f97316',
    medium: '#eab308',
    low: '#94a3b8',
    info: '#64748b',
};

const CorrelationPanel: React.FC = () => {
    const [findings, setFindings] = useState<CorrelationFinding[]>([]);
    const [error, setError] = useState('');
    const [expanded, setExpanded] = useState<string | null>(null);
    const [baselineSet, setBaselineSet] = useState(false);
    const pollRef = useRef<number | null>(null);

    const refresh = useCallback(async () => {
        try {
            const data = await correlationRepository.findings();
            setFindings([...data].sort((a, b) => b.score - a.score));
        } catch (e) {
            setError(String(e));
        }
    }, []);

    useEffect(() => {
        void refresh();
        pollRef.current = window.setInterval(() => void refresh(), 2000);
        return () => { if (pollRef.current) window.clearInterval(pollRef.current); };
    }, [refresh]);

    const setBaseline = useCallback(async () => {
        await correlationRepository.markBaseline();
        setBaselineSet(true);
    }, []);

    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%', overflow: 'hidden' }}>
            <div style={{ padding: '10px 12px', borderBottom: '1px solid var(--vscode-panel-border)', flexShrink: 0 }}>
                <div style={{ fontSize: 11, lineHeight: 1.5, opacity: 0.75, marginBottom: 8 }}>
                    Live correlation — cross-references secrets found by Bundle Intel against
                    requests captured by the Intercept Proxy, turning "flagged a secret" into
                    "confirmed it fired in a live request." Fed automatically as those two
                    panels run; this view just surfaces what crossed.
                </div>
                <button
                    type="button"
                    onClick={() => void setBaseline()}
                    title="Mark 'now' so you can isolate what one specific action (e.g. one Repeater replay) produces"
                    style={{
                        padding: '6px 10px', fontSize: 11, borderRadius: 4,
                        border: '1px solid var(--vscode-panel-border)', background: 'transparent',
                        color: 'inherit', cursor: 'pointer',
                    }}
                >
                    {baselineSet ? 'Baseline set' : 'Mark baseline'}
                </button>
                {error && <div style={{ marginTop: 8, fontSize: 10, color: '#f87171' }}>{error}</div>}
            </div>

            <div style={{ flex: 1, overflowY: 'auto', minHeight: 0 }}>
                {findings.length === 0 && (
                    <div style={{ padding: 16, fontSize: 11, lineHeight: 1.55, opacity: 0.6 }}>
                        Nothing correlated yet. Run <b>Bundle Intel</b> (secrets) and the{' '}
                        <b>Intercept Proxy</b> (live traffic) against the same target — a match
                        between them appears here automatically.
                    </div>
                )}
                {findings.map((f) => (
                    <div
                        key={f.id}
                        style={{
                            borderBottom: '1px solid var(--vscode-panel-border)',
                            padding: '8px 12px',
                            cursor: 'pointer',
                            background: expanded === f.id ? 'var(--vscode-list-hoverBackground)' : 'transparent',
                        }}
                        onClick={() => setExpanded(expanded === f.id ? null : f.id)}
                    >
                        <div style={{ display: 'flex', gap: 8, alignItems: 'flex-start' }}>
                            <span style={{
                                fontSize: 8, fontWeight: 800, padding: '2px 5px', borderRadius: 3, flexShrink: 0,
                                background: `${SEV_COLOR[f.severity] ?? '#888'}33`, color: SEV_COLOR[f.severity] ?? '#888',
                            }}>
                                {f.severity.toUpperCase()}
                            </span>
                            <div style={{ flex: 1, minWidth: 0 }}>
                                <div style={{ fontSize: 11, fontWeight: 600 }}>{f.title}</div>
                                <div style={{ fontSize: 10, opacity: 0.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                    {f.kind.replace(/_/g, ' ')} · {f.confidence} · score {f.score.toFixed(2)}
                                    {f.occurrences > 1 && ` · ×${f.occurrences}`}
                                </div>
                            </div>
                        </div>
                        {expanded === f.id && (
                            <div style={{ marginTop: 8, fontSize: 10, lineHeight: 1.5 }}>
                                <div style={{ marginBottom: 4 }}>{f.summary}</div>
                                <div style={{ opacity: 0.6 }}>evidence: {f.evidence_event_ids.join(', ')}</div>
                            </div>
                        )}
                    </div>
                ))}
            </div>
        </div>
    );
};

export default CorrelationPanel;
