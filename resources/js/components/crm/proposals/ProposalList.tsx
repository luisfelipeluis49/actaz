import { Link } from '@inertiajs/react';

import { formatDateBR } from '../../../i18n/pt-BR';
import { proposalListText as text, proposalStatuses } from '../../../i18n/proposals';
import { Lively } from '../../motion';
import { Badge, type BadgeTone } from '../../ui';
import { CrmIcon } from '../icons';
import { numberOf, type Version } from './types';

export const STATUS_TONES: Record<Version['status'], BadgeTone> = {
    draft: 'neutral',
    sent: 'info',
    accepted: 'success',
    rejected: 'danger',
    expired: 'warning',
};

/** The versions of each proposal together, newest first, as the server sends them. */
export function proposalsOf(versions: Version[]): Version[][] {
    const proposals = new Map<number, Version[]>();
    for (const version of versions) {
        const number = numberOf(version);
        proposals.set(number, [...(proposals.get(number) ?? []), version]);
    }
    return [...proposals.values()];
}

function lineOf({ version, status, valid_until }: Version) {
    if (!valid_until) return text.version(version);
    const until = status === 'expired' ? text.expiredOn : text.validUntil;
    return `${text.version(version)}, ${until(formatDateBR(valid_until))}`;
}

function Earlier({ versions, base }: { versions: Version[]; base: string }) {
    return (
        <p className="relative z-10 mt-1 flex w-fit flex-wrap gap-x-2 text-xs text-foreground-muted">
            {text.earlier}
            {versions.map(({ id, version, status }) => (
                <Link
                    key={id}
                    href={`${base}/${id}`}
                    className="ax-focus-ring rounded-sm underline underline-offset-2 hover:text-foreground"
                >
                    {`${version} (${proposalStatuses[status].toLocaleLowerCase('pt-BR')})`}
                </Link>
            ))}
        </p>
    );
}

function ProposalRow({ versions: [latest, ...earlier], base }: { versions: Version[]; base: string }) {
    return (
        <li className="group relative flex list-none items-center gap-4 px-5 py-4 transition-colors first:rounded-t-card last:rounded-b-card hover:bg-surface-subtle">
            <span className="grid size-10 shrink-0 place-items-center rounded-control bg-surface-subtle text-foreground-muted">
                <CrmIcon name="documentos" className="size-5" />
            </span>
            <div className="min-w-0 flex-1">
                <Link
                    href={`${base}/${latest.id}`}
                    className="ax-focus-ring rounded-sm text-sm font-medium text-foreground after:absolute after:inset-0"
                >
                    {text.numbered(numberOf(latest))}
                </Link>
                <p className="mt-0.5 text-xs text-foreground-muted">{lineOf(latest)}</p>
                {earlier.length > 0 && <Earlier versions={earlier} base={base} />}
            </div>
            <Badge tone={STATUS_TONES[latest.status]}>{proposalStatuses[latest.status]}</Badge>
            <CrmIcon
                name="go"
                className="size-4 shrink-0 text-foreground-muted transition-transform group-hover:translate-x-0.5"
            />
        </li>
    );
}

/** One row per proposal; its last version leads and the earlier ones stay within reach. */
export function ProposalList({ proposals, base }: { proposals: Version[][]; base: string }) {
    return (
        <Lively
            data-surface="solid"
            className="relative divide-y divide-border rounded-card border border-border bg-surface shadow-elev-1"
        >
            {proposals.map((versions) => (
                <ProposalRow key={numberOf(versions[0])} versions={versions} base={base} />
            ))}
        </Lively>
    );
}
