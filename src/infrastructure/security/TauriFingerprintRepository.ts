import { invoke } from '../../tauri_bridge';
import type {
    IFingerprintRepository,
    FingerprintAppAnalysis,
    FingerprintComponent,
    FingerprintMatchResult,
    FingerprintScope,
    FingerprintVuln,
} from '../../domain/security/IFingerprintRepository';

export class TauriFingerprintRepository implements IFingerprintRepository {
    async listComponents(): Promise<FingerprintComponent[]> {
        return invoke<FingerprintComponent[]>('fingerprint_list_components');
    }

    async listVulns(): Promise<FingerprintVuln[]> {
        return invoke<FingerprintVuln[]>('fingerprint_list_vulns');
    }

    async addComponent(component: FingerprintComponent): Promise<void> {
        await invoke('fingerprint_add_component', { component });
    }

    async addVuln(vuln: FingerprintVuln): Promise<void> {
        await invoke('fingerprint_add_vuln', { vuln });
    }

    async match(scope: FingerprintScope, analysis: FingerprintAppAnalysis): Promise<FingerprintMatchResult[]> {
        return invoke<FingerprintMatchResult[]>('fingerprint_match', { scope, analysis });
    }

    async recordPayout(vulnFingerprintId: string, program: string, amount: number): Promise<void> {
        await invoke('fingerprint_record_payout', { vulnFingerprintId, program, amount });
    }

    async payoutStats(): Promise<[string, number, number][]> {
        return invoke<[string, number, number][]>('fingerprint_payout_stats');
    }
}

export const fingerprintRepository = new TauriFingerprintRepository();
