import { checklistText } from '../../../i18n/crm';
import { Notice } from '../../ui';

export type PendingItem = { id: number; checklist: string; label: string };

/** Live regions of the board: what went wrong, what a win leaves to do and, unseen, what was done. */
export function FunnelNotices({ error, status, items }: { error: string; status: string; items: PendingItem[] }) {
    return (
        <>
            <p role="status" className="sr-only">
                {status}
            </p>
            {error && (
                <Notice tone="danger" role="alert">
                    {error}
                </Notice>
            )}
            {items.length > 0 && (
                <Notice tone="warning" role="alert" title={checklistText.winWarning}>
                    <ul className="[overflow-wrap:anywhere]">
                        {items.map((item) => (
                            <li key={item.id}>
                                {item.checklist} · {item.label}
                            </li>
                        ))}
                    </ul>
                </Notice>
            )}
        </>
    );
}
