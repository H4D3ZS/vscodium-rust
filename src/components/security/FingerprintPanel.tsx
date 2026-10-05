import React, { useCallback, useEffect, useState } from 'react';
import { fingerprintRepository } from '../../infrastructure/security/TauriFingerprintRepository';
import type { FingerprintComponent, FingerprintVuln } from '../../domain/security/IFingerprintRepository';

const FingerprintPanel: React.FC = () => {
    const [components, setComponents] = useState<FingerprintComponent[]>([]);
    const [vulns, setVulns] = useState<FingerprintVuln[]>([]);
    const [payouts, setPayouts] = useState<[string, number, number][]>([]);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [expanded, setExpanded] = useState<string | null>(null);

    const refresh = useCallback(async () => {
        setBusy(true);
        setError('');
        try {
            const [c, v, p] = await Promise.all([
                fingerprintRepository.listComponents(),
                fingerprintRepository.listVulns(),
                fingerprintRepository.payoutStats(),
            ]);
            setComponents(c);
            setVulns(v);
            setPayouts(p);
        } catch (e) {
            setError(String(e));
        } finally {
            setBusy(false);
        }
    }, []);

    useEffect(() => { void refresh(); }, [refresh]);

    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%', overflow: 'hidden' }}>
            <div style={{ padding: '10px 12px', borderBottom: '1px solid var(--vscode-panel-border)', flexShrink: 0 }}>
                <div style={{ fontSize: 11, lineHeight: 1.5, opacity: 0.75, marginBottom: 8 }}>
                    Cross-app fingerprint network — a persistent database of component
                    signatures and confirmed vulnerability patterns. A bug confirmed once on
                    one app can be matched as a scored hypothesis on any later target sharing
                    the same component. Scope-gated: matching refuses anything not explicitly
                    authorized.
                </div>
                <button
                    type="button"
                    disabled={busy}
                    onClick={() => void refresh()}
                    style={{
                        padding: '6px 10px', fontSize: 11, borderRadius: 4,
                        border: '1px solid var(--vscode-panel-border)', background: 'transparent',
                        color: 'inherit', cursor: busy ? 'wait' : 'pointer',
                    }}
                >
                    {busy ? 'Loading…' : 'Refresh'}
                </button>
                {error && <div style={{ marginTop: 8, fontSize: 10, color: '#f87171' }}>{error}</div>}
            </div>

            <div style={{ padding: '8px 12px', borderBottom: '1px solid var(--vscode-panel-border)', fontSize: 10, flexShrink: 0 }}>
                {components.length} components · {vulns.length} vulnerability fingerprints
                {payouts.length > 0 && (
                    <div style={{ marginTop: 4, opacity: 0.7 }}>
                        {payouts.map(([cls, count, total]) => (
                            <span key={cls} style={{ marginRight: 10 }}>
                                {cls}: {count} paid · ${total.toFixed(0)}
                            </span>
                        ))}
                    </div>
                )}
            </div>

            <div style={{ flex: 1, overflowY: 'auto', minHeight: 0 }}>
                {vulns.length === 0 && components.length === 0 && !busy && (
                    <div style={{ padding: 16, fontSize: 11, lineHeight: 1.55, opacity: 0.6 }}>
                        Empty — nothing confirmed yet. Entries are added via the
                        <code> fingerprint_add_component</code> / <code>fingerprint_add_vuln</code> commands
                        as findings get confirmed across engagements.
                    </div>
                )}
                {vulns.map((v) => {
                    const comp = components.find((c) => c.id === v.component_id);
                    return (
                        <div
                            key={v.id}
                            style={{
                                borderBottom: '1px solid var(--vscode-panel-border)',
                                padding: '8px 12px',
                                cursor: 'pointer',
                                background: expanded === v.id ? 'var(--vscode-list-hoverBackground)' : 'transparent',
                            }}
                            onClick={() => setExpanded(expanded === v.id ? null : v.id)}
                        >
                            <div style={{ display: 'flex', gap: 8, alignItems: 'flex-start' }}>
                                <span style={{
                                    fontSize: 8, fontWeight: 800, padding: '2px 5px', borderRadius: 3, flexShrink: 0,
                                    background: v.confidence === 'Confirmed' ? 'rgba(239,68,68,0.2)' : 'rgba(234,179,8,0.2)',
                                    color: v.confidence === 'Confirmed' ? '#ef4444' : '#eab308',
                                }}>
                                    {v.confidence.toUpperCase()}
                                </span>
                                <div style={{ flex: 1, minWidth: 0 }}>
                                    <div style={{ fontSize: 11, fontWeight: 600 }}>{v.class} · {comp?.name ?? v.component_id}</div>
                                    <div style={{ fontSize: 10, opacity: 0.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                        {v.root_cause.endpoint_pattern} · first seen {v.first_seen_app}
                                    </div>
                                </div>
                            </div>
                            {expanded === v.id && (
                                <div style={{ marginTop: 8, fontSize: 10, lineHeight: 1.5, fontFamily: 'monospace', background: 'rgba(0,0,0,0.2)', padding: 6, borderRadius: 4, wordBreak: 'break-all' }}>
                                    {JSON.stringify(v.root_cause, null, 2)}
                                </div>
                            )}
                        </div>
                    );
                })}
            </div>
        </div>
    );
};

export default FingerprintPanel;
