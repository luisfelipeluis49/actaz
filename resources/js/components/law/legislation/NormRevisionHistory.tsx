import { formatAuthorityDate } from '../../../i18n/legalAuthorities';
import { legislationText as text } from '../../../i18n/legislation';
import { EmptyState, SectionCard } from '../../deadlines/surface';
import { Badge } from '../../ui';
import { shortHash } from '../authorities/validity';
import type { NormRevisionItem } from './types';

const t = text.show;

function changeTone(kind: string) {
    if (kind === 'article_revoked') return 'danger' as const;
    if (kind === 'article_amended') return 'warning' as const;
    return 'info' as const;
}

function HashValue({ label, hash }: { label: string; hash: string | null }) {
    return (
        <span>
            {label}:{' '}
            <code className="font-mono text-foreground" title={hash ?? undefined}>
                {shortHash(hash)}
            </code>
        </span>
    );
}

function RevisionNotes({ revision }: { revision: NormRevisionItem }) {
    if (!revision.redacao_dada_por && !revision.revoked_by) return null;
    return (
        <div className="space-y-1 text-sm">
            {revision.redacao_dada_por && (
                <p className="text-warning-emphasis" data-revision-redacao>
                    {t.redacaoDadaPor(revision.redacao_dada_por)}
                </p>
            )}
            {revision.revoked_by && (
                <p className="text-danger-emphasis" data-revision-revoked-by>
                    {t.revokedBy(revision.revoked_by)}
                </p>
            )}
        </div>
    );
}

function RevisionEntry({ revision }: { revision: NormRevisionItem }) {
    return (
        <li data-revision={revision.id} className="space-y-2 rounded-control border border-border bg-surface p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="flex flex-wrap items-center gap-2">
                    <Badge tone={changeTone(revision.change_kind)}>{revision.change_kind_label}</Badge>
                    {revision.article_key && (
                        <span className="text-sm font-semibold text-foreground" data-revision-article>
                            {t.articleRef(revision.article_key)}
                        </span>
                    )}
                </span>
                <span className="text-xs text-foreground-muted tabular-nums">
                    {t.detectedOn(formatAuthorityDate(revision.detected_at))}
                </span>
            </div>
            <RevisionNotes revision={revision} />
            <p className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-foreground-muted">
                <HashValue label={t.previousHash} hash={revision.previous_sha256} />
                <HashValue label={t.newHash} hash={revision.new_sha256} />
            </p>
        </li>
    );
}

/** "Histórico de alterações e emendas": norm updates, article inclusions, amendments and revocations. */
export function NormRevisionHistory({ revisions }: { revisions: NormRevisionItem[] }) {
    return (
        <SectionCard id="norm-revisions" title={t.revisionsTitle} description={t.revisionsDescription}>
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
