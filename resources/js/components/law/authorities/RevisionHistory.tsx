import { Detail, EmptyState, SectionCard } from '../../deadlines/surface';
import { formatAuthorityDate, legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { Badge } from '../../ui';
import type { AuthorityRevisionItem } from './types';
import { shortHash, statusTone } from './validity';

const t = text.show;

function StatusChange({ revision }: { revision: AuthorityRevisionItem }) {
    return (
        <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
            <Detail term={t.previousStatus}>
                <Badge tone={statusTone(revision.previous_status)}>{revision.previous_status_label}</Badge>
            </Detail>
            <Detail term={t.newStatus}>
                <Badge tone={statusTone(revision.new_status)}>{revision.new_status_label}</Badge>
            </Detail>
        </div>
    );
}

function TextChange({ revision }: { revision: AuthorityRevisionItem }) {
    return (
        <div className="grid gap-3 md:grid-cols-2">
            <Detail term={t.previousText}>
                <span className="block rounded-control border border-border bg-surface-subtle p-3 whitespace-pre-wrap">
                    {revision.previous_enunciado || '—'}
                </span>
            </Detail>
            <Detail term={t.newText}>
                <span className="block rounded-control border border-border bg-surface-subtle p-3 whitespace-pre-wrap">
                    {revision.new_enunciado || '—'}
                </span>
            </Detail>
        </div>
    );
}

function HashChange({ revision }: { revision: AuthorityRevisionItem }) {
    return (
        <p className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-foreground-muted">
            <span>
                {t.previousHash}:{' '}
                <code className="font-mono text-foreground">{shortHash(revision.previous_sha256)}</code>
            </span>
            <span>
                {t.newHash}: <code className="font-mono text-foreground">{shortHash(revision.new_sha256)}</code>
            </span>
        </p>
    );
}

function RevisionEntry({ revision }: { revision: AuthorityRevisionItem }) {
    const textChanged = revision.change_kind !== 'status_changed';
    const statusChanged = revision.change_kind !== 'text_changed';
    return (
        <li data-revision={revision.id} className="space-y-3 rounded-control border border-border bg-surface p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-sm font-semibold text-foreground">{revision.change_kind_label}</span>
                <span className="text-xs text-foreground-muted tabular-nums">
                    {t.detectedOn(formatAuthorityDate(revision.detected_at))}
                </span>
            </div>
            {statusChanged && <StatusChange revision={revision} />}
            {textChanged && <TextChange revision={revision} />}
            <HashChange revision={revision} />
        </li>
    );
}

/** "Histórico de revisões": every text or validity change detected by the refresh job. */
export function RevisionHistory({ revisions }: { revisions: AuthorityRevisionItem[] }) {
    return (
        <SectionCard id="authority-revisions" title={t.revisionsTitle} description={t.revisionsDescription}>
            {revisions.length === 0 ? (
                <EmptyState>
                    <span data-revisions-empty>{t.revisionsEmpty}</span>
                </EmptyState>
            ) : (
                <ol className="space-y-3">
                    {revisions.map((revision) => (
                        <RevisionEntry key={revision.id} revision={revision} />
                    ))}
                </ol>
            )}
        </SectionCard>
    );
}
