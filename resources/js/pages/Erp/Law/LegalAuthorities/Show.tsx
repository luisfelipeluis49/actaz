import { Head, Link } from '@inertiajs/react';

import { AskAssistant } from '../../../../components/assistant/AskAssistant';
import { linkClass, Notice, SectionCard } from '../../../../components/deadlines/surface';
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

/** Only the court and identifier of a published precedent, with no case or contact attached. */
function ExplainAuthority({ authority }: { authority: AuthorityDetail }) {
    const prompt = `Explique o alcance de ${authority.court} — ${authority.identifier} e em que situações costuma ser aplicado. Lembre de confirmar a vigência na fonte oficial antes de citar.`;
    return (
        <AskAssistant prompt={prompt} context={null} size="md">
            Explicar enunciado
        </AskAssistant>
    );
}

function AuthorityIdentity({ authority }: { authority: AuthorityDetail }) {
    return (
        <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
                <CourtKindBadges court={authority.court} kindLabel={authority.kind_label} />
                <ValidityBadge status={authority.validity_status} checkedAt={authority.validity_checked_at} />
            </div>
            {authority.title && (
                <p className="text-lg text-foreground" data-authority-title>
                    {authority.title}
                </p>
            )}
        </div>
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
        <ErpLayout
            firmName={firm_name}
            title={heading}
            lead={
                <Link href={AUTHORITIES_PATH} className={linkClass}>
                    {text.show.back}
                </Link>
            }
            description={<AuthorityIdentity authority={authority} />}
            actions={<ExplainAuthority authority={authority} />}
        >
            <Head title={`${heading} — ActaZ`} />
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
