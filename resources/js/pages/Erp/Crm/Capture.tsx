import { CaptureEntry, type InboxEntry } from '../../../components/crm/CaptureEntry';
import { type CaptureFilterValues, CaptureFilters, type MemberOption } from '../../../components/crm/CaptureFilters';
import { captureText } from '../../../i18n/capture';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    entries: InboxEntry[];
    members: MemberOption[];
    can_manage: boolean;
    filters: CaptureFilterValues;
}

export default function CrmCapture({ firm, entries, members, can_manage, filters }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={captureText.title}>
            <div className="space-y-4">
                <p className="text-sm text-foreground-muted">{captureText.subtitle}</p>
                <CaptureFilters filters={filters} members={members} />
                {entries.length === 0 ? (
                    <div className="rounded-card border border-border bg-surface p-8 text-center text-sm text-foreground-muted">
                        {captureText.empty}
                    </div>
                ) : (
                    <ul className="divide-y divide-border rounded-card border border-border bg-surface text-foreground shadow-elev-1">
                        {entries.map((entry) => (
                            <CaptureEntry key={entry.id} entry={entry} members={members} canManage={can_manage} />
                        ))}
                    </ul>
                )}
            </div>
        </ErpLayout>
    );
}
