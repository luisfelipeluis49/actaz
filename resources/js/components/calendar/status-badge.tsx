import { Badge, type BadgeTone } from '../ui';
import { type EntryStatus, STATUS_LABEL } from './types';

const STATUS_TONE: Record<EntryStatus, BadgeTone> = {
    suggested: 'info',
    active: 'success',
    revoked: 'neutral',
    rejected: 'neutral',
};

/** Calendar entry status as a token-based badge (revoked entries keep the strike-through). */
export function StatusBadge({ status }: { status: EntryStatus }) {
    return (
        <Badge tone={STATUS_TONE[status]} className={status === 'revoked' ? 'line-through' : undefined}>
            {STATUS_LABEL[status].label}
        </Badge>
    );
}
