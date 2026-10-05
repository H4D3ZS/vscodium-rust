export type MobHuntPlatform = 'Ios' | 'Android' | 'CrossPlatform';
export type MobHuntSeverity = 'Info' | 'Low' | 'Medium' | 'High' | 'Critical';

export interface MobHuntCvss {
    score: number;
    severity: string;
    vector: string;
}

export interface MobHuntFinding {
    id: string;
    rule_id: string;
    title: string;
    vuln_class: string;
    severity: MobHuntSeverity;
    platform: MobHuntPlatform;
    file_path: string;
    line: number;
    snippet: string;
    description: string;
    impact: string;
    remediation: string;
    cvss: MobHuntCvss;
    reproduction_steps: string[];
}

export interface MobHuntAppMetadata {
    name: string;
    identifier: string;
    version: string;
    build: string;
    min_sdk_or_os: string;
    platform: MobHuntPlatform | null;
    is_encrypted: boolean;
    custom_schemes: string[];
    permissions: string[];
    frameworks: string[];
    ai_models_found: string[];
}

export interface MobHuntScanReport {
    target_app: MobHuntAppMetadata;
    files_scanned: number;
    total_findings: number;
    critical_count: number;
    high_count: number;
    medium_count: number;
    low_count: number;
    info_count: number;
    gate_passed_count: number;
    findings: MobHuntFinding[];
    api_endpoints: string[];
    hardcoded_secrets: MobHuntFinding[];
    duration_ms: number;
}

export interface MobHuntExploitPoc {
    poc_type: string;
    content: string;
    [key: string]: unknown;
}

/** Adapter boundary for the MobHunt mobile (iOS/Android) static security-audit engine. */
export interface IMobHuntRepository {
    scanIpa(path: string): Promise<MobHuntScanReport>;
    scanApk(path: string): Promise<MobHuntScanReport>;
    scanBundleDir(path: string): Promise<MobHuntScanReport>;
    generateH1Report(finding: MobHuntFinding, app?: MobHuntAppMetadata | null): Promise<string>;
    generatePoc(finding: MobHuntFinding, packageOrBundleId?: string | null): Promise<MobHuntExploitPoc | null>;
}
