import { Link } from '@inertiajs/react';

import { FILING_BASE, formatDateTime, filingText as t } from '../../../i18n/filingPackages';
import { Badge } from '../../ui';
import { linkClass, SectionCard } from '../../deadlines/surface';
import { FilingStatusBadge, PreflightBadge } from './badges';
import type { DossierPackageSummary } from './types';

function PackageItem({ pkg }: { pkg: DossierPackageSummary }) {
    return (
        <li data-package-id={pkg.id} className="flex flex-wrap items-start justify-between gap-2 py-3">
            <div className="min-w-0 space-y-1">
                <Link href={`${FILING_BASE}/${pkg.id}`} className={linkClass}>
                    {pkg.title}
                </Link>
                <p className="text-xs text-foreground-muted">
                    {pkg.petition_kind_label}
                    {pkg.court_code && <span className="font-mono tabular-nums"> · {pkg.court_code}</span>}
                    {pkg.protocol_number && (
                        <span className="inline-flex items-center gap-1.5 font-mono tabular-nums">
                            <span> · {pkg.protocol_number}</span>
                            {pkg.protocol_unconfirmed && <Badge tone="warning">{t.table.unconfirmedProtocol}</Badge>}
                        </span>
                    )}
                    {pkg.filed_at && <span> · {formatDateTime(pkg.filed_at)}</span>}
                </p>
            </div>
            <div className="flex flex-wrap gap-1.5">
                <FilingStatusBadge status={pkg.status} label={pkg.status_label} />
                {pkg.status !== 'filed' && pkg.status !== 'cancelled' && (
                    <PreflightBadge passed={pkg.preflight_passed} />
                )}
            </div>
        </li>
    );
}

/** Compact "Peticionamento assistido" list on the case dossier (#212). */
export default function CaseFilingPackagesSection({
    caseId,
    packages = [],
}: {
    caseId: number;
    packages?: DossierPackageSummary[];
}) {
    return (
        <SectionCard title={t.dossier.title} id="case-filing-packages">
            {packages.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.dossier.empty}</p>
            ) : (
                <ul aria-label={t.dossier.caption} className="divide-y divide-border">
                    {packages.map((pkg) => (
                        <PackageItem key={pkg.id} pkg={pkg} />
                    ))}
                </ul>
            )}
            <p className="mt-4 text-sm">
                <Link href={`${FILING_BASE}?case_id=${caseId}`} className={linkClass}>
                    {t.dossier.viewAll}
                </Link>
            </p>
        </SectionCard>
    );
}
