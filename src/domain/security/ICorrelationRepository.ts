export type StaticKind = 'hardcoded_secret' | 'private_key' | 'dangerous_endpoint' | 'weak_entitlement';
export type StorageKind = 'keychain' | 'user_defaults' | 'core_data' | 'file';
export type CorrelationSeverity = 'info' | 'low' | 'medium' | 'high' | 'critical';
export type CorrelationKind =
    | 'secret_used_live'
    | 'secret_persisted_insecure'
    | 'token_persisted'
    | 'privileged_endpoint_reached'
    | 'runtime_secret_created'
    | 'agentic_injection';

export interface StaticFindingEvent {
    id: string;
    kind: StaticKind;
    value: string;
    location: string;
}

export interface NetworkEvent {
    id: string;
    method: string;
    url: string;
    headers: [string, string][];
    body: string;
    timestamp_ms: number;
}

export interface StorageEvent {
    id: string;
    store: StorageKind;
    key: string;
    value: string;
    timestamp_ms: number;
}

export interface CorrelationFinding {
    id: string;
    kind: CorrelationKind;
    title: string;
    summary: string;
    severity: CorrelationSeverity;
    confidence: 'Confirmed' | 'Probable' | 'Speculative';
    evidence_event_ids: string[];
    first_seen_ms: number;
    occurrences: number;
    score: number;
}

/** Adapter boundary for the live static+traffic+storage correlation engine. */
export interface ICorrelationRepository {
    ingestStatic(finding: StaticFindingEvent): Promise<void>;
    ingestNetwork(event: NetworkEvent): Promise<void>;
    ingestStorage(event: StorageEvent): Promise<void>;
    findings(): Promise<CorrelationFinding[]>;
    markBaseline(): Promise<void>;
    newSinceBaseline(): Promise<CorrelationFinding[]>;
}
