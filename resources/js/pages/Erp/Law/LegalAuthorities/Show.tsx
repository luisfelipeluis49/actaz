import { Head } from '@inertiajs/react';

import { BackLink, Notice, SectionCard } from '../../../../components/deadlines/surface';
import { CourtKindBadges, ValidityBadge } from '../../../../components/law/authorities/AuthorityBits';
import { AuthorityProvenance } from '../../../../components/law/authorities/AuthorityProvenance';
import { AUTHORITIES_PATH } from '../../../../components/law/authorities/AuthorityFilters';
import { RevisionHistory } from '../../../../components/law/authorities/RevisionHistory';
import type { AuthorityDetail, AuthorityRevisionItem } from '../../../../components/law/authorities/types';
import { validityWarningFor } from '../../../../components/law/authorities/validity';
import { legalAuthoritiesText as text } from '../../../../i18n/legalAuthorities';
import ErpLayout from '../../../../layouts/ErpLayout';

interface LegalAuthoritiesShowProps {
    firm_name: string;
    authority: AuthorityDetail;
    revisions: AuthorityRevisionItem[];
}

function AuthorityHeader({ authority }: { authority: AuthorityDetail }) {
    return (
        <header className="mb-4 space-y-2">
            <div className="flex flex-wrap items-center gap-2">
                <CourtKindBadges court={authority.court} kindLabel={authority.kind_label} />
                <ValidityBadge status={authority.validity_status} checkedAt={authority.validity_checked_at} />
            </div>
            {authority.title && (
                <p className="text-lg text-foreground" data-authority-title>
                    {authority.title}
                </p>
            )}
        </header>
    );
}

function EnunciadoCard({ authority }: { authority: AuthorityDetail }) {
    return (
        <SectionCard id="authority-enunciado" title={text.show.enunciadoTitle}>
            <blockquote
                data-enunciado
                className="border-l-4 border-primary pl-4 font-serif text-base leading-relaxed whitespace-pre-wrap text-foreground"
            >
                {authority.enunciado}
            </blockquote>
            <Notice tone="info" role="note" className="mt-4" data-oab-reminder>
                {text.show.enunciadoNotice}
            </Notice>
        </SectionCard>
    );
}

export default function LegalAuthoritiesShow({ firm_name, authority, revisions }: LegalAuthoritiesShowProps) {
    const warning = validityWarningFor(
        authority.validity_status,
        authority.validity_checked_at,
        authority.validity_warning,
    );
    const heading = `${authority.court} — ${authority.identifier}`;
    return (
        <ErpLayout firmName={firm_name} title={heading}>
            <Head title={`${heading} — ActaZ`} />
            <BackLink href={AUTHORITIES_PATH}>{text.show.back}</BackLink>
            <AuthorityHeader authority={authority} />
            {warning && (
                <Notice tone="warning" role="alert" className="mb-6 font-medium" data-validity-warning>
                    {warning}
                </Notice>
            )}
            <div className="space-y-6">
                <EnunciadoCard authority={authority} />
                <AuthorityProvenance authority={authority} />
                <RevisionHistory revisions={revisions} />
            </div>
        </ErpLayout>
    );
}
