import { invoke } from '../../tauri_bridge';
import type {
    ICorrelationRepository,
    CorrelationFinding,
    NetworkEvent,
    StaticFindingEvent,
    StorageEvent,
} from '../../domain/security/ICorrelationRepository';

export class TauriCorrelationRepository implements ICorrelationRepository {
    async ingestStatic(finding: StaticFindingEvent): Promise<void> {
        await invoke('correlation_ingest_static', { finding });
    }

    async ingestNetwork(event: NetworkEvent): Promise<void> {
        await invoke('correlation_ingest_network', { event });
    }

    async ingestStorage(event: StorageEvent): Promise<void> {
        await invoke('correlation_ingest_storage', { event });
    }

    async findings(): Promise<CorrelationFinding[]> {
        return invoke<CorrelationFinding[]>('correlation_findings');
    }

    async markBaseline(): Promise<void> {
        await invoke('correlation_mark_baseline');
    }

    async newSinceBaseline(): Promise<CorrelationFinding[]> {
        return invoke<CorrelationFinding[]>('correlation_new_since_baseline');
    }
}

export const correlationRepository = new TauriCorrelationRepository();
