import { Head, Link } from '@inertiajs/react';

import { AskAssistant } from '../../../../components/assistant/AskAssistant';
import { linkClass, Notice } from '../../../../components/deadlines/surface';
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

/** Only the title of a published norm, with no case or contact attached. */
function ExplainNorm({ title }: { title: string }) {
    const prompt = `Resuma a norma “${title}” e aponte os dispositivos mais usados na prática, citando as fontes.`;
    return (
        <AskAssistant prompt={prompt} context={null} size="md">
            Resumir norma
        </AskAssistant>
    );
}

function NormIdentity({ norm }: { norm: NormDetail }) {
    return (
        <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
                <NormTypeBadges typeLabel={norm.norm_type_label} code={norm.code} />
                <ValidityBadge status={norm.validity_status} checkedAt={norm.validity_checked_at} />
            </div>
            {norm.ementa && (
                <p className="text-base leading-relaxed text-foreground" data-ementa>
                    <span className="sr-only">{text.show.ementaLabel}: </span>
                    {norm.ementa}
                </p>
            )}
        </div>
    );
}

export default function LegislationShow({ firm_name, norm, articles, revisions }: LegislationShowProps) {
    const warning = normWarning(norm);
    return (
        <ErpLayout
            firmName={firm_name}
            title={norm.title}
            lead={
                <Link href={LEGISLATION_PATH} className={linkClass}>
                    {text.show.back}
                </Link>
            }
            description={<NormIdentity norm={norm} />}
            actions={<ExplainNorm title={norm.title} />}
        >
            <Head title={`${norm.title} — ActaZ`} />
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
