import { caseStatusLabels, labelFor } from '../../i18n/cases';
import { Badge, type BadgeTone } from '../ui';

const tones: Record<string, BadgeTone> = {
    active: 'success',
    suspended: 'warning',
    closed: 'neutral',
    archived: 'neutral',
};

export default function CaseStatusBadge({ status }: { status: string }) {
    return <Badge tone={tones[status] ?? 'neutral'}>{labelFor(caseStatusLabels, status)}</Badge>;
}
