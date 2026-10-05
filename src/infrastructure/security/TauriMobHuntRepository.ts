import { invoke } from '../../tauri_bridge';
import type {
    IMobHuntRepository,
    MobHuntAppMetadata,
    MobHuntExploitPoc,
    MobHuntFinding,
    MobHuntScanReport,
} from '../../domain/security/IMobHuntRepository';

export class TauriMobHuntRepository implements IMobHuntRepository {
    async scanIpa(path: string): Promise<MobHuntScanReport> {
        return invoke<MobHuntScanReport>('mobhunt_scan_ipa', { path });
    }

    async scanApk(path: string): Promise<MobHuntScanReport> {
        return invoke<MobHuntScanReport>('mobhunt_scan_apk', { path });
    }

    async scanBundleDir(path: string): Promise<MobHuntScanReport> {
        return invoke<MobHuntScanReport>('mobhunt_scan_bundle_dir', { path });
    }

    async generateH1Report(finding: MobHuntFinding, app?: MobHuntAppMetadata | null): Promise<string> {
        return invoke<string>('mobhunt_generate_h1_report', { finding, app: app ?? null });
    }

    async generatePoc(finding: MobHuntFinding, packageOrBundleId?: string | null): Promise<MobHuntExploitPoc | null> {
        return invoke<MobHuntExploitPoc | null>('mobhunt_generate_poc', {
            finding,
            packageOrBundleId: packageOrBundleId ?? null,
        });
    }
}

export const mobHuntRepository = new TauriMobHuntRepository();
