import React, { useCallback, useMemo, useState } from 'react';
import { mobHuntRepository } from '../../infrastructure/security/TauriMobHuntRepository';
import type { MobHuntScanReport as ScanReport } from '../../domain/security/IMobHuntRepository';

const SEV_COLOR: Record<string, string> = {
    Critical: '#ef4444',
    High: '#f97316',
    Medium: '#eab308',
    Low: '#94a3b8',
    Info: '#64748b',
};

type Mode = 'ipa' | 'apk' | 'dir';

const MobHuntPanel: React.FC = () => {
    const [mode, setMode] = useState<Mode>('ipa');
    const [path, setPath] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [report, setReport] = useState<ScanReport | null>(null);
    const [filter, setFilter] = useState<string>('ALL');
    const [expanded, setExpanded] = useState<string | null>(null);

    const pickFile = useCallback(async () => {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const filters = mode === 'ipa'
            ? [{ name: 'iOS App', extensions: ['ipa'] }]
            : mode === 'apk'
                ? [{ name: 'Android App', extensions: ['apk'] }]
                : undefined;
        const selected = await open({
            multiple: false,
            directory: mode === 'dir',
            filters,
        });
        if (typeof selected === 'string') setPath(selected);
    }, [mode]);

    const runScan = useCallback(async () => {
        setError('');
        setBusy(true);
        setReport(null);
        try {
            const scan = mode === 'ipa' ? mobHuntRepository.scanIpa : mode === 'apk' ? mobHuntRepository.scanApk : mobHuntRepository.scanBundleDir;
            const data = await scan.call(mobHuntRepository, path);
            setReport(data);
        } catch (e) {
            setError(String(e));
        } finally {
            setBusy(false);
        }
    }, [mode, path]);

    const filtered = useMemo(() => {
        if (!report) return [];
        const list = [...report.findings].sort((a, b) => sevRank(b.severity) - sevRank(a.severity));
        return filter === 'ALL' ? list : list.filter((f) => f.severity === filter);
    }, [report, filter]);

    return (
        <div style={{ display: 'flex', flexDirection: 'column', height: '100%', overflow: 'hidden' }}>
            <div style={{ padding: '10px 12px', borderBottom: '1px solid var(--vscode-panel-border)', flexShrink: 0 }}>
                <div style={{ fontSize: 11, lineHeight: 1.5, opacity: 0.75, marginBottom: 10 }}>
                    MobHunt — Rust-native static audit for iOS/Android apps. Secrets, endpoints,
                    CVSS-scored findings, HackerOne-ready reports. Authorized bug-bounty/pentest targets only.
                </div>

                <div style={{ display: 'flex', gap: 6, marginBottom: 8 }}>
                    {([['ipa', '.ipa'], ['apk', '.apk'], ['dir', 'Extracted dir']] as const).map(([m, label]) => (
                        <button
                            key={m}
                            type="button"
                            onClick={() => { setMode(m); setPath(''); }}
                            style={{
                                flex: 1,
                                padding: '4px 8px',
                                fontSize: 10,
                                borderRadius: 4,
                                border: '1px solid var(--vscode-panel-border)',
                                background: mode === m ? 'rgba(59,130,246,0.15)' : 'transparent',
                                color: 'inherit',
                                cursor: 'pointer',
                            }}
                        >
                            {label}
                        </button>
                    ))}
                </div>

                <div style={{ display: 'flex', gap: 6, marginBottom: 8 }}>
                    <input
                        value={path}
                        onChange={(e) => setPath(e.target.value)}
                        placeholder={mode === 'dir' ? 'Path to extracted app bundle…' : `Path to ${mode === 'ipa' ? '.ipa' : '.apk'}…`}
                        style={{
                            flex: 1,
                            padding: '6px 8px',
                            fontSize: 11,
                            borderRadius: 4,
                            border: '1px solid var(--vscode-panel-border)',
                            background: 'var(--vscode-input-background)',
                            color: 'var(--vscode-input-foreground)',
                        }}
                    />
                    <button type="button" onClick={() => void pickFile()} style={{
                        padding: '6px 10px', fontSize: 11, borderRadius: 4,
                        border: '1px solid var(--vscode-panel-border)', background: 'transparent', color: 'inherit', cursor: 'pointer',
                    }}>
                        Browse…
                    </button>
                </div>

                <button
                    type="button"
                    disabled={busy || path.trim().length === 0}
                    onClick={() => void runScan()}
                    style={{
                        width: '100%',
                        padding: '8px 12px',
                        border: 'none',
                        borderRadius: 4,
                        cursor: busy ? 'wait' : 'pointer',
                        background: 'var(--vscode-button-background, #0e639c)',
                        color: 'var(--vscode-button-foreground, #fff)',
                        fontSize: 12,
                        fontWeight: 600,
                    }}
                >
                    {busy ? 'Scanning…' : 'Run MobHunt Audit'}
                </button>
                {error && <div style={{ marginTop: 8, fontSize: 10, color: '#f87171' }}>{error}</div>}
            </div>

            {report && (
                <div style={{ padding: '8px 12px', borderBottom: '1px solid var(--vscode-panel-border)', fontSize: 10, flexShrink: 0 }}>
                    <div style={{ fontWeight: 700, marginBottom: 4 }}>
                        {report.target_app.name || report.target_app.identifier || 'Unknown app'}
                        {report.target_app.version && ` v${report.target_app.version}`}
                        {report.target_app.platform && ` · ${report.target_app.platform}`}
                        {report.target_app.is_encrypted && ' · encrypted'}
                    </div>
                    <div style={{ opacity: 0.6, marginBottom: 6 }}>
                        {report.files_scanned} files · {report.total_findings} findings ·{' '}
                        {report.api_endpoints.length} endpoints · {report.hardcoded_secrets.length} secrets ·{' '}
                        {(report.duration_ms / 1000).toFixed(1)}s
                        {report.target_app.ai_models_found.length > 0 && ` · ${report.target_app.ai_models_found.length} on-device AI models`}
                    </div>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                        {(['Critical', 'High', 'Medium', 'Low', 'Info'] as const).map((sev) => {
                            const n = { Critical: report.critical_count, High: report.high_count, Medium: report.medium_count, Low: report.low_count, Info: report.info_count }[sev];
                            if (!n && sev === 'Info') return null;
                            return (
                                <button
                                    key={sev}
                                    type="button"
                                    onClick={() => setFilter(filter === sev ? 'ALL' : sev)}
                                    style={{
                                        fontSize: 9, fontWeight: 700, padding: '2px 6px', borderRadius: 10,
                                        border: `1px solid ${SEV_COLOR[sev]}44`,
                                        background: filter === sev ? `${SEV_COLOR[sev]}22` : 'transparent',
                                        color: SEV_COLOR[sev], cursor: 'pointer',
                                    }}
                                >
                                    {sev.toUpperCase()} {n}
                                </button>
                            );
                        })}
                        <button type="button" onClick={() => setFilter('ALL')} style={{
                            fontSize: 9, padding: '2px 6px', borderRadius: 10,
                            border: '1px solid var(--vscode-panel-border)',
                            background: filter === 'ALL' ? 'rgba(255,255,255,0.06)' : 'transparent',
                            color: 'var(--vscode-foreground)', cursor: 'pointer',
                        }}>
                            ALL
                        </button>
                    </div>
                </div>
            )}

            <div style={{ flex: 1, overflowY: 'auto', minHeight: 0 }}>
                {!report && !busy && (
                    <div style={{ padding: 16, fontSize: 11, lineHeight: 1.55, opacity: 0.6 }}>
                        Point at an .ipa/.apk (or an already-extracted bundle pulled from a device) for a full
                        static pass: hardcoded secrets, API endpoints, ATS/network-security misconfig,
                        exported components, entitlements, on-device AI model exposure.
                    </div>
                )}
                {filtered.map((f) => (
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
                                    {f.file_path}{f.line ? `:${f.line}` : ''} · CVSS {f.cvss.score.toFixed(1)}
                                </div>
                            </div>
                        </div>
                        {expanded === f.id && (
                            <div style={{ marginTop: 8, fontSize: 10, lineHeight: 1.5 }}>
                                {f.snippet && (
                                    <div style={{ fontFamily: 'monospace', background: 'rgba(0,0,0,0.2)', padding: 6, borderRadius: 4, wordBreak: 'break-all', marginBottom: 6 }}>
                                        {f.snippet}
                                    </div>
                                )}
                                <div style={{ marginBottom: 4 }}>{f.description}</div>
                                {f.impact && <div style={{ marginBottom: 4 }}><b>Impact:</b> {f.impact}</div>}
                                {f.remediation && <div><b>Fix:</b> {f.remediation}</div>}
                            </div>
                        )}
                    </div>
                ))}
                {report && filtered.length === 0 && (
                    <div style={{ padding: 20, textAlign: 'center', fontSize: 11, opacity: 0.5 }}>
                        No findings at this severity level.
                    </div>
                )}
            </div>
        </div>
    );
};

function sevRank(sev: string): number {
    switch (sev) {
        case 'Critical': return 4;
        case 'High': return 3;
        case 'Medium': return 2;
        case 'Low': return 1;
        default: return 0;
    }
}

export default MobHuntPanel;
