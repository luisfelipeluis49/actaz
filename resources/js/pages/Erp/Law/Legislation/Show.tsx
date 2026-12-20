import { Head } from '@inertiajs/react';

import { BackLink, Notice } from '../../../../components/deadlines/surface';
import { ValidityBadge } from '../../../../components/law/authorities/AuthorityBits';
import { ArticleList } from '../../../../components/law/legislation/ArticleList';
import { LEGISLATION_PATH } from '../../../../components/law/legislation/LegislationFilters';
import { NormTypeBadges, normWarning } from '../../../../components/law/legislation/NormCard';
import { NormProvenance } from '../../../../components/law/legislation/NormProvenance';
import { NormRevisionHistory } from '../../../../components/law/legislation/NormRevisionHistory';
import type { NormArticleItem, NormDetail, NormRevisionItem } from '../../../../components/law/legislation/types';
import { legislationText as text } from '../../../../i18n/legislation';
import ErpLayout from '../../../../layouts/ErpLayout';

interface LegislationShowProps {
    firm_name: string;
    norm: NormDetail;
    articles: NormArticleItem[];
    revisions: NormRevisionItem[];
}

function NormHeader({ norm }: { norm: NormDetail }) {
    return (
        <header className="mb-4 space-y-2">
            <div className="flex flex-wrap items-center gap-2">
                <NormTypeBadges typeLabel={norm.norm_type_label} code={norm.code} />
                <ValidityBadge status={norm.validity_status} checkedAt={norm.validity_checked_at} />
            </div>
            {norm.ementa && (
                <p className="max-w-3xl text-base leading-relaxed text-foreground" data-ementa>
                    <span className="sr-only">{text.show.ementaLabel}: </span>
                    {norm.ementa}
                </p>
            )}
        </header>
    );
}

export default function LegislationShow({ firm_name, norm, articles, revisions }: LegislationShowProps) {
    const warning = normWarning(norm);
    return (
        <ErpLayout firmName={firm_name} title={norm.title}>
            <Head title={`${norm.title} — ActaZ`} />
            <BackLink href={LEGISLATION_PATH}>{text.show.back}</BackLink>
            <NormHeader norm={norm} />
            {warning && (
                <Notice tone="warning" role="alert" className="mb-6 font-medium" data-validity-warning>
                    {warning}
                </Notice>
            )}
            <div className="space-y-6">
                <NormProvenance norm={norm} />
                <ArticleList articles={articles} />
                <NormRevisionHistory revisions={revisions} />
            </div>
        </ErpLayout>
    );
}
