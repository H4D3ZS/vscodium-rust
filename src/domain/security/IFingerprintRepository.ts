export interface FingerprintComponent {
    id: string;
    kind: string;
    name: string;
    version_range: string | null;
    signature: unknown;
}

export interface FingerprintVuln {
    id: string;
    component_id: string;
    class: string;
    root_cause: { endpoint_pattern: string; trigger: unknown; methods: string[] };
    confidence: 'Confirmed' | 'Probable' | 'Speculative';
    first_seen_app: string;
    first_seen_at: number;
    repro: { steps: unknown[]; placeholders: string[]; canary: string | null };
}

export interface FingerprintMatchResult {
    component: FingerprintComponent;
    vuln: FingerprintVuln;
    concrete_endpoint: string;
    score: number;
}

export interface FingerprintScope {
    app_ids: string[];
    hosts: string[];
    note: string;
}

export interface FingerprintAppAnalysis {
    app_id: string;
    symbols: string[];
    string_constants: string[];
    hosts: string[];
    headers: string[];
    body_fields: string[];
    endpoints: string[];
}

/** Adapter boundary for the cross-app vulnerability fingerprint network. */
export interface IFingerprintRepository {
    listComponents(): Promise<FingerprintComponent[]>;
    listVulns(): Promise<FingerprintVuln[]>;
    addComponent(component: FingerprintComponent): Promise<void>;
    addVuln(vuln: FingerprintVuln): Promise<void>;
    match(scope: FingerprintScope, analysis: FingerprintAppAnalysis): Promise<FingerprintMatchResult[]>;
    recordPayout(vulnFingerprintId: string, program: string, amount: number): Promise<void>;
    payoutStats(): Promise<[string, number, number][]>;
}
