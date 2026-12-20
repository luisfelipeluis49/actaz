import { usePage } from '@inertiajs/react';

import { Notice } from '../../deadlines/surface';

type FlashProps = { status?: string | null; warning?: string | null; errors?: Record<string, string> };

/** Field keys rendered inline next to their control; the rest go to the page-level summary. */
const INLINE_KEYS = new Set([
    'title',
    'cnj_number',
    'petition_kind',
    'classe_processual',
    'assunto_processual',
    'notes',
    'vault_document_id',
    'role',
    'label',
    'acknowledge_content',
    'protocol_number',
    'filed_at',
    'receipt',
    'channel',
    'credential_id',
]);

/** Flash `status`/`warning` and the workflow errors that have no inline field (status, revision, confirmation…). */
export default function FilingNotices({
    className = 'mb-4',
    inlineKeys = INLINE_KEYS,
}: {
    className?: string;
    inlineKeys?: ReadonlySet<string>;
}) {
    const { status, warning, errors } = usePage<FlashProps>().props;
    const general = Object.entries(errors ?? {})
        .filter(([key]) => !inlineKeys.has(key))
        .map(([, message]) => message);
    return (
        <div className={`space-y-3 empty:hidden ${className}`}>
            {typeof status === 'string' && status !== '' && (
                <Notice tone="success" role="status">
                    {status}
                </Notice>
            )}
            {typeof warning === 'string' && warning !== '' && (
                <Notice tone="warning" role="status">
                    {warning}
                </Notice>
            )}
            {general.length > 0 && (
                <Notice tone="danger" role="alert" data-filing="errors">
                    {general.join(' ')}
                </Notice>
            )}
        </div>
    );
}
