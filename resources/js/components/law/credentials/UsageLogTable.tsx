import { Link } from '@inertiajs/react';

import { credentialsText, usageOutcomeLabels, usageOutcomeTones } from '../../../i18n/filingCredentials';
import { FILING_BASE, formatDateTime } from '../../../i18n/filingPackages';
import { Badge, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { linkClass, SectionCard } from '../../deadlines/surface';
import type { UsageLogView } from './types';

const t = credentialsText.usage;
const COLUMNS = [t.when, t.action, t.outcome, t.actor, t.court, t.package];
const none = credentialsText.unknown;

function PackageLink({ id }: { id: number | null }) {
    if (id === null) return <>{none}</>;
    return (
        <Link href={`${FILING_BASE}/${id}`} className={linkClass} aria-label={`${t.openPackage} ${id}`}>
            #{id}
        </Link>
    );
}

function UsageRow({ log }: { log: UsageLogView }) {
    return (
        <TableRow data-usage-id={log.id}>
            <TableCell className="tabular-nums">{formatDateTime(log.created_at)}</TableCell>
            <TableCell>{log.action_label}</TableCell>
            <TableCell>
                <Badge tone={usageOutcomeTones[log.outcome] ?? 'neutral'} data-usage-outcome={log.outcome}>
                    {usageOutcomeLabels[log.outcome] ?? log.outcome}
                </Badge>
            </TableCell>
            <TableCell>{log.actor_label ?? none}</TableCell>
            <TableCell className="font-mono text-xs">{log.court_code ?? none}</TableCell>
            <TableCell>
                <PackageLink id={log.filing_package_id} />
            </TableCell>
        </TableRow>
    );
}

/** Append-only certificate usage trail: enrollments, signatures, court authentications and purges. */
export default function UsageLogTable({ logs }: { logs: UsageLogView[] }) {
    return (
        <SectionCard id="cred-usage" title={t.title} description={t.description}>
            <Table caption={t.caption} captionHidden>
                <TableHead>
                    <TableRow>
                        {COLUMNS.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </TableRow>
                </TableHead>
                <TableBody>
                    {logs.length === 0 ? (
                        <TableEmpty colSpan={COLUMNS.length}>{t.empty}</TableEmpty>
                    ) : (
                        logs.map((log) => <UsageRow key={log.id} log={log} />)
                    )}
                </TableBody>
            </Table>
        </SectionCard>
    );
}
