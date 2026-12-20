import { Link, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { formatPlainDateBR } from '../../deadlines/CalculationTrail';
import { Detail, linkClass } from '../../deadlines/surface';
import { labelFor } from '../../../i18n/publications';
import { hitStatusLabels, watchlistBasePath, watchlistText } from '../../../i18n/publicationWatchlists';
import { Badge, Button, Card } from '../../ui';
import { ErrorText } from './ErrorText';
import { firstError, formatTimestampDateBR, httpErrorMessage, safeExternalUrl, type WatchlistHit } from './types';

const text = watchlistText.hits;

const STATUS_TONES: Record<string, 'warning' | 'success' | 'neutral'> = {
    pending_review: 'warning',
    linked: 'success',
    dismissed: 'neutral',
};

function HomonymWarning() {
    return (
        <p
            role="note"
            className="rounded-card border border-warning bg-warning-subtle px-3 py-2 text-sm font-medium text-warning-emphasis"
            data-homonym-warning
        >
            <span aria-hidden="true">⚠ </span>
            {watchlistText.homonym}
        </p>
    );
}

function SourceLink({ url }: { url: string | null }) {
    const safe = safeExternalUrl(url);
    if (!safe) return null;
    return (
        <a href={safe} target="_blank" rel="noopener noreferrer" className={linkClass} data-hit-source>
            {text.source} <span className="sr-only">{text.sourceNewTab}</span>
        </a>
    );
}

function HitDetails({ hit }: { hit: WatchlistHit }) {
    return (
        <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Detail term={text.tribunal}>{hit.tribunal ?? '—'}</Detail>
            <Detail term={text.caseNumber}>
                <span className="font-mono">{hit.case_number ?? '—'}</span>
            </Detail>
            <Detail term={text.availability}>
                <span className="tabular-nums">{formatPlainDateBR(hit.availability_date)}</span>
            </Detail>
            <Detail term={text.matchedTerm}>{hit.matched_term}</Detail>
        </dl>
    );
}

function ReviewSummary({ hit }: { hit: WatchlistHit }) {
    const reviewed = hit.reviewed_at ? formatTimestampDateBR(hit.reviewed_at) : null;
    return (
        <div className="space-y-1 text-sm text-foreground-muted">
            {hit.status === 'linked' && hit.contact_name && (
                <p>
                    {text.linkedContact}: <span className="text-foreground">{hit.contact_name}</span>
                </p>
            )}
            {hit.status === 'linked' && hit.legal_case_id && hit.case_title && (
                <p>
                    {text.linkedCase}:{' '}
                    <Link href={`/erp/juridico/cases/${hit.legal_case_id}`} className={linkClass}>
                        {hit.case_title}
                    </Link>
                </p>
            )}
            {reviewed && (
                <p>
                    {hit.reviewed_by_name ? text.reviewedBy(hit.reviewed_by_name, reviewed) : text.reviewedAt(reviewed)}
                </p>
            )}
            {hit.status !== 'linked' && <p data-hit-expires>{text.expires(formatTimestampDateBR(hit.expires_at))}</p>}
        </div>
    );
}

function useDismiss(hit: WatchlistHit) {
    const form = useForm({});
    const [serverError, setServerError] = useState('');
    const error = serverError || firstError(form.errors);
    function dismiss() {
        setServerError('');
        form.clearErrors();
        form.transform(() => ({ revision: hit.revision }));
        form.post(`${watchlistBasePath}/resultados/${hit.id}/descartar`, {
            preserveScroll: true,
            onHttpException: (response) => {
                setServerError(httpErrorMessage(response, text.dismissFailed));
                return false;
            },
        });
    }
    return { dismiss, error, processing: form.processing };
}

function ReviewActions({ hit, onLink }: { hit: WatchlistHit; onLink: () => void }) {
    const { dismiss, error, processing } = useDismiss(hit);
    return (
        <div className="space-y-2">
            <div className="flex flex-wrap gap-2">
                <Button size="sm" onClick={onLink} data-hit-link={hit.id}>
                    {text.link}
                </Button>
                <Button
                    size="sm"
                    variant="secondary"
                    onClick={dismiss}
                    disabled={processing}
                    loading={processing}
                    data-hit-dismiss={hit.id}
                >
                    {text.dismiss}
                </Button>
            </div>
            <ErrorText message={error} />
        </div>
    );
}

/** One DJEN match: where it came from, the matched excerpt (plain text), its review state and actions. */
export function HitCard({ hit, canManage, onLink }: { hit: WatchlistHit; canManage: boolean; onLink: () => void }) {
    const pending = hit.status === 'pending_review';
    return (
        <Card as="article" className="space-y-3 p-4" aria-labelledby={`hit-${hit.id}-title`} data-hit={hit.id}>
            <header className="flex flex-wrap items-center justify-between gap-2">
                <h3 id={`hit-${hit.id}-title`} className="font-medium text-foreground">
                    {hit.tribunal ?? '—'} ·{' '}
                    <span className="tabular-nums">{formatPlainDateBR(hit.availability_date)}</span>
                </h3>
                <Badge tone={STATUS_TONES[hit.status] ?? 'neutral'}>{labelFor(hitStatusLabels, hit.status)}</Badge>
            </header>
            {pending && <HomonymWarning />}
            <HitDetails hit={hit} />
            <div>
                <p className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{text.excerpt}</p>
                <p className="mt-1 text-sm whitespace-pre-line text-foreground" data-hit-excerpt>
                    {hit.excerpt}
                </p>
            </div>
            <SourceLink url={hit.source_url} />
            <ReviewSummary hit={hit} />
            {canManage && pending && <ReviewActions hit={hit} onLink={onLink} />}
        </Card>
    );
}
